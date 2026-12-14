//! The top panel's currencies (Task 17 B2): `TopPanel/CurrenicesHolder` (`CurrencyManager` with two
//! `CurrencyMeterDisplay`s: LOL coins, LOL tokens) from the signed-in player's wallet ([`Purse`]). Offline or signed
//! out it stays hidden, as the original's needs a login (`CurrencyPanel.UpdateCurrencyEnumerator` waits for one).
//! The meters' "+" opened the store (coin packs for money): left out.
use bevy::prelude::*;

use crate::flying_icons::{FlyingIcons, Kind};
use crate::menu::{set_display, set_text, Flow, Phase, Screens};
use crate::ui::nav::Screen;
use crate::ui::{Label, Tree};
use crate::wallet::Purse;

const HOLDER: &str = "CurrenicesHolder";

/// `{num:n0}`: thousands separated by commas.
pub fn n0(n: u64) -> String {
    let s = n.to_string();
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

/// The screens whose `MenuScreen.ShowCurrency` is on (`OverlayCanvas._menuScreens`, `RE/ui/MainMenu` #173) among
/// this port's: the lobby, the battle pass, the trophy road and the champion overview.
fn shows_currency(s: Screen) -> bool {
    matches!(
        s,
        Screen::Lobby | Screen::BattlePass | Screen::TrophyRoad | Screen::ChampionOverview
    )
}

/// Runs after the menu (which hides the holder whenever it redraws): shows it again where it belongs.
#[allow(clippy::too_many_arguments)]
fn panel(
    purse: Res<Purse>,
    flying: Res<FlyingIcons>,
    flow: Res<Flow>,
    screens: Res<Screens>,
    trees: Query<&Tree>,
    mut nodes: Query<&mut Node>,
    mut texts: Query<&mut Text>,
    labels: Query<&Label>,
    mut images: Query<&mut ImageNode>,
    server: Res<AssetServer>,
) {
    let Some(top) = screens.get("top_panel").and_then(|e| trees.get(e).ok()) else {
        return;
    };
    let w = purse.me.as_ref().filter(|_| {
        matches!(flow.phase, Phase::Menu | Phase::Queue) && shows_currency(flow.nav.current())
    });
    set_display(&mut nodes, top.get(HOLDER), w.is_some());
    let Some(w) = w else { return };
    // While its icons fly the meter shows the old amount, then counts up (`flying_icons.rs`).
    let shown = |kind, value| flying.meter(kind).unwrap_or(value);
    for (meter, value, plus) in [
        ("CoinMeter", shown(Kind::Coins, w.coins), "dark (1)"),
        ("LoLTokensMeters", shown(Kind::Tokens, w.tokens), "dark"),
    ] {
        let at = |p: &str| top.get(&format!("{HOLDER}/{meter}/Button/{p}"));
        set_text(&mut texts, &labels, at("CoinAmountText (TMP)"), &n0(value));
        set_display(&mut nodes, at(plus), false);
    }
    // `CurrencyMeterDisplay.Init`: the tokens meter's icon is the LT currency's (the scene's is the coin).
    if let Some(mut i) = top
        .get(&format!("{HOLDER}/LoLTokensMeters/Button/coin"))
        .and_then(|e| images.get_mut(e).ok())
    {
        let token = server.load("ui/sprites/lol-token.png");
        if i.image != token {
            i.image = token;
        }
    }
}

pub struct CurrencyPlugin;

impl Plugin for CurrencyPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(
            Update,
            panel
                .after(crate::menu::MenuSet)
                .run_if(resource_exists::<Screens>),
        );
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn thousands_like_n0() {
        assert_eq!(super::n0(0), "0");
        assert_eq!(super::n0(999), "999");
        assert_eq!(super::n0(1250), "1,250");
        assert_eq!(super::n0(1_000_000), "1,000,000");
    }
}
