//! The material of the zone wall and of the waiting platform's dissolve (Task 20, `--without storm`): the
//! original's two Shader Graphs, `Zone_Shader` and `DissolvePlatform`, as one Bevy material (`storm.wesl`,
//! which says where every number comes from). `zone_view.rs` and `br_view.rs` use it. Drawing only.
use bevy::asset::{embedded_asset, embedded_path, AssetPath};
use bevy::mesh::MeshVertexBufferLayoutRef;
use bevy::pbr::{Material, MaterialPipeline, MaterialPipelineKey, MaterialPlugin};
use bevy::prelude::*;
use bevy::render::render_resource::{
    AsBindGroup, RenderPipelineDescriptor, ShaderType, SpecializedMeshPipelineError,
};
use bevy::shader::ShaderRef;

/// `Zone_Material.mat`: `Vector2_Tiling` (3, 1), `Vector2_Offset` (0, 0), `scroll_speed` -0.05,
/// `Vector1_35e2...` ("zone_fade") 1.1.
const WALL_TILING: Vec2 = Vec2::new(3.0, 1.0);
const WALL_SCROLL: f32 = -0.05;
const WALL_FADE: f32 = 1.1;
/// `BR_Waiting_Platform_Dissolve.mat`: `_EdgeColor`.
const EDGE_COLOR: Vec4 = Vec4::new(0.003_693_494, 0.667_563_3, 0.783_018_9, 1.0);

/// The shader's numbers (`storm.wesl` `Storm`).
#[derive(Debug, Clone, Copy, PartialEq, ShaderType)]
pub struct Storm {
    /// 0 the wall, 1 the dissolve; `zone_total_alpha` or `_DissolvePhase`; zone_fade; scroll_speed.
    pub kind: Vec4,
    pub tiling: Vec4,
    /// The wall renderer's scale along x and y.
    pub scale: Vec4,
    /// The dissolve: `_Color` and `_EdgeColor` as authored, the base map's tiling.
    pub color: Vec4,
    pub edge: Vec4,
    pub uv: Vec4,
    /// As `toon::Toon`: `render20.rs` writes both.
    pub scene: Vec4,
    pub sh: [Vec4; 7],
}

#[derive(Asset, AsBindGroup, TypePath, Debug, Clone)]
pub struct StormMaterial {
    #[uniform(0)]
    pub storm: Storm,
    /// The wall's `Texture2D_3847B41F` (`zone_texture`), or the dissolving surface's `_BaseMap`.
    #[texture(1)]
    #[sampler(2)]
    pub base: Option<Handle<Image>>,
    /// The dissolve's noise (`death_texture`).
    #[texture(3)]
    pub noise: Option<Handle<Image>>,
}

impl StormMaterial {
    fn new(kind: f32, base: Option<Handle<Image>>, noise: Option<Handle<Image>>) -> Self {
        Self {
            storm: Storm {
                kind: Vec4::new(kind, 0.0, WALL_FADE, WALL_SCROLL),
                tiling: WALL_TILING.extend(0.0).extend(0.0),
                scale: Vec4::ONE,
                color: Vec4::ONE,
                edge: EDGE_COLOR,
                uv: Vec4::new(1.0, 1.0, 0.0, 0.0),
                scene: Vec4::ZERO,
                sh: [Vec4::ZERO; 7],
            },
            base,
            noise,
        }
    }

    /// The zone wall with its texture; `set_wall` gives it the frame's numbers.
    pub fn wall(texture: Handle<Image>) -> Self {
        Self::new(0.0, Some(texture), None)
    }

    /// `zone_total_alpha` (the wall's fade-in) and the renderer's scale (`unity_ObjectToWorld`'s x and y
    /// columns: the texture keeps its size on a shrinking wall).
    pub fn set_wall(&mut self, alpha: f32, scale: Vec2) {
        self.storm.kind.y = alpha;
        self.storm.scale = scale.extend(0.0).extend(0.0);
    }

    /// Whether [`Self::set_wall`] would change nothing.
    pub fn is_wall(&self, alpha: f32, scale: Vec2) -> bool {
        self.storm.kind.y == alpha && self.storm.scale == scale.extend(0.0).extend(0.0)
    }

    /// A surface on its way out (`DissolveEffect.SwitchToDissolveMaterial`: the dissolve material with the
    /// surface's own `_BaseMap` and `_Color`); `color` as authored (gamma), `uv` the base map's tiling.
    pub fn dissolve(
        base: Option<Handle<Image>>,
        color: Vec4,
        uv: Vec4,
        noise: Handle<Image>,
    ) -> Self {
        let mut m = Self::new(1.0, base, Some(noise));
        m.storm.color = color;
        m.storm.uv = uv;
        m
    }

    pub fn phase(&self) -> f32 {
        self.storm.kind.y
    }

    /// `_DissolvePhase`: 0 whole, 1 gone.
    pub fn set_phase(&mut self, phase: f32) {
        self.storm.kind.y = phase;
    }
}

impl Material for StormMaterial {
    fn fragment_shader() -> ShaderRef {
        ShaderRef::Path(
            AssetPath::from_path_buf(embedded_path!("storm.wesl")).with_source("embedded"),
        )
    }

    /// Both graphs draw both faces (the wall's mesh has an inner and an outer skin, the dissolve graph culls
    /// nothing).
    fn specialize(
        _: &MaterialPipeline,
        descriptor: &mut RenderPipelineDescriptor,
        _: &MeshVertexBufferLayoutRef,
        _: MaterialPipelineKey<Self>,
    ) -> Result<(), SpecializedMeshPipelineError> {
        descriptor.primitive.cull_mode = None;
        Ok(())
    }

    /// The wall blends (`SrcAlpha OneMinusSrcAlpha`, no depth write); the dissolve is solid with holes.
    fn alpha_mode(&self) -> AlphaMode {
        if self.storm.kind.x < 0.5 {
            AlphaMode::Blend
        } else {
            AlphaMode::Opaque
        }
    }
}

pub struct StormPlugin;

impl Plugin for StormPlugin {
    fn build(&self, app: &mut App) {
        embedded_asset!(app, "storm.wesl");
        app.add_plugins(MaterialPlugin::<StormMaterial>::default());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_materials_carry_the_graphs_numbers() {
        let mut wall = StormMaterial::wall(Handle::default());
        wall.set_wall(0.5, Vec2::new(1.27, 2.54));
        // kind 0, zone_total_alpha, zone_fade 1.1, scroll_speed -0.05; Vector2_Tiling (3, 1).
        assert_eq!(wall.storm.kind, Vec4::new(0.0, 0.5, 1.1, -0.05));
        assert_eq!(wall.storm.tiling.truncate(), Vec3::new(3.0, 1.0, 0.0));
        assert_eq!(
            wall.storm.scale.truncate().truncate(),
            Vec2::new(1.27, 2.54)
        );
        assert_eq!(wall.alpha_mode(), AlphaMode::Blend);
        assert!(
            wall.is_wall(0.5, Vec2::new(1.27, 2.54)) && !wall.is_wall(0.6, Vec2::new(1.27, 2.54))
        );
        let mut gone = StormMaterial::dissolve(None, Vec4::ONE, Vec4::ONE, Handle::default());
        gone.set_phase(0.25);
        assert_eq!(gone.storm.kind.truncate(), Vec3::new(1.0, 0.25, 1.1));
        assert_eq!(gone.storm.edge.y, 0.667_563_3);
        assert_eq!(gone.alpha_mode(), AlphaMode::Opaque);
    }
}
