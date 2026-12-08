# Aeon Animation

Skeletal hierarchy evaluation, versioned `.aeanim` clip assets, stateless keyframe/morph/curve sampling, additive/root-motion import baking, quaternion Slerp blending, and GPU skinning matrix palettes.

## Scope
- **In scope**: `.aeanim` asset schema/codecs (`format_version`, `AnimationCodecId`), `sample_clip_stateless` / zero-alloc `sample_clip_stateless_into`, loop continuity detection, `RootMotionMode` baking, `AdditiveReference` delta baking, `ConstantStripped` track compression, `AnimationPlayer`, and joint matrix computation without `wgpu` or file-browser UI.
- **Out of scope**: GPU buffer submission (`ae_renderer`), glTF file parsing (`ae_mesh`), and disk scanning / async import workers (`ae_assets`).
