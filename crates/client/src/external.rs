//! External game modes (Task 26, `docs/port/external-modes.md`): what another binary built on this client
//! ([`crate::ClientHooks`]) registers to add a mode of its own. A mode borrows its rules from a `modes.ron`
//! row, brings its own world ([`WorldSetup`]), may hold the match until it is ready ([`MatchGate`]), changes
//! how the match is drawn ([`LiveEventView`]) and ends it ([`LiveEventEnd`]). Offline only.
use bevy::prelude::*;
use rusty1v1_data::DataPack;
use rusty1v1_sim::data::modes::ModeInfo;
use std::collections::BTreeMap;

pub use rusty1v1_sim::hooks::{Bounce, Locomotion, PlayerHook, Push, Swim};
pub use rusty1v1_sim::{GroupId, WorldSetup};

use crate::menu::{Flow, Leave, Phase};

/// The mode select screen's categories (`choose_mode.rs`), the tabs a mode's card can be in.
pub const CATEGORIES: [&str; 4] = ["Competitive", "Casual", "Practice", "Custom"];

/// A game mode another binary adds.
#[derive(Clone)]
pub struct ExternalMode {
    /// What the profile and the flow call it; not a `modes.ron` name.
    pub id: String,
    /// The card's and the lobby button's title.
    pub title: String,
    /// One of [`CATEGORIES`].
    pub category: String,
    /// The card's picture; `None`: the `base` row's.
    pub card_art: Option<Handle<Image>>,
    /// The `modes.ron` row whose rules the mode plays by (an offline one).
    pub base: String,
    /// Fills in the world the match is played in.
    pub world: fn(&mut WorldSetup),
    /// Must be `true`: external modes are offline only for now.
    pub offline_only: bool,
}

/// The external modes, in registration order (cards show in that order after the category's own).
#[derive(Resource, Default)]
pub struct GameModes {
    modes: Vec<ExternalMode>,
    checked: bool,
}

impl GameModes {
    /// Adds a mode; refused if its id is taken or it is not well formed. The ids of `modes.ron` and the
    /// `base` row are checked once the data pack is loaded (a mode that fails is dropped with an error).
    pub fn register(&mut self, mode: ExternalMode) -> Result<(), String> {
        if mode.id.is_empty() || self.modes.iter().any(|m| m.id == mode.id) {
            return Err(format!("game mode {:?}: the id is empty or taken", mode.id));
        }
        if !mode.offline_only {
            return Err(format!(
                "game mode {:?}: external modes are offline only",
                mode.id
            ));
        }
        if !CATEGORIES.contains(&mode.category.as_str()) {
            return Err(format!(
                "game mode {:?}: category {:?} is not one of {CATEGORIES:?}",
                mode.id, mode.category
            ));
        }
        self.modes.push(mode);
        Ok(())
    }

    /// Drops the modes named like a `modes.ron` row or borrowing a row that is not there or not offline;
    /// returns why each went.
    pub fn check(&mut self, data: &DataPack) -> Vec<String> {
        let mut refused = Vec::new();
        self.modes.retain(|m| {
            let why = if data.modes.mode(&m.id).is_some() {
                Some("its id is a modes.ron mode")
            } else {
                match data.modes.mode(&m.base) {
                    None => Some("its base is not in modes.ron"),
                    Some(b) if !b.is_offline => Some("its base is not an offline mode"),
                    Some(_) => None,
                }
            };
            refused.extend(why.map(|w| format!("game mode {:?} refused: {w}", m.id)));
            why.is_none()
        });
        self.checked = true;
        refused
    }

    pub fn get(&self, id: &str) -> Option<&ExternalMode> {
        self.modes.iter().find(|m| m.id == id)
    }

    /// A mode's rules: its `modes.ron` row, or an external mode's base row.
    pub fn info<'a>(&self, data: &'a DataPack, id: &str) -> Option<&'a ModeInfo> {
        (data.modes.mode(id)).or_else(|| data.modes.mode(&self.get(id)?.base))
    }

    pub fn in_category<'a>(&'a self, category: &'a str) -> impl Iterator<Item = &'a ExternalMode> {
        self.modes.iter().filter(move |m| m.category == category)
    }

    /// The world an external mode's match is played in; `None` for the others.
    pub fn setup(&self, id: &str) -> Option<WorldSetup> {
        let m = self.get(id)?;
        let mut s = WorldSetup::default();
        (m.world)(&mut s);
        Some(s)
    }
}

/// Named reasons the match may not start yet (a mode's world still loading): while one is held, the sim's
/// clock stands still and the loading text shows the first reason.
#[derive(Resource, Default, Debug)]
pub struct MatchGate(BTreeMap<String, String>);

impl MatchGate {
    pub fn hold(&mut self, name: &str, reason: &str) {
        self.0.insert(name.to_owned(), reason.to_owned());
    }

    pub fn release(&mut self, name: &str) {
        self.0.remove(name);
    }

    /// The reason shown, if any is held.
    pub fn reason(&self) -> Option<&str> {
        self.0.values().next().map(String::as_str)
    }
}

/// The HUD parts a mode switches off (`true`: off).
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct HudMask {
    /// Health, shield and materials.
    pub health: bool,
    /// The hotbar, ammo and crosshair.
    pub weapons: bool,
    /// The storm's timer and the minimap's storm.
    pub storm: bool,
    /// The scores, kill feed and player counts.
    pub scoreboard: bool,
}

impl HudMask {
    pub const ALL: Self = Self {
        health: true,
        weapons: true,
        storm: true,
        scoreboard: true,
    };
}

/// How an external mode's match is drawn; reset to the default when a match ends. Set it before the
/// match starts (when the `Sim` appears) for `own_sun`, `far` and `clear`.
#[derive(Resource, Debug, Clone, PartialEq)]
pub struct LiveEventView {
    /// The mode lights the scene itself: no sun of the client's, and the scene's light settings are left alone.
    pub own_sun: bool,
    /// The camera's far plane, metres (culling and shadow range only: the depth is infinite reverse-Z).
    pub far: f32,
    /// The background colour; `None`: the client's sky colour.
    pub clear: Option<Color>,
    pub hud: HudMask,
    /// The camera turned about its view axis: (degrees, counter-clockwise as seen; seconds to get there from
    /// where it is).
    pub camera_roll: (f32, f32),
    /// The camera's place and field of view (degrees) in place of the player's rig: set it every frame.
    pub camera_override: Option<(Transform, f32)>,
    /// The own player's character drawn upside down, turned about its middle (drawing only: the sim's body is
    /// as it was).
    pub body_upside_down: bool,
    /// The own player is not drawn (with `Locomotion::Fly` and `CollisionOff`: a free spectator camera).
    pub hide_body: bool,
}

impl Default for LiveEventView {
    fn default() -> Self {
        Self {
            own_sun: false,
            far: crate::scene::FAR,
            clear: None,
            hud: HudMask::default(),
            camera_roll: (0.0, 0.0),
            camera_override: None,
            body_upside_down: false,
            hide_body: false,
        }
    }
}

/// Sent by a mode to end its match: back to the lobby after [`END_DELAY`].
#[derive(Message, Debug, Clone, Copy, Default)]
pub struct LiveEventEnd;

/// Seconds between [`LiveEventEnd`] and the lobby.
pub const END_DELAY: f32 = 1.0;

/// The data pack is in: drop the modes it refuses, and name the rest on the screens.
fn check(
    mut modes: ResMut<GameModes>,
    game: Option<Res<crate::boot::Game>>,
    ui: Option<ResMut<crate::ui::Ui>>,
) {
    let (Some(game), Some(mut ui)) = (game, ui) else {
        return;
    };
    if modes.checked {
        return;
    }
    for why in modes.check(&game.data) {
        error!("{why}");
    }
    for m in &modes.modes {
        ui.texts.modes.insert(m.id.clone(), m.title.clone());
    }
}

/// [`LiveEventEnd`] → [`Leave::ToLobby`] after [`END_DELAY`], once.
fn end(
    mut ends: MessageReader<LiveEventEnd>,
    mut left: Local<Option<f32>>,
    time: Res<Time<Real>>,
    flow: Option<Res<Flow>>,
    mut leave: MessageWriter<Leave>,
) {
    let playing = flow.is_some_and(|f| f.phase == Phase::Match);
    if ends.read().count() > 0 && playing && left.is_none() {
        info!("live event: ended");
        *left = Some(END_DELAY);
    }
    let Some(t) = left.as_mut() else { return };
    *t -= time.delta_secs();
    if !playing {
        *left = None;
    } else if *t <= 0.0 {
        *left = None;
        leave.write(Leave::ToLobby);
    }
}

pub struct ExternalModesPlugin;

impl Plugin for ExternalModesPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<GameModes>()
            .init_resource::<MatchGate>()
            .init_resource::<LiveEventView>()
            .add_message::<LiveEventEnd>()
            .add_systems(Update, (check, end));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mode(id: &str, base: &str) -> ExternalMode {
        ExternalMode {
            id: id.into(),
            title: "Test".into(),
            category: "Casual".into(),
            card_art: None,
            base: base.into(),
            world: |s| s.spawns.push((Vec3::ZERO, 0.0)),
            offline_only: true,
        }
    }

    #[test]
    fn registering_refuses_what_it_can_tell() {
        let mut m = GameModes::default();
        assert!(m.register(mode("test_event", "Practice")).is_ok());
        assert!(m.register(mode("test_event", "Practice")).is_err());
        assert!(m.register(mode("", "Practice")).is_err());
        let online = ExternalMode {
            offline_only: false,
            ..mode("b", "Practice")
        };
        assert!(m.register(online).is_err());
        let nowhere = ExternalMode {
            category: "Nowhere".into(),
            ..mode("c", "Practice")
        };
        assert!(m.register(nowhere).is_err());
        assert_eq!(m.setup("test_event").unwrap().spawns.len(), 1);
        assert!(m.setup("Practice").is_none());
    }

    #[test]
    #[cfg_attr(not(game_data), ignore = "needs data/original (tools/gen-data.sh)")]
    fn the_data_pack_refuses_taken_ids_and_bad_bases() {
        let data = crate::sim::tests::data();
        let mut m = GameModes::default();
        for (id, base) in [
            ("test_event", "Practice"),
            ("1v1", "Practice"),
            ("x", "NoSuchMode"),
            ("y", "1v1_Competitive"),
        ] {
            m.register(mode(id, base)).unwrap();
        }
        assert_eq!(m.check(&data).len(), 3);
        assert!(m.get("test_event").is_some() && m.get("1v1").is_none());
        let info = m.info(&data, "test_event").unwrap();
        assert_eq!(info.mode_name, "Practice");
    }

    #[test]
    fn the_gate_shows_a_held_reason() {
        let mut g = MatchGate::default();
        assert_eq!(g.reason(), None);
        g.hold("world", "Loading the world...");
        assert_eq!(g.reason(), Some("Loading the world..."));
        g.release("world");
        assert_eq!(g.reason(), None);
    }
}
