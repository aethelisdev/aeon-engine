# Aeon Animation

Skeletal hierarchy evaluation, versioned `.aeanim` clip assets, stateless and `cursor_hint`-cached sampling, 2D Delaunay blend space pose evaluation, additive/root-motion import baking, masked layers, quintic `Inertialization` (`PoseRuntimeSnapshot`), `MotionWarpSolver`, and GPU skinning matrix palettes.

## Scope
- **In scope**: `.aeanim` asset schema/codecs (`format_version`, `AnimationCodecId`), `sample_clip_stateless`, $O(1)$ `ClipSamplingCursor` sampling, `PoseBuffer`/`SnapshotPose`/parallel morph weights, `JointMask`/`BlendProfile`/`MirrorJointMap`, `AdditiveSpace::{Local, Mesh}`, 5th-degree polynomial `Inertialization` + CRC32 `PoseRuntimeSnapshot`, `RootMotionDelta` + `MotionWarpSolver`, zero-alloc `PoseEvaluator`, loop/baking/additive/constant-track import processors, `AnimationPlayer`, and joint matrix computation without `wgpu` or file-browser UI.
- **Out of scope**: GPU buffer submission (`ae_renderer`), glTF file parsing (`ae_mesh`), and disk scanning / async import workers (`ae_assets`).
