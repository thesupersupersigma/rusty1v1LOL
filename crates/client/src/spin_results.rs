//! What a spin paid (Task 20, `docs/port/ui.md` §20): the original's `GachaSkinsResults` screen
//! (`OverlayCanvas/GachaSkinsResultsScreen` #40719, `DEC/GachaSkins/GachaSkinsResults.cs`), which
//! `RouletteSpinHandler.SpinRoulette` switches to after every roulette spin (`RouletteSpinHandler.cs:79`). The
//! port's wheel pays coins, tokens, shards and spins: all shown as the original shows a currency
//! (`ShowCurrencyReward`); its skin, emote, equipment, weapon skin and champion branches have nothing to show here.
use bevy::prelude::*;
use rusty1v1_data::rewards::{Reward, RewardType};

use crate::boxes::Look;
use crate::character::{CharacterArt, Rigs};
use crate::locker::{drop_stage, idle_stage, show_skin, spawn_stage, Stage, TEXTURE_SIZE};
use crate::profile::Profile;
use crate::roulette::{picture, title};
use crate::skins::Skins;
use crate::ui::clip::ClipPlayer;
use crate::ui::{Clicked, Tree, Ui};

/// Its own render layer and rig id (the champion screens' are 11 and `u32::MAX - 4`).
const LAYER: usize = 12;
const RIG: u32 = u32::MAX - 5;

#[derive(Resource, Default)]
pub struct SpinResults {
    queued: Option<Reward>,
    active: Option<Active>,
}

impl SpinResults {
    /// `GachaSkinsResults.Init` + `SwitchToScreen(ScreenName.GachaSkinsResults)`.
    pub fn show(&mut self, reward: Reward) {
        self.queued = Some(reward);
    }
}

struct Active {
    holder: Entity,
    background: Entity,
    tree: Entity,
    reward: Reward,
    started: bool,
    stage: Stage,
    /// What the stage draws into.
    picture: Handle<Image>,
}

/// `_gachaSkinsUIConfig.ProductUIConfig[type][rarity].ResultsScreenConfig.BgImage` (`SetUIParameters`;
/// `EXP/MonoBehaviour/GachaSkinsUIConfig.asset`): Coins `lol coins`, LoLTokens `tokens`; shards (as Champion) and
/// spins (as None) `gray` **(inferred)**, rarity Common **(inferred)**.
fn background(r: &Reward) -> &'static str {
    match r.kind {
        RewardType::LOLCoins => "lol coins",
        RewardType::LOLTokens => "tokens",
        _ => "gray",
    }
}

#[allow(clippy::too_many_arguments)]
fn run(
    mut commands: Commands,
    mut results: ResMut<SpinResults>,
    mut clicked: MessageReader<Clicked>,
    trees: Query<&Tree>,
    ui: Option<Res<Ui>>,
    server: Res<AssetServer>,
    mut look: Look,
    mut images: ResMut<Assets<Image>>,
    (profile, time): (Res<Profile>, Res<Time>),
    (mut skins, art, mut rigs): (ResMut<Skins>, Option<Res<CharacterArt>>, ResMut<Rigs>),
    mut players: Query<&mut AnimationPlayer>,
) {
    let Some(ui) = ui else { return };
    if results.active.is_none() {
        if let Some(reward) = results.queued.take() {
            let holder = commands
                .spawn((
                    Node {
                        position_type: PositionType::Absolute,
                        width: Val::Percent(100.0),
                        height: Val::Percent(100.0),
                        ..default()
                    },
                    GlobalZIndex(46),
                ))
                .id();
            let background = ui.spawn(
                &mut commands,
                &server,
                "spin_results_background",
                holder,
                true,
            );
            let tree = ui.spawn(&mut commands, &server, "spin_results", holder, true);
            let (Some(background), Some(tree)) = (background, tree) else {
                commands.entity(holder).despawn();
                return;
            };
            let image = images.add(Image::new_target_texture(
                TEXTURE_SIZE,
                TEXTURE_SIZE,
                bevy::render::render_resource::TextureFormat::Rgba8UnormSrgb,
                None,
            ));
            results.active = Some(Active {
                holder,
                background,
                tree,
                reward,
                started: false,
                stage: spawn_stage(&mut commands, image.clone(), LAYER, RIG),
                picture: image,
            });
        }
    }
    let Some(a) = results.active.as_mut() else {
        return;
    };
    let (Ok(tree), Ok(back)) = (trees.get(a.tree), trees.get(a.background)) else {
        return;
    };
    let at = |p: &str| tree.get(p);
    if !a.started {
        a.started = true;
        let text = |key, default: &str| {
            (ui.texts.entry("Roulette spin rewards", key))
                .unwrap_or(default)
                .to_owned()
        };
        // `SetLocalizations`: `gacha_skin_result_you_recieved`, `rewards_ok_button`.
        let title_at = "Holder/ProductTitleHolder/ProductTitle";
        look.text(
            at(&format!("{title_at}/Text_Head")),
            &text(49_182_784_253_952, "You recieved"),
        );
        let buttons = "Holder/ButtonsHolder";
        look.text(
            at(&format!("{buttons}/Button_Ok/Text_Ok")),
            &text(48_398_076_112_896, "Ok"),
        );
        // Both roots are off in the scene: `SwitchToScreen` switches them on.
        look.show(at(""), true);
        look.show(back.get(""), true);
        // `SetUIParameters`: the background of the product's type.
        look.sprite(back.get("MenuBackground"), background(&a.reward));
        // `ShowCurrencyReward`: the amount on the tier plate, the currency's name as the title, its picture.
        look.text(
            at(&format!("{title_at}/ProductTier/Text (TMP)")),
            &a.reward.amount.to_string(),
        );
        look.text(
            at(&format!("{title_at}/Text (TMP)")),
            &title(&ui, &a.reward),
        );
        let product = at("ItemPreview/Image_Product_Currency");
        look.show(product, true);
        look.sprite(product, picture(&a.reward));
        // `ToggleUIForNonSkinReward`: no Equip, no skin, no duplicate sign, no Convert; Ok; and the green sign,
        // which its last line switches on again (`_equipSuccessGraphic.gameObject.SetActive(true)`).
        look.show(at(&format!("{buttons}/Button_Equip")), false);
        look.show(at(&format!("{buttons}/Button_Convert")), false);
        look.show(at(&format!("{buttons}/Button_Ok")), true);
        look.show(at("Holder/ProductTitleHolder/DuplicateHolder"), false);
        look.show(at("Holder/ProductHolder/PlayerTexture"), false);
        look.show(at("Holder/ProductHolder/EquipSucces"), true);
        // `_bgCharacterHolder.SetActive(true)`: the character standing in the background (`StorePlayer`), drawn
        // by a stage of its own into the holder. Its skin is the player's equipped one and the framing the locker
        // preview's **(inferred)**: both are set at run time in the original.
        if let Some(parent) = back.get("CharacterHolder") {
            look.show(Some(parent), true);
            commands.spawn((
                Node {
                    position_type: PositionType::Absolute,
                    height: Val::Percent(100.0),
                    aspect_ratio: Some(1.0),
                    align_self: AlignSelf::Center,
                    justify_self: JustifySelf::Center,
                    ..default()
                },
                ImageNode::new(a.picture.clone()),
                ChildOf(parent),
            ));
        }
        // The screen's Animator (`GachaSkinsSuccessBackground.controller`): `MaskedOpening` once.
        commands.spawn(ClipPlayer::new(
            a.tree,
            "spin_results",
            "",
            &["MaskedOpening"],
        ));
        return;
    }
    let skin = (profile.skin.clone()).unwrap_or_else(|| skins.data.default.clone());
    show_skin(
        &mut commands,
        &mut a.stage,
        &mut skins,
        art.as_deref(),
        &mut rigs,
        &server,
        &skin,
    );
    idle_stage(
        &a.stage,
        art.as_deref(),
        &mut rigs,
        time.delta_secs(),
        &mut players,
    );
    // `OnOkClicked`: `SwitchToLastScreen` (the screen under this one).
    let ok = clicked
        .read()
        .any(|c| c.screen == "spin_results" && c.name() == "Button_Ok");
    if ok {
        drop_stage(&mut commands, &a.stage, &mut rigs);
        commands.entity(a.holder).despawn();
        results.active = None;
    }
}

pub struct SpinResultsPlugin;

impl Plugin for SpinResultsPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<SpinResults>().add_systems(
            Update,
            run.after(crate::menu::MenuSet)
                .run_if(resource_exists::<Skins>),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_background_is_the_product_types() {
        let r = |kind| Reward::new(kind, 1);
        assert_eq!(background(&r(RewardType::LOLCoins)), "lol coins");
        assert_eq!(background(&r(RewardType::LOLTokens)), "tokens");
        assert_eq!(background(&r(RewardType::Blueprints)), "gray");
        assert_eq!(background(&r(RewardType::Spin)), "gray");
    }
}
