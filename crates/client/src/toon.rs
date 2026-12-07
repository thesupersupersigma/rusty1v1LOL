//! Toon shading (`docs/port/character.md` "Toon shading"): the original draws its characters with a
//! Toony Colors Pro 2 shader (`PlayerToonShader` and its Mythic, Emission and Transparent variants). This
//! is a Bevy material with the same model, fed with the numbers of each Unity material that `charbake` keeps
//! in the GLB's material extras. Drawing only.
use bevy::asset::{embedded_asset, embedded_path, AssetPath};
use bevy::mesh::MeshVertexBufferLayoutRef;
use bevy::pbr::{Material, MaterialPipeline, MaterialPipelineKey, MaterialPlugin};
use bevy::prelude::*;
use bevy::render::render_resource::{
    AsBindGroup, RenderPipelineDescriptor, ShaderType, SpecializedMeshPipelineError,
};
use bevy::shader::ShaderRef;
use serde_json::{Map, Value};

/// The numbers the shader reads, as the Unity material has them (colours in linear space).
#[derive(Debug, Clone, Copy, PartialEq, ShaderType)]
pub struct Toon {
    /// `_Color`: multiplies the albedo texture.
    pub color: Vec4,
    /// `_HColor`, `_SColor`: the colour of the lit and the shaded side.
    pub h_color: Vec4,
    pub s_color: Vec4,
    /// `_SpecularColor`.
    pub spec_color: Vec4,
    /// `_RimColor` (alpha = strength).
    pub rim_color: Vec4,
    /// `_Emission1`: multiplies the emission texture (HDR).
    pub emission: Vec4,
    /// `_RampThreshold`, `_RampSmoothing`, `_LightWrapFactor`; the fourth is the hit flash.
    pub ramp: Vec4,
    /// `_SpecularRoughnessPBR`, `_SpecularShadowAttenuation`, `_RimMin`, `_RimMax`.
    pub spec: Vec4,
    /// Rim drawn, texture alpha is the opacity.
    pub flags: Vec4,
    /// Texture tiling: scale x, y, offset x, y (Unity's `_BaseMap_ST`).
    pub uv: Vec4,
}

#[derive(Asset, AsBindGroup, TypePath, Debug, Clone)]
#[bind_group_data(ToonKey)]
pub struct ToonMaterial {
    #[uniform(0)]
    pub toon: Toon,
    /// `_BaseMap`.
    #[texture(1)]
    #[sampler(2)]
    pub base: Option<Handle<Image>>,
    /// `_Emission`.
    #[texture(3)]
    pub emission: Option<Handle<Image>>,
    /// The material blends with what is behind it (the face's eyes and mouth).
    pub blend: bool,
    /// Both sides drawn: building pieces, whose edit shapes are mirrored with a negative scale.
    pub double_sided: bool,
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub struct ToonKey {
    double_sided: bool,
}

impl From<&ToonMaterial> for ToonKey {
    fn from(m: &ToonMaterial) -> Self {
        Self {
            double_sided: m.double_sided,
        }
    }
}

impl Material for ToonMaterial {
    fn fragment_shader() -> ShaderRef {
        ShaderRef::Path(
            AssetPath::from_path_buf(embedded_path!("toon.wesl")).with_source("embedded"),
        )
    }

    fn specialize(
        _: &MaterialPipeline,
        descriptor: &mut RenderPipelineDescriptor,
        _: &MeshVertexBufferLayoutRef,
        key: MaterialPipelineKey<Self>,
    ) -> Result<(), SpecializedMeshPipelineError> {
        if key.bind_group_data.double_sided {
            descriptor.primitive.cull_mode = None;
        }
        Ok(())
    }

    fn alpha_mode(&self) -> AlphaMode {
        if self.blend {
            AlphaMode::Blend
        } else {
            AlphaMode::Opaque
        }
    }
}

fn number(props: &Map<String, Value>, key: &str, default: f32) -> f32 {
    props
        .get(key)
        .and_then(Value::as_f64)
        .map_or(default, |v| v as f32)
}

/// A colour property: Unity stores it as authored (sRGB), the shader lights in linear space.
fn colour(props: &Map<String, Value>, key: &str, default: [f32; 4]) -> Vec4 {
    let c = props
        .get(key)
        .and_then(Value::as_array)
        .and_then(|a| {
            let v: Vec<f32> = a
                .iter()
                .filter_map(|v| v.as_f64().map(|v| v as f32))
                .collect();
            <[f32; 4]>::try_from(v).ok()
        })
        .unwrap_or(default);
    let l = Color::srgb(c[0], c[1], c[2]).to_linear();
    Vec4::new(l.red, l.green, l.blue, c[3])
}

impl ToonMaterial {
    /// From the extras `charbake` writes (`{"shader": .., "props": {..}}`) and what the glTF loader
    /// made of the material (`color` is linear, `blend` its alpha mode).
    pub fn from_extras(
        extras: &Value,
        color: LinearRgba,
        base: Option<Handle<Image>>,
        emission: Option<Handle<Image>>,
        blend: bool,
    ) -> Option<Self> {
        let props = extras.get("props")?.as_object()?;
        let hdr = props
            .get("_Emission1")
            .and_then(Value::as_array)
            .map(|a| {
                let v: Vec<f32> = a
                    .iter()
                    .filter_map(|v| v.as_f64().map(|v| v as f32))
                    .collect();
                Vec4::new(v[0], v[1], v[2], 1.0)
            })
            .unwrap_or(Vec4::ZERO);
        Some(Self {
            toon: Toon {
                color: Vec4::new(color.red, color.green, color.blue, color.alpha),
                h_color: colour(props, "_HColor", [0.75, 0.75, 0.75, 1.0]),
                s_color: colour(props, "_SColor", [0.2, 0.2, 0.2, 1.0]),
                spec_color: colour(props, "_SpecularColor", [0.5, 0.5, 0.5, 1.0]),
                rim_color: colour(props, "_RimColor", [0.8, 0.8, 0.8, 0.5]),
                emission: if emission.is_some() { hdr } else { Vec4::ZERO },
                ramp: Vec4::new(
                    number(props, "_RampThreshold", 0.5),
                    number(props, "_RampSmoothing", 0.5),
                    number(props, "_LightWrapFactor", 0.5),
                    0.0,
                ),
                spec: Vec4::new(
                    number(props, "_SpecularRoughnessPBR", 0.5),
                    number(props, "_SpecularShadowAttenuation", 0.25),
                    number(props, "_RimMin", 0.5),
                    number(props, "_RimMax", 1.0),
                ),
                flags: Vec4::new(
                    f32::from(u8::from(number(props, "_UseRim", 0.0) > 0.5)),
                    f32::from(u8::from(blend)),
                    0.0,
                    0.0,
                ),
                uv: Vec4::new(1.0, 1.0, 0.0, 0.0),
            },
            base,
            emission,
            blend,
            double_sided: false,
        })
    }

    /// `FadeToonShader` of the building pieces, with `Material/Builds_Brick.mat`'s numbers (the piece GLBs
    /// carry no extras); its `_Color` is white, so `base` alone colours it.
    pub fn brick(base: Option<Handle<Image>>) -> Self {
        let props = serde_json::json!({"props": {
            "_HColor": [0.6392157, 0.6627451, 0.7490196, 1.0], "_SColor": [0.32941177, 0.36078432, 0.5529412, 1.0],
            "_RampThreshold": 0.5, "_RampSmoothing": 0.2, "_LightWrapFactor": 1.0,
            "_SpecularColor": [0.0, 0.0, 0.0, 1.0], "_SpecularShadowAttenuation": 0.0, "_SpecularRoughnessPBR": 0.5,
        }});
        let mut m =
            Self::from_extras(&props, LinearRgba::WHITE, base, None, false).expect("props are set");
        m.double_sided = true;
        m
    }

    /// `BasicToonShader` (`FadeToonShader`'s sibling on the map) with `Material/Ground08.mat`'s numbers,
    /// tiled like the ground cube's material (`scale` times, moved by `offset`).
    pub fn ground(
        base: Option<Handle<Image>>,
        color: LinearRgba,
        scale: Vec2,
        offset: Vec2,
    ) -> Self {
        let props = serde_json::json!({"props": {
            "_HColor": [0.7058824, 0.7058824, 0.7058824, 1.0], "_SColor": [0.13725491, 0.13725491, 0.13725491, 1.0],
            "_RampThreshold": 0.4, "_RampSmoothing": 1.0, "_LightWrapFactor": 1.0,
            "_SpecularColor": [0.5, 0.5, 0.5, 1.0], "_SpecularShadowAttenuation": 0.25, "_SpecularRoughnessPBR": 0.9,
        }});
        let mut m = Self::from_extras(&props, color, base, None, false).expect("props are set");
        m.toon.uv = Vec4::new(scale.x, scale.y, offset.x, offset.y);
        m
    }

    /// The hit flash (`PlayerEffects`' tint, drawn as a white wash like the capsules').
    pub fn set_flash(&mut self, amount: f32) {
        self.toon.ramp.w = amount;
    }
}

pub struct ToonPlugin;

impl Plugin for ToonPlugin {
    fn build(&self, app: &mut App) {
        embedded_asset!(app, "toon.wesl");
        app.add_plugins(MaterialPlugin::<ToonMaterial>::default());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_material_reads_its_numbers() {
        let extras = json!({"shader": "PlayerToonShader", "props": {
            "_HColor": [1.0, 1.0, 1.0, 1.0], "_SColor": [0.0, 0.0, 0.0, 1.0], "_RampThreshold": 0.733,
            "_RampSmoothing": 0.344, "_LightWrapFactor": 0.96, "_UseRim": 1.0, "_RimMin": 0.53, "_RimMax": 1.06,
            "_RimColor": [0.35, 1.0, 1.0, 0.5], "_SpecularRoughnessPBR": 0.454,
        }});
        let m = ToonMaterial::from_extras(&extras, LinearRgba::WHITE, None, None, false).unwrap();
        assert_eq!(m.toon.ramp.truncate(), Vec3::new(0.733, 0.344, 0.96));
        assert_eq!(
            m.toon.spec,
            Vec4::new(0.454, 0.25, 0.53, 1.06),
            "the shadow attenuation falls back"
        );
        assert_eq!(m.toon.flags, Vec4::new(1.0, 0.0, 0.0, 0.0));
        assert_eq!(m.toon.h_color, Vec4::ONE);
        // Rim alpha stays a strength; the colour goes to linear.
        assert_eq!(m.toon.rim_color.w, 0.5);
        assert!(m.toon.rim_color.x < 0.35);
        // No extras, no toon material.
        assert!(
            ToonMaterial::from_extras(&json!({}), LinearRgba::WHITE, None, None, false).is_none()
        );
    }

    #[test]
    fn pieces_and_ground_use_their_materials() {
        let b = ToonMaterial::brick(None);
        assert_eq!(b.toon.ramp, Vec4::new(0.5, 0.2, 1.0, 0.0));
        assert_eq!(
            b.toon.spec_color.truncate(),
            Vec3::ZERO,
            "no highlight on bricks"
        );
        assert_eq!(b.toon.uv, Vec4::new(1.0, 1.0, 0.0, 0.0));
        let g = ToonMaterial::ground(
            None,
            LinearRgba::WHITE,
            Vec2::splat(10.0),
            Vec2::splat(0.25),
        );
        assert_eq!(g.toon.ramp.truncate(), Vec3::new(0.4, 1.0, 1.0));
        assert_eq!(g.toon.uv, Vec4::new(10.0, 10.0, 0.25, 0.25));
    }

    #[test]
    fn emission_needs_a_texture() {
        let extras = json!({"shader": "PlayerToonShaderMythic_Specular_0", "props": {"_Emission1": [4.0, 4.0, 4.0, 1.0]}});
        let m = ToonMaterial::from_extras(&extras, LinearRgba::WHITE, None, None, true).unwrap();
        assert_eq!(m.toon.flags, Vec4::new(0.0, 1.0, 0.0, 0.0));
        assert_eq!(m.toon.emission, Vec4::ZERO, "no emission texture, no glow");
        let with = ToonMaterial::from_extras(
            &extras,
            LinearRgba::WHITE,
            None,
            Some(Handle::default()),
            true,
        )
        .unwrap();
        assert_eq!(with.toon.emission, Vec4::new(4.0, 4.0, 4.0, 1.0));
    }
}
