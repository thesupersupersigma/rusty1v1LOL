//! Unity's radial fill (`Image.Type.Filled`, `FillMethod.Radial360`): the sprite drawn only inside a sector
//! that starts at `fillOrigin` (here the top) and turns `fillAmount` of a full turn, clockwise or not, about the
//! rect's middle.
//! A screen puts [`Radial`] on a converted image node and sets its `amount`; [`draw`] swaps the node's
//! `ImageNode` for a UI material (`radial.wesl`) with the same sprite and colour and keeps it up to date.
use bevy::asset::{embedded_asset, embedded_path, AssetPath};
use bevy::prelude::*;
use bevy::render::render_resource::AsBindGroup;
use bevy::shader::ShaderRef;
use bevy::ui_render::prelude::{MaterialNode, UiMaterial, UiMaterialPlugin};

/// A radially filled image from the top (`fillOrigin` 2, the only origin the drawn ones use): `amount`
/// (`fillAmount`, 0..1), `clockwise` (`fillClockwise`).
#[derive(Component, Debug, Clone, Copy, PartialEq)]
pub struct Radial {
    pub amount: f32,
    pub clockwise: bool,
}

impl Radial {
    fn uniform(&self) -> Vec4 {
        let cw = if self.clockwise { 1.0 } else { 0.0 };
        Vec4::new(self.amount.clamp(0.0, 1.0), cw, 0.0, 0.0)
    }
}

type Fills<'a> = (
    Entity,
    &'a Radial,
    Option<&'a ImageNode>,
    Option<&'a MaterialNode<RadialFill>>,
);

#[derive(Asset, AsBindGroup, TypePath, Debug, Clone)]
pub struct RadialFill {
    /// The image's colour, linear.
    #[uniform(0)]
    color: Vec4,
    /// [`Radial::uniform`].
    #[uniform(1)]
    fill: Vec4,
    #[texture(2)]
    #[sampler(3)]
    image: Handle<Image>,
}

impl UiMaterial for RadialFill {
    fn fragment_shader() -> ShaderRef {
        ShaderRef::Path(
            AssetPath::from_path_buf(embedded_path!("radial.wesl")).with_source("embedded"),
        )
    }
}

pub(super) fn build(app: &mut App) {
    embedded_asset!(app, "radial.wesl");
    app.add_plugins(UiMaterialPlugin::<RadialFill>::default())
        .add_systems(PostUpdate, draw);
}

/// A new [`Radial`] takes over its node's image; a changed one updates its material.
fn draw(
    mut commands: Commands,
    q: Query<Fills, Changed<Radial>>,
    mut materials: ResMut<Assets<RadialFill>>,
) {
    for (e, r, image, material) in &q {
        let fill = r.uniform();
        match (material, image) {
            (Some(m), _) => {
                if materials.get(&m.0).is_some_and(|m| m.fill != fill) {
                    if let Some(mut m) = materials.get_mut(&m.0) {
                        m.fill = fill;
                    }
                }
            }
            (None, Some(i)) => {
                let m = materials.add(RadialFill {
                    color: i.color.to_linear().to_vec4(),
                    fill,
                    image: i.image.clone(),
                });
                commands
                    .entity(e)
                    .remove::<ImageNode>()
                    .insert(MaterialNode(m));
            }
            (None, None) => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// How far round the fill a point of the rect is (`uv` from the top left, 0..1): 0 at the top, growing in the
    /// fill's direction to 1 after a full turn; drawn below the amount. The maths of `radial.wesl`.
    fn turns(r: &Radial, uv: Vec2) -> f32 {
        let p = Vec2::new(uv.x - 0.5, 0.5 - uv.y);
        let cw = (p.x.atan2(p.y) / std::f32::consts::TAU).rem_euclid(1.0);
        if r.clockwise {
            cw
        } else {
            (1.0 - cw).rem_euclid(1.0)
        }
    }

    fn shown(r: &Radial, x: f32, y: f32) -> bool {
        turns(r, Vec2::new(x, y)) < r.amount
    }

    #[test]
    fn a_radial_fill_turns_from_its_origin() {
        // The ability slot's cooldown (`CooldownImage`: counter-clockwise) at 25 %: the top-left quarter of the
        // turn, from 12 o'clock back to 9 o'clock. Up-left (0.25, 0.25) is 1/8 turn round: shown; up-right is 7/8
        // round, the bottom 1/2: not.
        let ccw = Radial {
            amount: 0.25,
            clockwise: false,
        };
        assert!((turns(&ccw, Vec2::new(0.25, 0.25)) - 0.125).abs() < 1e-5);
        assert!(shown(&ccw, 0.25, 0.25));
        assert!(!shown(&ccw, 0.75, 0.25));
        assert!(!shown(&ccw, 0.5, 0.9));
        // The stock refill (`Stocks/Outline`: clockwise) at 50 %: the right half (12 to 6 o'clock).
        let cw = Radial {
            amount: 0.5,
            clockwise: true,
        };
        assert!(shown(&cw, 0.9, 0.5) && shown(&cw, 0.9, 0.1) && shown(&cw, 0.9, 0.9));
        assert!(!shown(&cw, 0.1, 0.5));
        // 75 % clockwise: 3 o'clock is 1/4, 6 o'clock 1/2, 9 o'clock 3/4; a point a little above 9 o'clock
        // (0.1, 0.4) is about 0.79 round: not shown.
        let three = Radial {
            amount: 0.75,
            clockwise: true,
        };
        assert!((turns(&three, Vec2::new(0.9, 0.5)) - 0.25).abs() < 1e-5);
        assert!((turns(&three, Vec2::new(0.5, 0.9)) - 0.5).abs() < 1e-5);
        assert!(shown(&three, 0.2, 0.6));
        assert!(!shown(&three, 0.1, 0.4));
        // Full and empty.
        let full = Radial { amount: 1.0, ..cw };
        let empty = Radial { amount: 0.0, ..cw };
        for (x, y) in [(0.5, 0.0), (0.9, 0.9), (0.1, 0.4), (0.5, 0.5)] {
            assert!(shown(&full, x, y));
            assert!(!shown(&empty, x, y));
        }
        assert_eq!(full.uniform(), Vec4::new(1.0, 1.0, 0.0, 0.0));
        assert_eq!(
            Radial {
                amount: 2.0,
                clockwise: false
            }
            .uniform(),
            Vec4::new(1.0, 0.0, 0.0, 0.0)
        );
    }
}
