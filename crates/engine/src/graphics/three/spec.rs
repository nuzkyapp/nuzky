//! What an agent writes under a scene's `three`. Unknown fields are errors, as in the rest of the scene.

use serde::Deserialize;

use super::expr::NumSpec;

/// One number for every axis, or one for each.
#[derive(Deserialize, Clone, Debug)]
#[serde(untagged)]
pub enum Sides {
    Each(Vec<NumSpec>),
    One(NumSpec),
}

#[derive(Deserialize, Clone, Debug)]
#[serde(untagged)]
pub enum Size {
    One(f32),
    Each(Vec<f32>),
}

#[derive(Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum Front {
    Person,
}

#[derive(Deserialize, Clone, Debug, Default)]
#[serde(default, deny_unknown_fields, rename_all = "camelCase")]
pub struct ThreeSpec {
    pub camera: CameraSpec,
    pub lights: Option<Vec<LightSpec>>,
    pub env: EnvSpec,
    pub objects: Vec<ObjectSpec>,
    pub floor: Option<PlaneSpec>,
    pub wall: Option<PlaneSpec>,
    pub background: Option<String>,
    pub background_opacity: Option<NumSpec>,
    pub dim: Option<NumSpec>,
    pub glow: Option<NumSpec>,
    pub opacity: Option<NumSpec>,
    pub view: Option<[f32; 4]>,
    /// Who stays in front of the scene: the person in the main footage.
    pub front: Option<Front>,
    pub feather: Option<f32>,
}

#[derive(Deserialize, Clone, Debug, Default)]
#[serde(default, deny_unknown_fields, rename_all = "camelCase")]
pub struct CameraSpec {
    #[serde(alias = "pos")]
    pub position: Option<Sides>,
    #[serde(alias = "lookAt")]
    pub target: Option<Sides>,
    pub fov: Option<NumSpec>,
    pub roll: Option<NumSpec>,
    pub focus: Option<NumSpec>,
    pub aperture: Option<NumSpec>,
}

#[derive(Deserialize, Clone, Debug, Default)]
#[serde(default, deny_unknown_fields, rename_all = "camelCase")]
pub struct LightSpec {
    #[serde(rename = "type")]
    pub kind: String,
    #[serde(alias = "pos")]
    pub position: Option<Sides>,
    #[serde(alias = "lookAt")]
    pub target: Option<Sides>,
    pub color: Option<String>,
    pub intensity: Option<NumSpec>,
    pub angle: Option<NumSpec>,
    pub soft: Option<f32>,
    pub haze: Option<NumSpec>,
    pub shadow: Option<bool>,
}

#[derive(Deserialize, Clone, Debug, Default)]
#[serde(default, deny_unknown_fields, rename_all = "camelCase")]
pub struct EnvSpec {
    pub top: Option<String>,
    pub side: Option<String>,
    pub bottom: Option<String>,
    pub rim: Option<String>,
    pub rim_intensity: Option<f32>,
    pub intensity: Option<NumSpec>,
    pub footage: Option<f32>,
    pub shade: Option<f32>,
    pub boxes: Option<Vec<BoxSpec>>,
}

#[derive(Deserialize, Clone, Debug)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct BoxSpec {
    pub position: [f32; 3],
    pub size: [f32; 2],
    #[serde(default)]
    pub color: Option<String>,
    #[serde(default)]
    pub intensity: Option<f32>,
}

#[derive(Deserialize, Clone, Debug)]
#[serde(untagged)]
pub enum PlaneSpec {
    At(NumSpec),
    Full(PlaneFull),
}

#[derive(Deserialize, Clone, Debug)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct PlaneFull {
    pub at: NumSpec,
    #[serde(default)]
    pub color: Option<String>,
    #[serde(default)]
    pub shadow: Option<NumSpec>,
    #[serde(default)]
    pub size: Option<f32>,
    #[serde(default)]
    pub roughness: Option<f32>,
}

impl Default for PlaneFull {
    fn default() -> Self {
        let at = NumSpec::Anim(crate::graphics::scene::AnimSpec::Const(0.0));
        PlaneFull { at, color: None, shadow: None, size: None, roughness: None }
    }
}

#[derive(Deserialize, Clone, Debug, Default)]
#[serde(default, deny_unknown_fields, rename_all = "camelCase")]
pub struct MotionSpec {
    #[serde(alias = "pos")]
    pub position: Option<Sides>,
    #[serde(alias = "rot")]
    pub rotation: Option<Sides>,
    pub scale: Option<Sides>,
}

#[derive(Deserialize, Clone, Debug)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct Points {
    #[serde(default)]
    pub text: Option<String>,
    #[serde(default)]
    pub d: Option<String>,
    #[serde(default)]
    pub size: Option<f32>,
    #[serde(default)]
    pub font: Option<String>,
    #[serde(default)]
    pub weight: Option<u16>,
}

#[derive(Deserialize, Clone, Debug, Default)]
#[serde(default, deny_unknown_fields, rename_all = "camelCase")]
pub struct ObjectSpec {
    #[serde(rename = "type")]
    pub kind: String,
    pub id: Option<String>,
    #[serde(alias = "pos")]
    pub position: Option<Sides>,
    #[serde(alias = "rot")]
    pub rotation: Option<Sides>,
    pub scale: Option<Sides>,
    pub count: Option<usize>,
    pub each: Option<MotionSpec>,
    pub points: Option<Points>,
    pub stand: Option<bool>,
    pub shadow: Option<bool>,
    pub vary: Option<f64>,
    pub children: Vec<ObjectSpec>,

    pub text: Option<String>,
    pub value: Option<NumSpec>,
    pub decimals: Option<u32>,
    pub separator: Option<String>,
    pub prefix: Option<String>,
    pub suffix: Option<String>,
    pub font: Option<String>,
    pub weight: Option<u16>,
    pub align: Option<String>,
    pub tracking: Option<f32>,
    pub line_height: Option<f32>,
    pub max_width: Option<f32>,

    pub size: Option<Size>,
    pub depth: Option<f32>,
    pub bevel: Option<f32>,
    pub radius: Option<f32>,
    pub radius_top: Option<f32>,
    pub height: Option<f32>,
    pub tube: Option<f32>,
    pub d: Option<String>,
    pub path: Option<Vec<Vec<f32>>>,
    pub closed: Option<bool>,
    pub surface: Option<Vec<NumSpec>>,
    pub cells: Option<usize>,

    pub color: Option<String>,
    pub colors: Option<Vec<String>>,
    pub side_color: Option<String>,
    pub metalness: Option<NumSpec>,
    pub roughness: Option<NumSpec>,
    pub emissive: Option<NumSpec>,
    pub clearcoat: Option<NumSpec>,
    pub glass: Option<NumSpec>,
    pub opacity: Option<NumSpec>,
    pub grain: Option<f32>,
    pub grain_size: Option<f32>,
    pub map: Option<String>,
    pub shader: Option<String>,
}
