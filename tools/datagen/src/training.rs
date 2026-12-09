//! `training.ron`: the offline training scenes' targets and tutorials (`docs/port/modes-training.md`), read from
//! the scenes' YAML: `BotController`s and their `NodePath`s; `TutorialManager`, its `TutorialInstruction`s, what
//! completes each (the component whose UnityEvent calls `Complete`) and what each does when it starts and ends
//! (object lists and UnityEvents), the tutorial bots, `SpawnWeaponPickup`, `DecreasePlayerHealth`.
use crate::scene::{flow, Scene};
use crate::util::{export, read_csv, ron};
use crate::{Output, Res};
use glam::{DQuat, DVec3, Quat, Vec3};
use rusty1v1_data::coords;
use rusty1v1_data::files;
use rusty1v1_data::training::*;
use std::collections::HashMap;
use std::path::Path;

/// (scene path as the map names it, `.unity` under `Assets/Scenes/`).
const SCENES: &[&str] = &[
    "Maps/Offline/AimTrainer",
    "Maps/Offline/WeaponTestOffline",
    "Other/ShortTutorial",
    "Other/LongTutorial",
];

/// The game's own assembly (`script_guids.csv`).
pub(crate) const GAME_GUID: &str = "9df183ffaacd11bd1b4053c4bb2066d3";

/// UnityEvent calls that only touch the HUD (highlights, arrows, the fire button, the look pad's own enable) or
/// start a monitor the port evaluates while its instruction runs anyway.
const UI_CALLS: &[(&str, &str)] = &[
    ("Tutorial.DarkenerController", "Highlight"),
    ("Tutorial.DarkenerController", "ResetHighlights"),
    ("Tutorial.FireButtonDisplayController", "set_enabled"),
    (
        "Tutorial.WeaponsSlotUseIndicatorController",
        "SetActiveHealingIndicator",
    ),
    (
        "Tutorial.WeaponsSlotUseIndicatorController",
        "SetActiveARIndicator",
    ),
    ("Rewired.ComponentControls.TouchPad", "set_enabled"),
    ("Tutorial.MonitorUsedWeapon", "StartMonitoring"),
];

pub(crate) struct Mb<'a> {
    pub(crate) class: String,
    pub(crate) go: i64,
    pub(crate) body: &'a str,
}

struct Call<'a> {
    target: i64,
    method: &'a str,
    int: i32,
    string: &'a str,
    bool: bool,
}

pub fn generate(re: &Path) -> Res<Vec<Output>> {
    let classes: HashMap<String, String> = read_csv(&re.join("script_guids.csv"))?
        .rows
        .iter()
        .filter(|r| {
            r.str("guid").is_ok_and(|g| g == GAME_GUID)
                || r.str("class").is_ok_and(|c| c.starts_with("Rewired."))
        })
        .map(|r| {
            Ok((
                format!("{}:{}", r.str("guid")?, r.str("file_id")?),
                r.str("class")?.to_owned(),
            ))
        })
        .collect::<Res<_>>()?;
    let mut scenes = Vec::new();
    for &scene in SCENES {
        let path = export(re).join(format!("Assets/Scenes/{scene}.unity"));
        let text =
            std::fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?;
        let s = Scene::read(&path)?;
        let mbs = behaviours(&text, &classes);
        let x = Ctx { s: &s, mbs: &mbs };
        scenes.push(
            x.scene(scene)
                .map_err(|e| format!("{}: {e}", path.display()))?,
        );
    }
    Ok(vec![Output {
        rel: files::TRAINING,
        text: ron(&TrainingFile { scenes })?,
    }])
}

/// Every MonoBehaviour document: its class (by `m_Script`), GameObject and YAML body.
pub(crate) fn behaviours<'a>(
    text: &'a str,
    classes: &HashMap<String, String>,
) -> HashMap<i64, Mb<'a>> {
    let mut out = HashMap::new();
    for doc in text.split("--- !u!").skip(1) {
        let Some(rest) = doc.strip_prefix("114 &") else {
            continue;
        };
        let (id, body) = rest.split_once('\n').unwrap_or((rest, ""));
        let Ok(id) = id.trim().parse::<i64>() else {
            continue;
        };
        let script = field(body, "m_Script").unwrap_or_default();
        let key = format!(
            "{}:{}",
            crate::scene::guid(script).unwrap_or_default(),
            file_id(script)
        );
        out.insert(
            id,
            Mb {
                class: classes.get(&key).cloned().unwrap_or_default(),
                go: file_id(field(body, "m_GameObject").unwrap_or_default()),
                body,
            },
        );
    }
    out
}

/// A top-level (two-space) key's value.
pub(crate) fn field<'a>(body: &'a str, key: &str) -> Option<&'a str> {
    let pre = format!("  {key}:");
    body.lines()
        .find_map(|l| l.strip_prefix(pre.as_str()))
        .map(str::trim)
}

/// A top-level list of `{fileID: n}`.
pub(crate) fn ids(body: &str, key: &str) -> Vec<i64> {
    let pre = format!("  {key}:");
    let mut lines = body.lines().skip_while(|l| !l.starts_with(pre.as_str()));
    lines.next();
    lines
        .map_while(|l| l.strip_prefix("  - "))
        .map(file_id)
        .filter(|&i| i != 0)
        .collect()
}

pub(crate) fn file_id(v: &str) -> i64 {
    v.split("fileID:")
        .nth(1)
        .and_then(|r| r.split([',', '}']).next())
        .and_then(|n| n.trim().parse().ok())
        .unwrap_or(0)
}

/// The persistent calls of a UnityEvent (`<event>:` then `m_PersistentCalls: m_Calls:`), at any depth.
fn calls<'a>(body: &'a str, event: Option<&str>) -> Vec<Call<'a>> {
    let mut out = Vec::new();
    let mut current = "";
    let lines: Vec<&str> = body.lines().collect();
    for (i, l) in lines.iter().enumerate() {
        let t = l.trim();
        if t.ends_with(':')
            && lines
                .get(i + 1)
                .is_some_and(|n| n.trim() == "m_PersistentCalls:")
        {
            current = t.trim_end_matches(':');
        }
        let Some(target) = t.strip_prefix("- m_Target:") else {
            continue;
        };
        if event.is_some_and(|e| e != current) {
            continue;
        }
        let arg = |k: &str| {
            lines[i..lines.len().min(i + 14)]
                .iter()
                .find_map(|l| l.trim().strip_prefix(k))
                .map_or("", str::trim)
        };
        out.push(Call {
            target: file_id(target),
            method: arg("m_MethodName:"),
            int: arg("m_IntArgument:").parse().unwrap_or(0),
            string: arg("m_StringArgument:"),
            bool: arg("m_BoolArgument:") == "1",
        });
    }
    out
}

pub(crate) fn num(body: &str, key: &str) -> Res<f32> {
    Ok(field(body, key)
        .ok_or_else(|| format!("no {key}"))?
        .parse()?)
}

pub(crate) fn bevy_pos(p: DVec3) -> Vec3 {
    coords::pos(((p * 1e4).round() / 1e4).as_vec3()) + Vec3::ZERO
}

fn bevy_rot(q: DQuat) -> Quat {
    Quat::from_array(coords::rot(q.as_quat()).to_array().map(|c| c + 0.0))
}

struct Ctx<'a> {
    s: &'a Scene,
    mbs: &'a HashMap<i64, Mb<'a>>,
}

impl Ctx<'_> {
    fn of<'b>(&'b self, class: &'b str) -> impl Iterator<Item = (i64, &'b Mb<'b>)> + 'b {
        let mut v: Vec<_> = self
            .mbs
            .iter()
            .filter(move |(_, m)| m.class == class)
            .map(|(&i, m)| (i, m))
            .collect();
        v.sort_by_key(|(_, m)| self.s.path(m.go).unwrap_or_default());
        v.into_iter()
    }

    /// The hierarchy path of a GameObject, a MonoBehaviour's GameObject or a Transform's.
    fn path(&self, id: i64) -> Res<String> {
        let go = match (self.mbs.get(&id), self.s.trs.get(&id)) {
            (Some(m), _) => m.go,
            (_, Some(t)) => t.go,
            _ => id,
        };
        self.s.path(go)
    }

    fn world(&self, go: i64) -> Res<(DVec3, DQuat)> {
        let (p, q, _) = self.s.world(self.s.go_tr[&go])?;
        Ok((p, q))
    }

    fn scene(&self, scene: &str) -> Res<TrainingScene> {
        let mut targets = Vec::new();
        let mut bots = Vec::new();
        for (_, m) in self.of("BotController") {
            if !self.s.active(m.go)? && !scene.starts_with("Other/") {
                continue;
            }
            let (p, q) = self.world(m.go)?;
            let b = m.body;
            // `initalSleepTime`: older serializations leave it out, then the script's 0.5 (DEC/BotController.cs:20).
            let initial_sleep = field(b, "initalSleepTime").map_or(Ok(0.5), str::parse)?;
            if field(b, "_isStaticBot") == Some("1") {
                let path = match file_id(field(b, "_path").unwrap_or_default()) {
                    0 => Vec::new(),
                    np => {
                        let t = self.s.go_tr[&self.mbs[&np].go];
                        let mut nodes = Vec::new();
                        self.descendants(t, &mut nodes)?;
                        nodes
                    }
                };
                targets.push(Target {
                    source: self.s.path(m.go)?,
                    position: bevy_pos(p),
                    rotation: bevy_rot(q),
                    path,
                    die_in_one_hit: field(b, "_shouldDieInOneHit") == Some("1"),
                    respawn_delay: (field(b, "_shouldRespawn") == Some("1"))
                        .then(|| num(b, "_respawnTime"))
                        .transpose()?,
                    initial_sleep,
                    rotation_speed: num(b, "_rotationSpeed")?,
                });
            } else {
                let immune = self.mbs.values().any(|i| {
                    i.go == m.go
                        && i.class == "Tutorial.InfiniteHealth"
                        && field(i.body, "m_Enabled") == Some("1")
                });
                bots.push(TutorialBot {
                    source: self.s.path(m.go)?,
                    position: bevy_pos(p),
                    rotation: bevy_rot(q),
                    initial_sleep,
                    rotation_speed: num(b, "_rotationSpeed")?,
                    immune,
                });
            }
        }
        let tutorial = self
            .of("TutorialManager")
            .next()
            .map(|(_, m)| self.tutorial(m.body, bots))
            .transpose()?;
        Ok(TrainingScene {
            scene: scene.to_owned(),
            targets,
            tutorial,
        })
    }

    /// `GetComponentsInChildren<Transform>()` without the root: depth first, in `m_Children` order.
    fn descendants(&self, t: i64, out: &mut Vec<Vec3>) -> Res<()> {
        for &c in self.s.children(t)? {
            out.push(bevy_pos(self.s.world(c)?.0));
            self.descendants(c, out)?;
        }
        Ok(())
    }

    fn tutorial(&self, b: &str, bots: Vec<TutorialBot>) -> Res<Tutorial> {
        let instructions = ids(b, "_instructions")
            .into_iter()
            .map(|i| self.instruction(i))
            .collect::<Res<_>>()?;
        let weapon_spawn = self
            .of("Tutorial.SpawnWeaponPickup")
            .next()
            .map(|(_, m)| -> Res<(Vec3, Vec3)> {
                let at = self
                    .s
                    .world(file_id(field(m.body, "_spawnLocation").unwrap_or_default()))?
                    .0;
                let d = flow(field(m.body, "_dropDirection").ok_or("no _dropDirection")?)?;
                let d = DVec3::new(d["x"], d["y"], d["z"]).normalize_or_zero()
                    * num(m.body, "_dropForce")? as f64;
                Ok((bevy_pos(at), bevy_pos(d)))
            })
            .transpose()?;
        let hurt = self
            .of("Tutorial.DecreasePlayerHealth")
            .next()
            .map(|(_, m)| -> Res<Hurt> {
                Ok(Hurt {
                    source: self.s.path(m.go)?,
                    damage: num(m.body, "_damage")? as i32,
                    delay: num(m.body, "_delayTime")?,
                    min_between: num(m.body, "_minTimeBetweenHits")?,
                    max_between: num(m.body, "_maxTimeBetweenHits")?,
                    min_health: num(m.body, "_minHealth")? as i32,
                })
            })
            .transpose()?;
        Ok(Tutorial {
            instruction_delay: num(b, "_instructionDelay")?,
            black_screen_time: num(b, "_blackScreenAnimationTime")?,
            instructions,
            bots,
            weapon_spawn,
            hurt,
        })
    }

    fn instruction(&self, id: i64) -> Res<Instruction> {
        let m = self
            .mbs
            .get(&id)
            .ok_or_else(|| format!("no instruction &{id}"))?;
        let b = m.body;
        let source = self.s.path(m.go)?;
        let text = b
            .lines()
            .find_map(|l| l.trim().strip_prefix("_defaultString:"))
            .ok_or_else(|| format!("{source}: no _defaultString"))?
            .trim()
            .to_owned();
        // What calls `Complete` on it (several touch pads may: one condition).
        let mut done: Vec<Done> = Vec::new();
        if m.class == "Tutorial.HealingInstruction" {
            done.push(Done::Heal);
        }
        let mut srcs: Vec<_> = self.mbs.iter().collect();
        srcs.sort_by_key(|(i, _)| **i);
        for (_, src) in srcs {
            if !calls(src.body, None)
                .iter()
                .any(|c| c.target == id && c.method == "Complete")
            {
                continue;
            }
            let d = match src.class.as_str() {
                "Rewired.ComponentControls.TouchPad" => Done::Look,
                "Rewired.ComponentControls.TouchJoystick" => Done::Move,
                "Tutorial.MonitorPickedUpLoot" => Done::PickUp,
                "Tutorial.MonitorObjectsActivation" => Done::Gone(
                    ids(src.body, "_objectToTrack")
                        .into_iter()
                        .map(|g| self.s.path(g))
                        .collect::<Res<_>>()?,
                ),
                "TriggerManager" => Done::Enter(self.s.path(src.go)?),
                "Tutorial.MonitorBuildingUse" => Done::Build,
                "Tutorial.MonitorUsedWeapon" => {
                    Done::Hold(num(src.body, "_weaponToMonitor")? as i32)
                }
                other => return Err(format!("{source}: completed by an unknown {other}").into()),
            };
            if !done.contains(&d) {
                done.push(d);
            }
        }
        let [done] = <[Done; 1]>::try_from(done)
            .map_err(|d| format!("{source}: {} completion conditions", d.len()))?;
        Ok(Instruction {
            on_activate: self.effects(b, "_objectsToActivate", "OnActivate", true)?,
            on_deactivate: self.effects(b, "_objectsToDeactivate", "OnDeactivate", false)?,
            source,
            text,
            done,
        })
    }

    /// An instruction's object list then its UnityEvent, world side only (UI objects and calls left out).
    fn effects(&self, b: &str, objects: &str, event: &str, on: bool) -> Res<Vec<Effect>> {
        let mut out = Vec::new();
        for go in ids(b, objects) {
            if !self.ui(go)? {
                let p = self.s.path(go)?;
                out.push(if on {
                    Effect::Activate(p)
                } else {
                    Effect::Deactivate(p)
                });
            }
        }
        for c in calls(b, Some(event)) {
            if c.target == 0 {
                continue;
            }
            let class = self
                .mbs
                .get(&c.target)
                .map_or("UnityEngine.GameObject", |m| m.class.as_str());
            let e = match (class, c.method) {
                ("UnityEngine.GameObject", "SetActive") if self.ui(c.target)? => continue,
                ("UnityEngine.GameObject", "SetActive") => {
                    let p = self.path(c.target)?;
                    if c.bool {
                        Effect::Activate(p)
                    } else {
                        Effect::Deactivate(p)
                    }
                }
                ("Tutorial.SpawnWeaponPickup", "SpawnWeapon") => {
                    Effect::SpawnWeapon(c.string.to_owned())
                }
                ("Tutorial.DecreasePlayerHealth", "DecreaseHealth") => Effect::Hurt(c.int),
                ("BotController", "set_enabled") => Effect::BotBrain(self.path(c.target)?, c.bool),
                ("Tutorial.InfiniteHealth", "set_enabled") => {
                    Effect::BotImmune(self.path(c.target)?, c.bool)
                }
                ("PlayerHealth", "RestoreHealthToMaxLocally") => {
                    Effect::BotFullHealth(self.path(c.target)?)
                }
                ("Tutorial.DestroyBuildings", "DestroyAllBuildings") => Effect::ClearBuilds,
                ("Tutorial.TutorialLocalPlayerOperations", "SetWeaponControllerState") => {
                    Effect::Weapons(c.bool)
                }
                (k, m) if UI_CALLS.contains(&(k, m)) => continue,
                (k, m) => return Err(format!("unknown {event} call {k}.{m}").into()),
            };
            out.push(e);
        }
        Ok(out)
    }

    /// A UI object (under a RectTransform).
    fn ui(&self, go: i64) -> Res<bool> {
        let go = self.mbs.get(&go).map_or(go, |m| m.go);
        Ok(self.s.go_tr.get(&go).is_some_and(|t| self.s.trs[t].rect))
    }
}
