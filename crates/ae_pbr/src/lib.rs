// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! GPU 3D PBR, cascaded shadow mapping, procedural sky, infinite ground grid, and sprite
//! pipelines alongside WebGPU scene uniform managers and vertex/instance buffer layouts.

pub mod atmosphere;
pub mod config;
pub mod grid;
pub mod ibl;
pub mod manager;
pub mod material;
pub mod morph_skin;
pub mod pbr;
pub mod prepass;
pub mod shadow_pipeline;
pub mod shadow_system;
pub mod sky;
pub mod sprite;
mod uniform_fallbacks;
pub mod uniforms;
pub mod vertex;

pub use atmosphere::{
    AtmosphereSignature, MULTI_SCATTER_SIZE, SKY_VIEW_HEIGHT, SKY_VIEW_WIDTH, SkyAtmosphereSystem,
    TRANSMITTANCE_HEIGHT, TRANSMITTANCE_WIDTH,
};

pub use config::{
    PbrDebugView, PbrFeatureFlags, PbrGlobalConfigUniform, PbrQualityTier, PbrRenderConfig,
    RenderPreset,
};
pub use ibl::{
    IblEnvironmentSystem, IblResolution, PREFILTER_MIP_COUNT, ReflectionProbeUniform,
    cubemap_face_view_proj, parallax_correct_reflection,
};
pub use manager::{PipelineConfigParams, PipelineManager};
pub use material::{
    PbrMaterialUniform, create_material_bind_group_layout, material_has_any_texture,
    material_texture_mask,
};
pub use morph_skin::{MorphSkinParamsUniform, MorphSkinPipeline};
pub use pbr::ProbeCapturePipelines;
pub use prepass::{PREPASS_NORMAL_FORMAT, PrepassPipelines, create_prepass_pipelines};
pub use shadow_system::{ShadowCascadePass, ShadowSystem};
pub use uniforms::{SceneUniforms, create_texture_bind_group_layout};
pub use vertex::{
    INSTANCE_MATERIAL_INDEX_SIZE, INSTANCE_SIZE, Instance, InstanceMaterialIndex, PBR_DEPTH_FORMAT,
    RenderInstanceItem, sprite_vertex_buffer_layout, vertex_buffer_layout,
};
