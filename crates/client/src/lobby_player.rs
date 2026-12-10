//! The player's character on the lobby's platform (B-04): `MenuPlayer` #113899 (`DEC/MenuPlayer.cs`, a
//! `PartyPlayer`) in the equipped skin (`UpdateSkin(EquippedChampionSkin)` / `LimitedLockerDataHandler.GetEquippedSkin`),
//! idling. Drawn like the locker's preview: its own camera renders it into a texture shown over the lobby's
//! background art (`BackgroundCanvas` is a camera canvas; the character stands in it, in front of the art).
//!
//! Where it stands, from `MainMenu.unity`: `Main Camera` #27 at (0, 1, -10), looking down +z, field of view 30°;
//! `BackgroundCanvas` #108 drawn by it at plane distance 100 (`CanvasScaler` 1920 × 1080, match height), so a canvas
//! unit is 2 · 100 · tan 15° / 1080 = 0.04962 m; under it `PartyPlayers` #134475 (z −1926, scale 0.19) →
//! `Content` #104891 (anchored (22, 24), z 26, scale 0.5) → `MenuPlayer` (local (−50, −242, −105), scale 200,
//! rotation (0, 0.99357, 0, −0.11320)). In the world: feet at (−0.028, 0.086, −5.818), scale 0.9428, turned 193°;
//! so 0.9145 m below the camera and 4.182 m in front of it. `FacePlayerToCamera`'s extra 10° only applies with
//! ads (`SafeArea.OnApplySafeArea(showAds)`): none on PC. Its animator is `MenuPlayer.controller`, whose default
//! state plays `new_idle_animation` (not baked, as for the locker: the game's idle plays). Not ported: dragging to
//! turn it (`DragToRotate`), the party members' characters (`PartyPlayer (1..8)`), its emotes.
use bevy::prelude::*;
use bevy::render::render_resource::TextureFormat;

use crate::character::{CharacterArt, Rigs};
use crate::locker::{drop_stage, idle_stage, show_skin, spawn_stage, Stage};
use crate::menu::{Flow, Phase, Screens};
use crate::profile::Profile;
use crate::skins::Skins;
use crate::ui::nav::Screen;
use crate::ui::Tree;

/// Its own render layer and rig id (the locker's and the solo result's are 7 and `EntityId::MAX`, Clash's 8, 9).
const LAYER: usize = 10;
const RIG: u32 = u32::MAX - 3;
/// The texture: the reference canvas's size (the camera's view at 16:9).
const SIZE: UVec2 = UVec2::new(1920, 1080);
/// The camera seen from the character's feet (this port's axes: Unity's z mirrored), in units of the model as
/// spawned (the skin's prefab carries 0.95; the menu's is 0.9428, so the offset is divided by 0.9428 / 0.95).
const CAMERA: Vec3 = Vec3::new(0.0285, 0.9215, 4.2137);
/// Unity's 193° about y, mirrored.
const FACING_DEG: f32 = -193.0;

#[derive(Resource)]
struct LobbyStage {
    stage: Stage,
    /// The node showing the texture.
    picture: Entity,
}

#[allow(clippy::too_many_arguments)]
fn lobby_stage(
    mut commands: Commands,
    flow: Res<Flow>,
    screens: Option<Res<Screens>>,
    trees: Query<&Tree>,
    lobby: Option<ResMut<LobbyStage>>,
    profile: Res<Profile>,
    mut skins: ResMut<Skins>,
    art: Option<Res<CharacterArt>>,
    mut rigs: ResMut<Rigs>,
    mut players: Query<&mut AnimationPlayer>,
    mut images: ResMut<Assets<Image>>,
    server: Res<AssetServer>,
    time: Res<Time>,
) {
    let shown =
        matches!(flow.phase, Phase::Menu | Phase::Queue) && flow.nav.current() == Screen::Lobby;
    let Some(mut lobby) = lobby else {
        // Over the background art: the last child of its `SafeArea`, a 16:9 box of the screen's height,
        // centred (the camera's field of view is vertical, so a wider screen shows more at the sides).
        let parent = screens
            .and_then(|s| s.get("lobby_background"))
            .and_then(|e| trees.get(e).ok())
            .and_then(|t| t.get("SafeArea"));
        if let (true, Some(parent)) = (shown, parent) {
            let image = images.add(Image::new_target_texture(
                SIZE.x,
                SIZE.y,
                TextureFormat::Rgba8UnormSrgb,
                None,
            ));
            let stage = spawn_stage(&mut commands, image.clone(), LAYER, RIG);
            let [camera, _, turn] = stage.entities;
            commands
                .entity(camera)
                .insert(Transform::from_translation(CAMERA));
            commands
                .entity(turn)
                .insert(Transform::from_rotation(Quat::from_rotation_y(
                    FACING_DEG.to_radians(),
                )));
            let frame = commands
                .spawn((
                    Node {
                        position_type: PositionType::Absolute,
                        left: Val::Px(0.0),
                        right: Val::Px(0.0),
                        top: Val::Px(0.0),
                        bottom: Val::Px(0.0),
                        justify_content: JustifyContent::Center,
                        ..default()
                    },
                    ChildOf(parent),
                ))
                .id();
            commands.spawn((
                Node {
                    height: Val::Percent(100.0),
                    aspect_ratio: Some(SIZE.x as f32 / SIZE.y as f32),
                    flex_shrink: 0.0,
                    ..default()
                },
                ImageNode::new(image),
                ChildOf(frame),
            ));
            commands.insert_resource(LobbyStage {
                stage,
                picture: frame,
            });
        }
        return;
    };
    if !shown {
        drop_stage(&mut commands, &lobby.stage, &mut rigs);
        commands.entity(lobby.picture).try_despawn();
        commands.remove_resource::<LobbyStage>();
        return;
    }
    let skin = crate::locker::equipped(&skins.data, &profile).to_owned();
    show_skin(
        &mut commands,
        &mut lobby.stage,
        &mut skins,
        art.as_deref(),
        &mut rigs,
        &server,
        &skin,
    );
    idle_stage(
        &lobby.stage,
        art.as_deref(),
        &mut rigs,
        time.delta_secs(),
        &mut players,
    );
}

pub struct LobbyPlayerPlugin;

impl Plugin for LobbyPlayerPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(
            Update,
            lobby_stage
                .after(crate::menu::MenuSet)
                .run_if(resource_exists::<Skins>),
        );
    }
}
