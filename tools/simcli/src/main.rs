//! `cargo run -p simcli -- scenario <file.ron> [--ticks N] [--seed S] [--quiet] [--json]`
//!
//! Plays a scripted scenario against `rusty1v1-sim` with the original data pack and prints a
//! per-tick log (or JSON lines) and a summary. Scenario format: see `tools/simcli/scenarios/*.ron`
//! and `rusty1v1_sim::script`.
#![forbid(unsafe_code)]

use glam::Vec3;
use rusty1v1_data::DataPack;
use rusty1v1_sim::event::Target;
use rusty1v1_sim::script::{Scenario, Script};
use rusty1v1_sim::{EntityId, SimEvent, World};
use serde::Serialize;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

#[derive(Debug, Default, Serialize)]
struct WeaponStats {
    weapon: String,
    shots: u32,
    hits: u32,
    headshot_hits: u32,
    damage_to_players: i64,
    damage_to_pieces: i64,
    kills: u32,
}

#[derive(Debug, Default, Serialize)]
struct Summary {
    scenario: String,
    mode: String,
    seed: u64,
    ticks: u64,
    seconds: f32,
    player_pos: Vec3,
    /// Eye pivot to camera: shorter than the rig's 2.57 m when zoomed in or pulled in.
    camera_distance: f32,
    player_health: i32,
    player_armor: i32,
    player_deaths: u32,
    jumps: u32,
    landings: Vec<f32>,
    fall_damage: i64,
    left_boundaries: u32,
    weapons: BTreeMap<u8, WeaponStats>,
    pieces_built: u32,
    builds_rejected: u32,
    pieces_edited: u32,
    doors_opened: u32,
    pieces_destroyed: u32,
    pieces_collapsed: u32,
    dummy_kills: u32,
    dummy_respawns: u32,
    state_hash: String,
}

struct Opts {
    file: PathBuf,
    ticks: Option<u64>,
    seed: Option<u64>,
    quiet: bool,
    json: bool,
}

const USAGE: &str = "usage: simcli scenario <file.ron> [--ticks N] [--seed S] [--quiet] [--json]";

fn parse_args() -> Result<Opts, String> {
    let mut args = std::env::args().skip(1);
    if args.next().as_deref() != Some("scenario") {
        return Err(USAGE.into());
    }
    let file = PathBuf::from(args.next().ok_or(USAGE)?);
    let mut o = Opts {
        file,
        ticks: None,
        seed: None,
        quiet: false,
        json: false,
    };
    while let Some(a) = args.next() {
        let mut num = |name: &str| -> Result<u64, String> {
            let v = args.next().ok_or(format!("{name} needs a number"))?;
            v.parse().map_err(|e| format!("{name} {v:?}: {e}"))
        };
        match a.as_str() {
            "--ticks" => o.ticks = Some(num("--ticks")?),
            "--seed" => o.seed = Some(num("--seed")?),
            "--quiet" => o.quiet = true,
            "--json" => o.json = true,
            _ => return Err(format!("unknown argument {a:?}\n{USAGE}")),
        }
    }
    Ok(o)
}

fn main() -> ExitCode {
    match parse_args().and_then(|o| run(&o)) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("simcli: {e}");
            ExitCode::from(2)
        }
    }
}

fn data_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data/original")
}

fn run(o: &Opts) -> Result<(), String> {
    let text =
        std::fs::read_to_string(&o.file).map_err(|e| format!("{}: {e}", o.file.display()))?;
    let sc: Scenario = ron::from_str(&text).map_err(|e| format!("{}: {e}", o.file.display()))?;
    let mut data = DataPack::load_dir(&data_dir()).map_err(|e| e.to_string())?;
    data.validate().map_err(|e| e.to_string())?;
    sc.configure(&mut data);
    let seed = o.seed.unwrap_or(sc.seed);
    let mut w = World::new(&data, &sc.mode, seed).map_err(|e| e.to_string())?;
    let mut spawn_ev = Vec::new();
    let p = w.add_player(&mut spawn_ev);
    if let Some(c) = &sc.champion {
        w.set_champion(p, c, rusty1v1_sim::abilities::DEFAULT_LEVEL);
    }
    let names: Vec<String> = w.cfg.kit.iter().map(|d| d.asset.clone()).collect();
    let mut sum = Summary {
        scenario: sc.name.clone(),
        mode: sc.mode.clone(),
        seed,
        ..Default::default()
    };
    for (i, n) in names.iter().enumerate() {
        sum.weapons.insert(
            i as u8,
            WeaponStats {
                weapon: n.clone(),
                ..Default::default()
            },
        );
    }
    if !o.quiet && !o.json {
        println!(
            "scenario {:?}: mode {}, seed {seed}, dt {} s, player {p}, kit {}",
            sc.name,
            sc.mode,
            w.cfg.dt,
            names.join(" / ")
        );
        for e in &spawn_ev {
            println!("        {}", fmt_event(e, &names));
        }
    }
    let mut script = Script::new(sc.steps, w.avatar(p).map_or(0.0, |a| a.yaw));
    let limit = o.ticks.unwrap_or(u64::MAX);
    while w.tick < limit {
        let Some(t) = script.next_tick(&mut w, p) else {
            break;
        };
        if !o.quiet && !o.json {
            for n in &t.notes {
                println!("-- {n}");
            }
        }
        let tick = w.tick;
        let ev = w.step(&[t.input]);
        tally(&mut sum, &ev, p, &w);
        if o.json {
            let line = serde_json::json!({ "tick": tick, "events": ev });
            println!("{line}");
        } else if !o.quiet {
            let a = w.avatar(p).expect("player exists");
            let mode = a.building.map_or_else(
                || names.get(a.slot as usize).cloned().unwrap_or_default(),
                |b| format!("build {b:?}"),
            );
            println!(
                "t={tick:04} {:6.2}s pos=({:7.2},{:6.2},{:7.2}) v=({:5.2},{:5.2},{:5.2}) {} hp={:3} ar={:3} {mode}",
                tick as f32 * w.cfg.dt,
                a.pos.x,
                a.pos.y,
                a.pos.z,
                a.vel.x,
                a.vel.y,
                a.vel.z,
                if a.grounded { "G" } else { "A" },
                a.health,
                a.armor
            );
            for e in &ev {
                println!("        {}", fmt_event(e, &names));
            }
        }
    }
    let a = w.avatar(p).expect("player exists");
    sum.ticks = w.tick;
    sum.seconds = w.tick as f32 * w.cfg.dt;
    sum.player_pos = a.pos;
    let eye = a.eye(&w.cfg);
    sum.camera_distance = w.camera(p).map_or(0.0, |c| c.position.distance(eye));
    sum.player_health = a.health;
    sum.player_armor = a.armor;
    sum.state_hash = format!("{:016x}", w.state_hash());
    if o.json {
        println!(
            "{}",
            serde_json::to_string(&serde_json::json!({ "summary": sum }))
                .map_err(|e| e.to_string())?
        );
    } else {
        print_summary(&sum);
    }
    Ok(())
}

fn tally(s: &mut Summary, ev: &[SimEvent], p: EntityId, w: &World) {
    let is_dummy = |id: EntityId| {
        id != p
            && w.avatar(id)
                .is_some_and(|a| a.kind != rusty1v1_sim::player::AvatarKind::Human)
    };
    for e in ev {
        match *e {
            SimEvent::Jumped { player } if player == p => s.jumps += 1,
            SimEvent::Landed { player, drop } if player == p => {
                s.landings.push((drop * 100.0).round() / 100.0)
            }
            SimEvent::ShotFired { player, slot, .. } if player == p => {
                s.weapons.entry(slot).or_default().shots += 1
            }
            SimEvent::Hit {
                shooter,
                slot,
                target,
                headshots,
                damage,
                ..
            } if shooter == p => {
                let wst = s.weapons.entry(slot).or_default();
                match target {
                    Target::Avatar(_) => {
                        wst.hits += 1;
                        wst.headshot_hits += (headshots > 0) as u32;
                        wst.damage_to_players += damage as i64;
                    }
                    Target::Piece(_) => wst.damage_to_pieces += damage as i64,
                    Target::World | Target::Prop(_) | Target::Construct(_) | Target::Decoy(_) => {}
                }
            }
            SimEvent::Damaged {
                victim,
                cause: rusty1v1_sim::event::DamageCause::Fall,
                health_lost,
                ..
            } if victim == p => {
                s.fall_damage += health_lost as i64;
            }
            SimEvent::Killed {
                victim,
                killer,
                cause,
                ..
            } => {
                if victim == p {
                    s.player_deaths += 1;
                }
                if is_dummy(victim) {
                    s.dummy_kills += 1;
                }
                if let (Some(k), rusty1v1_sim::event::DamageCause::Weapon { slot }) =
                    (killer, cause)
                {
                    if k == p {
                        s.weapons.entry(slot).or_default().kills += 1;
                    }
                }
            }
            SimEvent::Respawned { player, .. } if is_dummy(player) => s.dummy_respawns += 1,
            SimEvent::LeftBoundaries { player, .. } if player == p => s.left_boundaries += 1,
            SimEvent::PieceBuilt { .. } => s.pieces_built += 1,
            SimEvent::BuildRejected { .. } => s.builds_rejected += 1,
            SimEvent::PieceEdited { .. } => s.pieces_edited += 1,
            SimEvent::DoorToggled { angle_deg, .. } if angle_deg != 0.0 => s.doors_opened += 1,
            SimEvent::PieceRemoved { why, .. } => match why {
                rusty1v1_sim::event::PieceEnd::Destroyed => s.pieces_destroyed += 1,
                rusty1v1_sim::event::PieceEnd::Collapsed => s.pieces_collapsed += 1,
            },
            _ => {}
        }
    }
}

fn v(p: Vec3) -> String {
    format!("({:.2}, {:.2}, {:.2})", p.x, p.y, p.z)
}

fn fmt_event(e: &SimEvent, names: &[String]) -> String {
    let wn = |s: u8| {
        names
            .get(s as usize)
            .cloned()
            .unwrap_or_else(|| format!("slot {s}"))
    };
    match e {
        SimEvent::Spawned { player, pos } => format!("spawned #{player} at {}", v(*pos)),
        SimEvent::Respawned { player, pos } => format!("respawned #{player} at {}", v(*pos)),
        SimEvent::LeftBoundaries { player, to } => {
            format!("#{player} left the map, back to {}", v(*to))
        }
        SimEvent::Jumped { player } => format!("#{player} jumped"),
        SimEvent::Landed { player, drop } => format!("#{player} landed (fell {drop:.2} m)"),
        SimEvent::CrouchChanged { player, crouched } => format!(
            "#{player} {}",
            if *crouched { "crouched" } else { "stood up" }
        ),
        SimEvent::ImmunityEnded { player } => format!("#{player} spawn immunity over"),
        SimEvent::WeaponSwitched { player, slot } => format!("#{player} switched to {}", wn(*slot)),
        SimEvent::ShotFired {
            player, slot, dir, ..
        } => format!(
            "#{player} fired {} ({:+.2} deg up)",
            wn(*slot),
            dir.y.asin().to_degrees()
        ),
        SimEvent::Hit {
            slot,
            target,
            distance,
            shots,
            headshots,
            damage,
            ..
        } => {
            let t = match target {
                Target::Avatar(a) => format!("#{a}"),
                Target::Piece(pc) => format!("piece {pc}"),
                Target::World => "the ground".into(),
                Target::Prop(i) => format!("prop {i}"),
                Target::Construct(c) => format!("construct {c}"),
                Target::Decoy(d) => format!("decoy {d}"),
            };
            format!("  {} hit {t} at {distance:.1} m: {shots} pellet(s), {headshots} head, {damage} dmg", wn(*slot))
        }
        SimEvent::Damaged {
            victim,
            health_lost,
            armor_lost,
            health,
            armor,
            cause,
            ..
        } => {
            format!("  #{victim} took {health_lost} hp + {armor_lost} armor ({cause:?}) -> {health}/{armor}")
        }
        SimEvent::Killed {
            victim,
            killer,
            headshot,
            cause,
        } => {
            let by = match cause {
                rusty1v1_sim::event::DamageCause::Storm => "the storm",
                _ => "the fall",
            };
            format!(
                "  #{victim} KILLED by {}{}",
                killer.map_or(by.into(), |k| format!("#{k}")),
                if *headshot { " (headshot)" } else { "" }
            )
        }
        SimEvent::ReloadStarted { slot, .. } => format!("reloading {}", wn(*slot)),
        SimEvent::Reloaded { slot, magazine, .. } => format!("{} magazine {magazine}", wn(*slot)),
        SimEvent::BuildModeChanged { piece, .. } => format!("build mode {piece:?}"),
        SimEvent::PieceBuilt {
            piece,
            kind,
            pos,
            yaw_deg,
            ..
        } => format!("built {kind:?} #{piece} at {} yaw {yaw_deg}", v(*pos)),
        SimEvent::BuildRejected { kind, reason, .. } => format!("{kind:?} refused: {reason:?}"),
        SimEvent::PieceDamaged {
            piece,
            damage,
            health,
            ..
        } => format!("  piece {piece} -{damage} -> {health} hp"),
        SimEvent::DoorToggled {
            piece,
            player,
            angle_deg,
        } => format!(
            "#{player} {} the door of piece {piece}",
            if *angle_deg == 0.0 {
                "closed"
            } else {
                "opened"
            }
        ),
        SimEvent::PieceEdited {
            piece,
            mask,
            option,
        } => format!("edited piece {piece}: mask {mask} -> option {option}"),
        SimEvent::EditRejected { reason, .. } => format!("edit refused: {reason:?}"),
        SimEvent::PieceRemoved { piece, why } => format!("  piece {piece} {why:?}"),
        SimEvent::WaitingForPlayers => "  match: waiting for players".into(),
        SimEvent::RoundCountdown { round, ticks } => {
            format!("  match {round}: starts in {ticks} ticks")
        }
        SimEvent::RoundStarted { round } => format!("  match {round}: started"),
        SimEvent::RoundEnded {
            round,
            winners,
            tie,
            timed_out,
        } => format!("  match {round}: ended, winners {winners:?} tie {tie} timed out {timed_out}"),
        SimEvent::ResultScreen { round } => format!("  match {round}: result screen"),
        SimEvent::PickedUp { player, pickup } => format!("#{player} picked up {pickup}"),
        SimEvent::Dropped { player, pickup } => format!("#{player} dropped {pickup}"),
        SimEvent::CrateOpened { index } => format!("  crate {index} opened"),
        SimEvent::ZombieWave { wave } => format!("  zombies: wave {} called", wave + 1),
        SimEvent::DiveChanged { player, dive } => format!("#{player} dive {dive:?}"),
        SimEvent::PlatformDissolved => "  waiting platform dissolved".into(),
        SimEvent::ChannelStarted { player, slot } => format!("#{player} channels slot {slot}"),
        SimEvent::ChannelEnded { player, slot, used } => {
            format!("#{player} channel of slot {slot} ended, used {used}")
        }
        SimEvent::Healed {
            player,
            health,
            armor,
        } => format!("#{player} healed +{health} hp +{armor} armor"),
        SimEvent::BallPickedUp { player } => format!("#{player} picked up the ball"),
        SimEvent::BallDropped { player } => format!("#{player} let go of the ball"),
        SimEvent::GoalScored { team, scorer } => format!("  goal for team {team} by #{scorer}"),
        SimEvent::BallReset { start } => format!("  ball reset (start {start})"),
        SimEvent::TagCollected { player, scored } => {
            format!("#{player} took a tag (scored {scored})")
        }
        SimEvent::ProjectileFired {
            player, projectile, ..
        } => {
            format!("#{player} fired projectile {projectile}")
        }
        SimEvent::ProjectileGone { projectile, pos } => {
            format!("projectile {projectile} gone at {pos:?}")
        }
        SimEvent::Exploded { pos, radius, .. } => format!("explosion r {radius} at {pos:.2}"),
        SimEvent::PropPrimed { prop, by, ticks } => {
            format!("prop {prop} primed by {by:?}, {ticks} ticks")
        }
        SimEvent::Downed { victim, attacker } => format!("#{victim} downed by {attacker:?}"),
        SimEvent::Reviving { player, reviver } => format!("#{player} revive by {reviver:?}"),
        SimEvent::Revived { player, reviver } => format!("#{player} revived by #{reviver}"),
        SimEvent::Ability { player, what } => format!("#{player} ability {what:?}"),
        SimEvent::DryFire { slot, .. } => format!("click: {} is empty", wn(*slot)),
    }
}

fn print_summary(s: &Summary) {
    println!(
        "== summary: {} ({}, seed {}) ==",
        s.scenario, s.mode, s.seed
    );
    println!(
        "ticks {} ({:.2} s), state hash {}",
        s.ticks, s.seconds, s.state_hash
    );
    println!(
        "player at {}, camera {:.2} m, hp {} armor {}, deaths {}",
        v(s.player_pos),
        s.camera_distance,
        s.player_health,
        s.player_armor,
        s.player_deaths
    );
    println!(
        "jumps {}, landings (drop m) {:?}, fall damage {}, left the map {}",
        s.jumps, s.landings, s.fall_damage, s.left_boundaries
    );
    for w in s.weapons.values() {
        if w.shots > 0 {
            println!(
                "  {:<22} shots {:3}  hits {:3}  headshot hits {:3}  dmg to players {:4}  dmg to pieces {:5}  kills {}",
                w.weapon, w.shots, w.hits, w.headshot_hits, w.damage_to_players, w.damage_to_pieces, w.kills
            );
        }
    }
    println!(
        "dummies killed {}, respawned {}",
        s.dummy_kills, s.dummy_respawns
    );
    println!(
        "pieces built {}, refused {}, edited {}, destroyed {}, collapsed {}, doors opened {}",
        s.pieces_built,
        s.builds_rejected,
        s.pieces_edited,
        s.pieces_destroyed,
        s.pieces_collapsed,
        s.doors_opened
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[cfg_attr(not(game_data), ignore = "needs data/original (tools/gen-data.sh)")]
    fn every_shipped_scenario_runs() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("scenarios");
        let mut n = 0;
        for e in std::fs::read_dir(&dir).unwrap() {
            let file = e.unwrap().path();
            if file.extension().is_some_and(|x| x == "ron") {
                run(&Opts {
                    file: file.clone(),
                    ticks: None,
                    seed: None,
                    quiet: true,
                    json: false,
                })
                .unwrap_or_else(|e| panic!("{}: {e}", file.display()));
                n += 1;
            }
        }
        assert_eq!(n, 30);
    }
}
