//! The battle pass XP a match earned, on the result screens (Task 18, `docs/port/ui.md` §18): `BPResultScreenManager`
//! in the solo and bots practice screens (`BattlePassPanel`: the "+XP" badge, `EndMatchRVBoostHandler`) and the
//! unranked progress screen that Continue opens on the 1v1, teams and default boards
//! (`ResultScreenManager.MoveToBattlePassScreen` → `UnrankedProgressResultScreen`: the LOL Pass bar,
//! `BPResultScreenProgressionDisplay`). The XP is what the server granted: the season's XP after the match minus
//! before it (`BattlePassManager.PreviousBattlePassXP`), never computed here. Signed in and for modes that count only.
use bevy::prelude::*;
use rusty1v1_protocol::api::battle_pass::{tier_of, tier_xp, BattlePass, TIERS};

use crate::account::{Account, Pending};
use crate::battle_pass::Pass;
use crate::boxes::Look;
use crate::menu::{Flow, Leave, Phase};
use crate::profile::Profile;
use crate::social::Social;
use crate::ui::{Clicked, Tree, Ui};

/// `AcceleratingValueTweener` on `BPResultScreen` #4244: `_tweenTimeToMaxSpeed`, `_tweenMaxSpeed`,
/// `_tweenTimeToDecelerate`, `_tweenDecelerationPercentageThreshold`.
const TWEEN: (f32, f32, f32, f32) = (2.0, 128.0, 1.0, 80.0);
/// `BPResultScreenProgressionDisplay` defaults (`_tierProgressString`, `_tierCompletedString`, `_xpProgressString`,
/// `_maxXpString`); the colour tag (`_titleTextColor`) is dropped as every TMP rich-text tag is here.
const TIER_PROGRESS: &str = "LOL Pass Tier {0}";
const TIER_COMPLETED: &str = "LOL Pass Complete!";
const XP_PROGRESS: &str = "{0} XP";
const MAX_XP: &str = "MAX XP";
const BAR: &str = "BPResultScreen/MiddlePanel/BattlePassResultBar/BattlePassSlider";

#[derive(Resource, Default)]
pub struct BpResults {
    /// The season before the match (`PreviousBattlePassXP`) and after it (the game server's write).
    before: Option<BattlePass>,
    after: Option<BattlePass>,
    pending: Option<Pending>,
    asked: bool,
    /// Signed in and the mode counts: Continue opens the progress screen.
    available: bool,
    /// The progress screen is up (and since when, for the bar's tween).
    shown: Option<f64>,
}

impl BpResults {
    /// `MoveToBattlePassScreen` (the boards' Continue): `true` if the progress screen opens instead of leaving.
    pub fn take_continue(&mut self) -> bool {
        if self.available && self.shown.is_none() {
            self.shown = Some(f64::NAN);
            return true;
        }
        false
    }

    /// The XP the match earned (`xP - _startingXp`), and the XP it started from; a new season starts from 0.
    fn gained(&self) -> Option<(u32, u32)> {
        let after = self.after.as_ref()?;
        let start = self
            .before
            .as_ref()
            .filter(|b| b.season == after.season)
            .map_or(0, |b| b.xp);
        Some((start, after.xp.saturating_sub(start)))
    }
}

/// `AcceleratingValueTweener.TweenValue`: from `start` to `end` (`end > start`), `t` seconds in; with
/// `MathUtils.GetValueAtTime(x0, v0, a, t) = x0 + v0 t + a t^2 / 2`.
pub fn tween(start: f32, end: f32, t: f32) -> f32 {
    let (to_max, max_speed, to_decel, threshold) = TWEEN;
    let at = |v0: f32, a: f32, t: f32| v0 * t + 0.5 * a * t * t;
    let acc = max_speed / to_max;
    let at_max = at(0.0, acc, to_max);
    let decel_from = (end - start) * (threshold / 100.0);
    let acc2 = (end - (start + decel_from) - max_speed * to_decel) / to_decel.powi(2) * 2.0;
    let t5 = to_max + (decel_from - at_max) / max_speed;
    let n1 = at(0.0, acc, t.min(to_max));
    let n2 = if t >= to_max {
        at(max_speed, 0.0, (t - to_max).min(t5 - to_max))
    } else {
        0.0
    };
    // The coroutine stops once the value reaches the end: past its peak the slowing parabola would come back down.
    let t3 = if acc2 < 0.0 {
        (t - t5).min(-max_speed / acc2)
    } else {
        t - t5
    };
    let n3 = if t >= t5 {
        at(max_speed, acc2, t3)
    } else {
        0.0
    };
    (start + n1 + n2 + n3).min(end)
}

/// `BPResultScreenProgressionDisplay.UpdateProgressBarUI(currentValue)`: the tier, the fill to the next one, the
/// texts.
fn bar(look: &mut Look, t: &Tree, xp: f32) {
    let tier = tier_of(xp as u32);
    let (from, to) = (tier_xp(tier) as f32, tier_xp(tier + 1) as f32);
    let frac = if tier + 1 >= TIERS {
        1.0
    } else {
        (xp - from) / (to - from)
    };
    let at = |p: &str| t.get(&format!("{BAR}/{p}"));
    look.text(at("CurrentTier/TierText (TMP)"), &tier.to_string());
    look.text(at("NextTier/TierText (TMP)"), &(tier + 1).to_string());
    let xp_text = if frac >= 1.0 {
        MAX_XP.to_owned()
    } else {
        XP_PROGRESS.replace("{0}", &((xp - from) as u32).to_string())
    };
    look.text(at("SliderMask/XPText (TMP)"), &xp_text);
    let title = if frac >= 1.0 {
        TIER_COMPLETED.to_owned()
    } else {
        TIER_PROGRESS.replace("{0}", &tier.to_string())
    };
    look.text(
        t.get("BPResultScreen/TopPanel/BattlePassText (TMP)"),
        &title,
    );
    look.fill(at("SliderMask/NormalSlider/NormalSliderFill"), frac);
    look.fill(at("SliderMask/RVSlider/RVSliderFill"), frac);
}

#[allow(clippy::too_many_arguments)]
fn fetch(
    mut bp: ResMut<BpResults>,
    pass: Res<Pass>,
    flow: Res<Flow>,
    sim: Option<Res<crate::sim::Sim>>,
    account: Res<Account>,
    profile: Res<Profile>,
    time: Res<Time>,
    mut ended_at: Local<Option<f64>>,
    mut last: Local<Option<Phase>>,
) {
    if flow.phase == Phase::Match && *last != Some(Phase::Match) {
        // A new match: the season as it was (`PreviousBattlePassXP`), nothing shown yet.
        (bp.before, bp.after, bp.asked, bp.shown) = (pass.me.clone(), None, false, None);
    }
    *last = Some(flow.phase);
    if let Some(answer) = bp.pending.as_ref().and_then(Pending::take) {
        bp.pending = None;
        match answer {
            Ok((200, body)) => bp.after = serde_json::from_str(&body).ok(),
            other => warn!("battle pass results: {other:?}"),
        }
    }
    let mode = sim.as_ref().map(|s| s.world().cfg.mode.clone());
    bp.available = account.signed_in() && mode.as_ref().is_some_and(rusty1v1_protocol::api::counts);
    let ended = sim.as_ref().is_some_and(|s| {
        s.world()
            .game
            .as_ref()
            .is_some_and(|g| g.phase == rusty1v1_sim::game::Phase::Ended)
    });
    if !ended {
        *ended_at = None;
        return;
    }
    let t = *ended_at.get_or_insert(time.elapsed_secs_f64());
    if bp.available && !bp.asked && time.elapsed_secs_f64() - t >= 1.0 {
        bp.asked = true;
        bp.pending = account.request(&profile, "GET", "/me/battle-pass", None);
    }
}

/// The solo screens' badge (`BPResultScreenManager.DisplayBattlePassResults` → `EndMatchRVBoostHandler.Init`: no
/// ads, so `HandleBoostInCooldown`: "+{xp}", the plain icon, no boost) and the unranked progress screen.
#[allow(clippy::too_many_arguments)]
fn show(
    mut commands: Commands,
    mut bp: ResMut<BpResults>,
    ui: Option<Res<Ui>>,
    server: Res<AssetServer>,
    trees: Query<(Entity, &Tree)>,
    time: Res<Time>,
    social: Res<Social>,
    mut spawned: Local<Vec<(Entity, Entity, bool)>>,
    mut look: Look,
) {
    let Some(results) = trees.iter().find(|t| t.1.screen == "results") else {
        spawned.clear();
        return;
    };
    if spawned.first().is_none_or(|s| s.0 != results.0) {
        spawned.clear();
        let Some(ui) = ui.as_deref() else { return };
        let mut copy = |parent: &str, name: &str, unranked: bool| {
            let parent = results.1.get(parent)?;
            let tree = ui.spawn_copy(&mut commands, &server, name, "", parent, None, name)?;
            spawned.push((results.0, tree, unranked));
            Some(())
        };
        for s in ["SoloEndGameResults", "BotsPracticeEndGameResults"] {
            copy(
                &format!("Container/ResultScreensContainer/{s}/LeftSidePanel"),
                "results_solo_bp",
                false,
            );
        }
        copy("Container/ResultScreensContainer", "results_bp", true);
        return;
    }
    let gained = bp.gained().filter(|_| bp.available);
    let now = time.elapsed_secs_f64();
    if bp.shown.is_some_and(f64::is_nan) {
        bp.shown = Some(now);
    }
    for &(_, tree, unranked) in spawned.iter() {
        let Ok((_, t)) = trees.get(tree) else {
            continue;
        };
        let at = |p: &str| t.get(p);
        if unranked {
            // `UnrankedProgressResultScreen.DisplayResultScreen`: over the board (its own background), Play Again
            // only out of a party.
            look.show(at(""), bp.shown.is_some());
            look.show(at("BottomPanel/BarContainer/PlayAgain"), !social.in_party());
            look.show(at("BPResultScreen"), gained.is_some());
            if let (Some(since), Some((start, xp))) = (bp.shown, gained) {
                // `StartBattlePassProgressBarAnimation` (`_bpProgressBarAnimationDelay` 0 here): the tween from the XP
                // before to the XP after.
                let v = if xp == 0 {
                    start as f32
                } else {
                    let t = (now - since) as f32;
                    // The tween always ends; at worst after 30 s it is put at its end.
                    if t > 30.0 {
                        (start + xp) as f32
                    } else {
                        tween(start as f32, (start + xp) as f32, t)
                    }
                };
                bar(&mut look, t, v);
            }
            continue;
        }
        // The badge: shown when the match earned XP (`baseXP > 0`), else the holder stays off.
        let holder = "BattlePassPanel/BPXPGainedHolder";
        let xp = gained.map_or(0, |g| g.1);
        look.show(at(""), gained.is_some());
        look.show(at(holder), xp > 0);
        look.text(
            at(&format!("{holder}/BP-XP-Gained/Text (TMP)")),
            &format!("+{xp}"),
        );
        look.show(at(&format!("{holder}/BP-XP-Gained/Text (TMP)")), true);
        look.show(
            at(&format!("{holder}/BP-XP-Gained/ActivatedText (TMP)")),
            false,
        );
        look.show(
            at(&format!("{holder}/BP-XP-Gained/BossterIconHolder")),
            false,
        );
        look.show(at(&format!("{holder}/BP-XP-Gained/Icon")), true);
    }
}

/// The progress screen's own buttons: Continue leaves (`ExitGameSession`), Play Again queues again.
fn clicks(mut clicked: MessageReader<Clicked>, mut leave: MessageWriter<Leave>) {
    for c in clicked.read() {
        match (c.screen.as_str(), c.name()) {
            ("results_bp", "Continue") => {
                leave.write(Leave::ToLobby);
            }
            ("results_bp", "PlayAgain") => {
                leave.write(Leave::PlayAgain);
            }
            _ => {}
        }
    }
}

pub struct BpResultsPlugin;

impl Plugin for BpResultsPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<BpResults>().add_systems(
            Update,
            (fetch, show, clicks).chain().after(crate::menu::MenuSet),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_bar_accelerates_to_its_end() {
        // 150 XP from 1000: acceleration 128 / 2 = 64 XP/s^2, so 1 s in it has gained 64 / 2 = 32 XP.
        assert!((tween(1000.0, 1150.0, 1.0) - 1032.0).abs() < 1e-3);
        // Never past the end, and there by 3 s (t5 = 2 + (120 - 128) / 128 = 1.9375 s, then slowing at -196 XP/s^2:
        // its peak, 0.653 s on, adds 41.8 to 128 - 8 = 120, past 150).
        assert_eq!(tween(1000.0, 1150.0, 3.0), 1150.0);
        assert_eq!(tween(0.0, 30.0, 0.0), 0.0);
        // 5000 XP: 128 XP in the first 2 s, then 128 XP/s until 80 % (4000): t5 = 2 + (4000 - 128) / 128 = 32.25 s.
        assert!((tween(0.0, 5000.0, 12.0) - (128.0 + 1280.0)).abs() < 1e-2);
    }
}
