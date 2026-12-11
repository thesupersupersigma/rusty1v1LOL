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
//! turn it (`DragToRotate`), its emotes, the `Victory` pose when the lobby opens (`PlaySelectionAnimation`).
//!
//! **The party** (`PartyPlayersManager`, `DEC/PartyPlayersManager.cs`, `DEC/PartyPlayer.cs`): the members stand in
//! `_partyPlayers` order, me first (`MenuPlayer`, slot 0) and then the others as they joined
//! (`PartyRoomConnector.UpdatePartyMembersUI`), each in their equipped skin (`UpdateSkin(info.Skin)`, the skin the
//! backend lists for party members, `docs/port/backend.md` §9.3), idling like the player. Their places are the
//! scene's `PartyPlayer (1)`..`(15)`, all children of `Content` like `MenuPlayer` ([`SLOTS`]). With 3-4 players
//! `Content` moves to `SmallParty`, with 5 or more to `BigParty`, linearly in `_moveTime` = 1 s (`ManageCamera`,
//! `MoveCameToPos`); here the camera moves the other way. The name tags are the party names (`social.rs`) placed where
//! each character's `PlayerData` canvas is: 1.95 above its feet, centred on the character (`PlayerData` #74798).
use bevy::camera::visibility::RenderLayers;
use bevy::prelude::*;
use bevy::render::render_resource::TextureFormat;
use bevy::world_serialization::WorldInstanceReady;

use crate::account::Account;
use crate::character::{CharacterArt, Rigs};
use crate::locker::{drop_stage, idle_stage, show_skin, spawn_stage, Stage};
use crate::menu::{Flow, Phase, Screens};
use crate::profile::Profile;
use crate::skins::{Pick, Skins};
use crate::social::Social;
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

/// One unit of `Content` in the stage's units: a party player's scale 200 is the model's 0.95, so 0.95 / 200
/// (0.004714 m: canvas unit 0.04962 × `PartyPlayers` 0.19 × `Content` 0.5, over 0.9428 / 0.95).
const UNIT: f32 = 0.95 / 200.0;
/// `MenuPlayer`'s local position under `Content`.
const MENU_PLAYER: [f32; 3] = [-50.0, -242.0, -105.0];
/// `PartyPlayer (1)`..`(15)` (`_partyPlayers[1..]`, `MainMenu.unity` transforms #145851, #145853, #145855,
/// #145854, #145857, #145856, #145852, #144513, #144752, #149181, #141746, #135223, #146630, #136641, #151851):
/// local position under `Content`, and the rotation's y and w (a turn about y; scale 200 as `MenuPlayer`).
const SLOTS: [([f32; 3], f32, f32); 15] = [
    ([109.0, -234.0, -59.0], 0.968_583_2, -0.248_689_82),
    ([-209.0, -234.0, -59.0], 0.999_771_1, -0.021_396_013),
    ([252.0, -196.0, 21.0], 0.999_249_8, -0.038_727_82),
    ([-378.0216, -213.0, -3.426_411], 0.998_710_6, -0.050_767_31),
    ([53.0, -185.0, 72.0], 0.998_432, 0.055_978_343),
    ([-120.0, -185.0, 72.0], 0.999_33, -0.036_600_076),
    ([-276.0, -189.0, 71.905_25], 0.997_278_6, -0.073_725_53),
    ([282.0, -196.0, 201.0], 0.997_278_6, -0.073_725_53),
    ([67.0, -185.0, 269.0], 0.999_33, -0.036_600_076),
    ([-143.0, -185.0, 280.0], 0.998_432, 0.055_978_343),
    ([-417.0, -189.0, 233.0], 0.996_917_4, 0.078_459_114),
    ([505.0, -179.0, 369.0], 0.978_147_75, -0.207_911_48),
    ([266.0, -179.0, 437.0], 0.999_249_8, -0.038_727_82),
    ([-270.0, -179.0, 468.0], 0.999_249_8, -0.038_727_82),
    ([-673.0, -179.0, 408.0], 0.978_147_6, 0.207_911_69),
];
/// Where `Content` goes (`_originPos` #338005, `_smallPartyPos` #371663, `_bigPartyPos` #288555): anchored x, y
/// and local z in `PartyPlayers` units (two `Content` units).
const CONTENT_AT: [[f32; 3]; 3] = [[22.0, 24.0, 26.0], [20.0, 31.5, 85.0], [32.0, 24.0, 323.0]];
/// `_moveTime`.
const MOVE_TIME: f32 = 1.0;
/// `PlayerData`'s height over the feet: 1.95 in the character's units (0.95 stage units each).
const TAG_HEIGHT: f32 = 1.95 * 0.95;
/// The rig ids of slots 1..15 (`RIG` is slot 0).
const MEMBER_RIG: u32 = RIG - 1;

/// Where slot `i` stands (0: `MenuPlayer`, at the stage's origin) and its yaw: Unity's z mirrored, so the turn
/// about y is negated.
fn slot(i: usize) -> (Vec3, f32) {
    if i == 0 {
        return (Vec3::ZERO, FACING_DEG);
    }
    let (p, y, w) = SLOTS[i - 1];
    let d = Vec3::new(
        p[0] - MENU_PLAYER[0],
        p[1] - MENU_PLAYER[1],
        -(p[2] - MENU_PLAYER[2]),
    );
    (d * UNIT, -2.0 * y.atan2(w).to_degrees())
}

/// The camera for a party of `players` (`ManageCamera`): `Content` moves away from it, so it moves back.
fn camera_for(players: usize) -> Vec3 {
    let at = CONTENT_AT[match players {
        5.. => 2,
        3..=4 => 1,
        _ => 0,
    }];
    let o = CONTENT_AT[0];
    let shift = Vec3::new(at[0] - o[0], at[1] - o[1], -(at[2] - o[2])) * 2.0 * UNIT;
    CAMERA - shift
}

/// Where a point of the stage shows on the 16:9 picture, in reference units from its centre (y up): the camera
/// looks down -z with Main Camera's 30° vertical field of view.
pub fn on_picture(camera: Vec3, p: Vec3) -> Vec2 {
    let rel = p - camera;
    let t = (FOV_DEG / 2.0).to_radians().tan() * -rel.z;
    let (w, h) = (SIZE.x as f32 / 2.0, SIZE.y as f32 / 2.0);
    Vec2::new(rel.x / (t * w / h) * w, rel.y / t * h)
}

/// `Main Camera`'s field of view.
const FOV_DEG: f32 = 30.0;

/// A party member's character: its slot's entity, the skin on it and its model.
struct Member {
    root: Entity,
    skin: String,
    model: Option<Entity>,
}

/// The models of the lobby (their scenes get its render layer).
#[derive(Component)]
struct OnLobby;

fn on_lobby(
    on: On<WorldInstanceReady>,
    staged: Query<(), With<OnLobby>>,
    children: Query<&Children>,
    mut commands: Commands,
) {
    if staged.get(on.entity).is_ok() {
        for e in children.iter_descendants(on.entity) {
            commands.entity(e).insert(RenderLayers::layer(LAYER));
        }
    }
}

#[derive(Resource)]
struct LobbyStage {
    stage: Stage,
    /// The node showing the texture.
    picture: Entity,
    /// Slots 1.. in use.
    members: Vec<Member>,
    /// The camera's move: from, to, seconds into it.
    camera: (Vec3, Vec3, f32),
}

impl LobbyStage {
    fn camera(&self) -> Vec3 {
        let (from, to, t) = self.camera;
        from.lerp(to, (t / MOVE_TIME).min(1.0))
    }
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
    (account, social, game): (Res<Account>, Res<Social>, Option<Res<crate::boot::Game>>),
    (mut transforms, mut nodes): (Query<&mut Transform>, Query<&mut Node>),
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
                members: Vec::new(),
                camera: (CAMERA, CAMERA, MOVE_TIME),
            });
        }
        return;
    };
    if !shown {
        drop_stage(&mut commands, &lobby.stage, &mut rigs);
        commands.entity(lobby.picture).try_despawn();
        for (i, m) in lobby.members.drain(..).enumerate() {
            commands.entity(m.root).try_despawn();
            rigs.0.remove(&(MEMBER_RIG - i as u32));
        }
        commands.remove_resource::<LobbyStage>();
        return;
    }
    // `MenuPlayer.OnChampionSelected` / `OnSkinEquipped`: the played champion's skin (`EquippedChampionSkin`).
    let skin = game.map_or_else(
        || skins.data.default.clone(),
        |g| crate::champions::worn(&g.data, &profile),
    );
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
    // The party: everyone after me, at their slots, in their skins (`UpdatePartyMembersUI`; slots past the party's
    // size are switched off).
    let me = account.me.as_ref().map(|m| m.id);
    let party = social.members(me);
    let others = party.iter().skip(1).take(SLOTS.len());
    let wanted: Vec<String> = others
        .map(|m| {
            m.skin
                .as_deref()
                .and_then(|id| skins.data.by_id(id))
                .unwrap_or_else(|| skins.data.default_skin())
                .id
                .clone()
        })
        .collect();
    while lobby.members.len() > wanted.len() {
        let i = lobby.members.len() - 1;
        if let Some(m) = lobby.members.pop() {
            commands.entity(m.root).try_despawn();
        }
        rigs.0.remove(&(MEMBER_RIG - i as u32));
    }
    for (i, skin) in wanted.iter().enumerate() {
        if lobby.members.len() <= i {
            let (at, yaw) = slot(i + 1);
            let root = commands
                .spawn((
                    Transform::from_translation(at)
                        .with_rotation(Quat::from_rotation_y(yaw.to_radians())),
                    Visibility::default(),
                    RenderLayers::layer(LAYER),
                ))
                .id();
            lobby.members.push(Member {
                root,
                skin: String::new(),
                model: None,
            });
        }
        let rig = MEMBER_RIG - i as u32;
        let m = &mut lobby.members[i];
        // `PlayerSkinManager.ChangeSkin`, as `locker::show_skin`: the old look stays until the new one has loaded.
        if m.skin != *skin {
            skins.request(&server, skin);
            let (pick, scene) = skins.choose(skin, art.is_some());
            let scene = match (pick, scene, art.as_deref()) {
                (_, Some(s), _) => Some(s),
                (Pick::Character, _, Some(a)) => Some((a.scene.clone(), 0.0)),
                _ => None,
            };
            if let Some((scene, offset)) = scene {
                if let Some(old) = m.model.take() {
                    commands.entity(old).despawn();
                    rigs.0.remove(&rig);
                }
                let model =
                    crate::character::spawn_model(&mut commands, scene, offset, m.root, rig);
                commands.entity(model).insert(OnLobby);
                (m.skin, m.model) = (skin.clone(), Some(model));
            }
        }
        if let (Some(art), Some(r)) = (art.as_deref(), rigs.0.get_mut(&rig)) {
            crate::character::idle(art, r, time.delta_secs(), &mut players);
        }
    }
    // `ManageCamera`: a new target starts a move from where the camera is.
    let target = camera_for(party.len());
    if lobby.camera.1 != target {
        lobby.camera = (lobby.camera(), target, 0.0);
    }
    lobby.camera.2 += time.delta_secs();
    let [camera, ..] = lobby.stage.entities;
    if let Ok(mut t) = transforms.get_mut(camera) {
        t.translation = lobby.camera();
    }
    // The name tags over the characters (`PlayerData`), the party names `social.rs` fills in.
    let names = screens
        .as_ref()
        .and_then(|s| s.get("party_names"))
        .and_then(|e| trees.get(e).ok());
    for i in 0..party.len().min(crate::social::NAME_TAGS) {
        let tag = on_picture(lobby.camera(), slot(i).0 + Vec3::Y * TAG_HEIGHT);
        if let Some(mut n) = names
            .and_then(|t| t.get(&format!("NameContainer{}", i + 1)))
            .and_then(|e| nodes.get_mut(e).ok())
        {
            let (left, top) = (Val::Px(tag.x), Val::Px(-tag.y));
            if n.margin.left != left || n.margin.top != top {
                n.margin.left = left;
                n.margin.top = top;
            }
        }
    }
}

pub struct LobbyPlayerPlugin;

impl Plugin for LobbyPlayerPlugin {
    fn build(&self, app: &mut App) {
        app.add_observer(on_lobby).add_systems(
            Update,
            lobby_stage
                .after(crate::menu::MenuSet)
                .run_if(resource_exists::<Skins>),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn party_players_stand_at_the_scenes_places() {
        // Slot 0 is the player, as before.
        assert_eq!(slot(0), (Vec3::ZERO, FACING_DEG));
        // PartyPlayer (1): (109, -234, -59) - (-50, -242, -105) = (159, 8, 46) units of 0.00475, z mirrored; its
        // turn 2 atan2(0.96858, -0.24869) = 208.8 degrees, mirrored.
        let (at, yaw) = slot(1);
        assert!(
            (at - Vec3::new(0.755_25, 0.038, -0.2185)).length() < 1e-4,
            "{at}"
        );
        assert!((yaw + 208.8).abs() < 0.05, "{yaw}");
        // MenuPlayer's own rotation by the same rule is the 193 degrees the stage already used.
        assert!(
            (-2.0 * 0.993_571_9_f32.atan2(-0.113_203_23).to_degrees() - FACING_DEG).abs() < 0.01
        );
    }

    #[test]
    fn the_camera_moves_back_for_bigger_parties() {
        assert_eq!(camera_for(1), CAMERA);
        assert_eq!(camera_for(2), CAMERA);
        // SmallParty: (20, 31.5, 85) - (22, 24, 26) = (-2, 7.5, 59) of 0.0095, z mirrored, and the camera the
        // other way: (+0.019, -0.07125, +0.5605).
        let small = camera_for(3) - CAMERA;
        assert!(
            (small - Vec3::new(0.019, -0.071_25, 0.5605)).length() < 1e-5,
            "{small}"
        );
        assert_eq!(camera_for(4), camera_for(3));
        // BigParty: (10, 0, 297) of 0.0095: 2.82 m further back.
        assert!((camera_for(5).z - CAMERA.z - 2.8215).abs() < 1e-4);
    }

    #[test]
    fn a_name_tag_floats_over_the_head() {
        // The player's tag 1.8525 up, seen from the camera 4.2137 away: 0.931 / (4.2137 tan 15) of half the
        // height (540) above the centre = 445.3; the camera's 0.0285 to the right puts it 0.0285 / (4.2137 tan 15
        // 16/9) of 960 left = 13.6.
        let p = on_picture(CAMERA, Vec3::Y * TAG_HEIGHT);
        assert!((p.y - 445.3).abs() < 0.5 && (p.x + 13.6).abs() < 0.5, "{p}");
        // The feet: 0.9215 below, at -440.7, near the bottom (540) as the platform is.
        assert!((on_picture(CAMERA, Vec3::ZERO).y + 440.7).abs() < 0.5);
    }
}
