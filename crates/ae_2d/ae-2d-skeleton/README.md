# Aeon 2D Skeleton

GPU-free 2D skeletal bone hierarchy, animator-driven pose blending, 2D inverse kinematics (`TwoBoneIk2D`, `FabrikChain2D`), and triangulated 2D mesh Linear Blend Skinning (`SpriteMesh2D`, `MeshSkin2D`).

## Scope
- **In scope**: `Skeleton2D`, `PoseBuffer2D`, `SkeletalClip2DAsset`, `SkeletalEvaluator2D`, `TwoBoneIk2D`, `FabrikChain2D`, `SpriteMesh2D`, `MeshSkin2D`, and CPU affine LBS vertex deformation.
- **Out of scope**: WGPU rendering/pipelines (`ae-2d-render`) and sprite sheet flipbooks (`ae-2d-animation`).
