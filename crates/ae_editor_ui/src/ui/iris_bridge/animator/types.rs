// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! # Animator Studio Panel State, Tags & Engine Action Payloads
//!
//! Defines deterministic `UiTag` namespaces, view-mode selectors, zero-`let` controller/asset
//! mutation helpers, starter state-machine graphs, and `AnimatorUiAction` variants dispatched
//! back to `ae_editor_app` cleanly.

use ae_animation::{HumanoidBoneRole, JointMask, RigAvatar, RigBoneMapping, Skeleton};
use ae_animator::{
    ANIMATOR_FORMAT_VERSION, AnimationCodecId, AnimatorControllerAsset, AnimatorOverrideAsset,
    BlendCurve, BlendPoint2DAsset, ClipSlotAsset, CompileDiagnostic, CompiledAnimatorController,
    ConditionMode, LayerAsset, LayerBlendMode, ParameterAsset, ParameterDefault, RootMotionMode,
    StableClipId, StableLayerId, StableMachineId, StableNodeId, StableParamId, StateAsset,
    StateMachineAsset, StateMotionAsset, TransitionAsset, TransitionBlendMode,
    TransitionConditionAsset, TransitionDestination, TransitionOrigin, compile_controller,
    stable_guid_from_bytes,
};
use irisui::prelude::*;

/// Tag for the Animator Studio panel root container.
pub const ANIMATOR_TAG_PANEL_ROOT: u64 = UiTag::from_str("animator.panel_root").raw();
/// Tag for the outer graph pan-and-zoom viewport container.
pub const ANIMATOR_TAG_VIEWPORT: u64 = UiTag::from_str("animator.graph.viewport").raw();
/// Tag for the inner scaled virtual graph canvas surface.
pub const ANIMATOR_TAG_CANVAS: u64 = UiTag::from_str("animator.graph.canvas").raw();
/// Tag for rubber-band background box selection capture canvas.
pub const ANIMATOR_TAG_BOX_SELECT: u64 = UiTag::from_str("animator.graph.box_select").raw();
/// Tag for the 2D Blend Space viewport container.
pub const ANIMATOR_TAG_BLEND2D_VP: u64 = UiTag::from_str("animator.blend2d.viewport").raw();
/// Tag for the 2D Blend Space virtual canvas surface.
pub const ANIMATOR_TAG_BLEND2D_CANVAS: u64 = UiTag::from_str("animator.blend2d.canvas").raw();
/// Tag for the 2D Blend Space wireframe canvas.
pub const ANIMATOR_TAG_BLEND2D_MESH: u64 = UiTag::from_str("animator.blend2d.mesh").raw();
/// Tag for the interactive Crossfade overlap preview canvas.
pub const ANIMATOR_TAG_OVERLAP_CANVAS: u64 = UiTag::from_str("animator.transition.overlap").raw();

/// Active workspace sub-tab rendered inside the Animator Studio panel.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum AnimatorSubView {
    /// Interactive hierarchical state-machine node graph.
    #[default]
    StateGraph,
    /// Live 2D Delaunay Blend Space editor and parameter cursor preview.
    BlendSpace2D,
    /// Per-slot `ClipOverrideTable` (`AnimatorOverrideAsset`) editor.
    Overrides,
    /// Skeleton joint hierarchy, `JointMask` weights, and `RigAvatar` mapper.
    RigAndMasks,
}

/// Active selection target inside the state-machine graph editor.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum AnimatorSelection {
    /// No node or transition currently selected.
    #[default]
    None,
    /// One or more state/sub-machine nodes selected (supports marquee multi-selection).
    Nodes(Vec<StableNodeId>),
    /// Single directed transition selected by `(machine_guid, transition_index)`.
    Transition {
        /// Owning state machine persistent GUID.
        machine_guid: StableMachineId,
        /// Zero-based index inside [`StateMachineAsset::transitions`].
        index: usize,
    },
}

/// Typed command payloads emitted from [`PanelId::Animator`] over `ActionBus<EngineUiAction>`.
#[derive(Debug, Clone)]
pub enum AnimatorUiAction {
    /// Recompiles and hot-reloads an updated controller asset in the simulation pipeline.
    SyncControllerAsset {
        /// Controller asset 128-bit GUID key in the pipeline registry.
        guid: ae_plugin_api::AssetGuid,
        /// Authoring controller graph asset payload.
        asset: Box<AnimatorControllerAsset>,
    },
    /// Compiles and registers an updated `.aeanimoverride` variant clip table.
    SyncOverrideAsset {
        /// Override variant asset 128-bit GUID.
        override_guid: ae_plugin_api::AssetGuid,
        /// Target base controller asset 128-bit GUID.
        base_controller_guid: ae_plugin_api::AssetGuid,
        /// Override asset payload.
        asset: Box<AnimatorOverrideAsset>,
    },
    /// Updates a live runtime boolean parameter on an entity's [`ae_animator::AnimatorInstance`].
    SetRuntimeBool {
        /// Target ECS entity hosting an [`ae_plugin_api::Animator`].
        entity: ae_ecs::Entity,
        /// Persistent parameter GUID.
        param_guid: StableParamId,
        /// New boolean value.
        value: bool,
    },
    /// Updates a live runtime integer parameter on an entity's [`ae_animator::AnimatorInstance`].
    SetRuntimeInt {
        /// Target ECS entity hosting an [`ae_plugin_api::Animator`].
        entity: ae_ecs::Entity,
        /// Persistent parameter GUID.
        param_guid: StableParamId,
        /// New integer value.
        value: i32,
    },
    /// Updates a live runtime float parameter on an entity's [`ae_animator::AnimatorInstance`].
    SetRuntimeFloat {
        /// Target ECS entity hosting an [`ae_plugin_api::Animator`].
        entity: ae_ecs::Entity,
        /// Persistent parameter GUID.
        param_guid: StableParamId,
        /// New float value.
        value: f32,
    },
    /// Fires a live runtime trigger parameter on an entity's [`ae_animator::AnimatorInstance`].
    FireRuntimeTrigger {
        /// Target ECS entity hosting an [`ae_plugin_api::Animator`].
        entity: ae_ecs::Entity,
        /// Persistent trigger parameter GUID.
        param_guid: StableParamId,
    },
    /// Scrubs Edit-mode animation preview time for the selected entity's clip/pose player.
    ScrubEditPreview {
        /// Target ECS entity undergoing Edit-mode pose preview.
        entity: ae_ecs::Entity,
        /// Clamped preview timestamp in seconds (`>= 0.0`).
        time_secs: f32,
    },
    /// Synchronizes an authored 3D clip (custom float curves, event windows, warps, root track).
    SyncClip3DAsset {
        /// Authored 3D clip asset snapshot registered on the runtime clip store.
        asset: Box<ae_animation::AnimationClipAsset>,
    },
    /// Compiles and upserts an authored 2D sprite clip into the runtime [`SpriteClipLibrary`].
    SyncSpriteClip2D {
        /// Target controller GUID whose sprite library receives this clip.
        controller_guid: ae_plugin_api::AssetGuid,
        /// Authored 2D sprite clip asset snapshot.
        clip: Box<ae_2d_animation::SpriteClip2D>,
    },
    /// Toggles the Edit-mode 3D root-motion trajectory gizmo and updates its preview scrub phase.
    SetRootMotionGizmoPreview {
        /// Whether the 3D viewport root-motion trajectory wireframe is enabled.
        enabled: bool,
        /// Normalized clip timestamp `[0.0, 1.0]` marking the active cursor on the trail.
        scrub_norm: f32,
    },
}

/// Derives a deterministic persistent non-zero semantic tag for animator sub-widgets.
#[inline]
#[must_use]
pub const fn indexed_tag(salt: &str, idx: u64) -> u64 {
    UiTag::from_str(salt).indexed(idx).raw()
}

/// Persistent pan/zoom camera pair separated into its own struct for disjoint field borrows.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GraphCameraState {
    /// Viewport zoom scale factor.
    pub zoom: f32,
    /// Viewport `[x, y]` pan offset in logical pixels.
    pub pan: [f32; 2],
}

impl Default for GraphCameraState {
    fn default() -> Self {
        Self {
            zoom: 1.0,
            pan: [0.0, 0.0],
        }
    }
}

/// Authoritative panel state backing [`crate::ui::panel_layout::PanelId::Animator`].
///
/// Stores editable controller/override graphs alongside live compiler diagnostics, Play Live Link
/// status digests, 2D blend-space scrub coordinates, `JointMask` sets, and `RigAvatar` mappings.
#[derive(Debug, Clone)]
pub struct AnimatorPanelState {
    /// Editable state-machine controller authoring graph.
    pub controller: AnimatorControllerAsset,
    /// Latest compiled runtime controller built from [`Self::controller`].
    pub compiled: CompiledAnimatorController,
    /// Compiler warnings and errors surfaced as yellow/red node badges and sidebar rows.
    pub diagnostics: Vec<CompileDiagnostic>,
    /// Editable variant clip override table (`ClipOverrideTable`).
    pub override_asset: AnimatorOverrideAsset,
    /// Named joint masks authored for masked skeletal layer blending.
    pub joint_masks: Vec<(String, JointMask)>,
    /// Active mask index highlighted inside the Rig & Masks editor.
    pub selected_mask_idx: usize,
    /// Explicit humanoid role mappings maintained for the active skeleton's `RigAvatar`.
    pub rig_mappings: Vec<RigBoneMapping>,
    /// Precomputed `RigAvatar` rebuilt whenever `rig_mappings` or skeleton changes.
    pub rig_avatar: Option<RigAvatar>,
    /// Selected role index inside the RigAvatar mapping list.
    pub selected_role_idx: usize,
    /// Active skeleton joint row highlighted in the Skeleton Tree / JointMask editor.
    pub selected_joint_idx: Option<usize>,
    /// Cached skeleton snapshot synchronized from the selected ECS entity or fallback rig.
    pub active_skeleton: Skeleton,
    /// Active sub-view (`StateGraph | BlendSpace2D | Overrides | RigAndMasks`).
    pub active_view: AnimatorSubView,
    /// Index of the active layer inside [`AnimatorControllerAsset::layers`].
    pub selected_layer_idx: usize,
    /// Breadcrumb stack tracking root state machine -> nested `SubStateMachine` drill-down.
    pub machine_stack: Vec<StableMachineId>,
    /// Active node(s) or transition edge selection inside the active state machine.
    pub selection: AnimatorSelection,
    /// Target state dropdown index used when creating a new transition from the selected state.
    pub new_transition_target_idx: usize,
    /// Graph viewport pan/zoom camera state.
    pub graph_cam: GraphCameraState,
    /// Drag start coordinate for graph marquee rubber-band box selection.
    pub box_select_anchor: Option<[f32; 2]>,
    /// 2D Blend Space viewport pan/zoom camera state.
    pub blend2d_cam: GraphCameraState,
    /// Optional explicit 2D blend state GUID currently previewed in `BlendSpace2D`.
    pub active_blend2d_state: Option<StableNodeId>,
    /// Interactive 2D parameter sample coordinates `[x, y]` for Edit-mode blend scrubbing.
    pub blend2d_cursor: [f32; 2],
    /// Cached Delaunay triangle hint for $O(1)$ live blend weight sampling preview.
    pub blend2d_hint: u32,
    /// Pending one-shot frame-bounds zoom request (`F` shortcut or toolbar `Frame` button).
    pub pending_frame_selected: bool,
    /// Pending one-shot frame-all bounds zoom request (`Frame All` button).
    pub pending_frame_all: bool,
    /// When `true`, Play mode automatically follows the active entity's `AnimatorInstance`.
    pub play_live_link: bool,
    /// Live Edit-mode scene scrubber playback position in seconds.
    pub edit_scrub_time: f32,
    /// Monotonic counter generating unique persistent GUIDs for newly authored elements.
    pub next_guid_counter: u64,
    /// Digest hash of the most recently observed Play runtime snapshot (avoids redundant redraws).
    pub last_live_digest: u64,
    /// Last primary ECS entity synchronized with the Animator panel.
    pub last_entity: Option<ae_ecs::Entity>,
}

impl Default for AnimatorPanelState {
    fn default() -> Self {
        Self::from_controller(starter_controller_asset())
    }
}

impl AnimatorPanelState {
    /// Initializes an [`AnimatorPanelState`] around `controller`, compiling it immediately.
    #[must_use]
    pub fn from_controller(controller: AnimatorControllerAsset) -> Self {
        Self::build_with_compiled(controller, starter_skeleton())
    }

    fn build_with_compiled(controller: AnimatorControllerAsset, skeleton: Skeleton) -> Self {
        Self::assemble_state(compile_controller(&controller), controller, skeleton)
    }

    fn assemble_state(
        (compiled, diagnostics): (CompiledAnimatorController, Vec<CompileDiagnostic>),
        controller: AnimatorControllerAsset,
        skeleton: Skeleton,
    ) -> Self {
        Self {
            machine_stack: controller
                .layers
                .first()
                .map(|l| vec![l.root_machine_guid])
                .unwrap_or_default(),
            override_asset: AnimatorOverrideAsset {
                format_version: ANIMATOR_FORMAT_VERSION,
                codec_id: AnimationCodecId::UncompressedF32,
                base_controller_guid: controller.guid,
                overrides: Vec::new(),
            },
            joint_masks: vec![
                (
                    "UpperBody".to_string(),
                    JointMask::from_subtree(&skeleton, 1, 1.0),
                ),
                (
                    "FullBody".to_string(),
                    JointMask::uniform(skeleton.len(), 1.0),
                ),
            ],
            selected_mask_idx: 0,
            rig_mappings: default_rig_mappings(&skeleton),
            rig_avatar: Some(RigAvatar::from_mappings(
                &skeleton,
                default_rig_mappings(&skeleton),
            )),
            selected_role_idx: 0,
            selected_joint_idx: (!skeleton.is_empty()).then_some(0),
            active_skeleton: skeleton,
            active_view: AnimatorSubView::StateGraph,
            selected_layer_idx: 0,
            selection: AnimatorSelection::None,
            new_transition_target_idx: 0,
            graph_cam: GraphCameraState::default(),
            box_select_anchor: None,
            blend2d_cam: GraphCameraState::default(),
            active_blend2d_state: find_first_blend2d_state(&controller),
            blend2d_cursor: [0.0, 0.35],
            blend2d_hint: 0,
            pending_frame_selected: false,
            pending_frame_all: false,
            play_live_link: true,
            edit_scrub_time: 0.0,
            next_guid_counter: 0x1000,
            last_live_digest: 0,
            last_entity: None,
            controller,
            compiled,
            diagnostics,
        }
    }

    /// Compiles [`Self::controller`] synchronously and refreshes diagnostics alongside the active stack.
    pub fn recompile(&mut self) {
        self.apply_compile_result(compile_controller(&self.controller));
        self.ensure_valid_machine_stack();
    }

    fn apply_compile_result(
        &mut self,
        result: (CompiledAnimatorController, Vec<CompileDiagnostic>),
    ) {
        self.compiled = result.0;
        self.diagnostics = result.1;
    }

    /// Allocates a deterministic non-zero persistent GUID seed cleanly without global counters.
    pub fn next_guid(&mut self) -> u64 {
        alloc_guid(&mut self.next_guid_counter)
    }

    /// Allocates a deterministic GUID directly from a caller-borrowed monotonic counter field.
    pub fn alloc_guid_from(counter: &mut u64) -> u64 {
        alloc_guid(counter)
    }

    /// Ensures `machine_stack` points at an existing machine matching the currently active layer.
    pub fn ensure_valid_machine_stack(&mut self) {
        self.machine_stack
            .retain(|mg| self.controller.state_machines.iter().any(|m| m.guid == *mg));
        if self.machine_stack.is_empty() {
            self.controller
                .layers
                .get(self.selected_layer_idx)
                .map(|l| l.root_machine_guid)
                .or_else(|| self.controller.state_machines.first().map(|m| m.guid))
                .into_iter()
                .for_each(|root_guid| self.machine_stack.push(root_guid));
        }
    }

    /// Selects a layer by index and resets the breadcrumb machine stack to its root state machine.
    pub fn select_layer(&mut self, idx: usize) {
        if idx < self.controller.layers.len() {
            self.selected_layer_idx = idx;
            self.machine_stack.clear();
            self.machine_stack
                .push(self.controller.layers[idx].root_machine_guid);
            self.selection = AnimatorSelection::None;
        }
    }

    /// Returns the persistent GUID of the currently visible state machine at the top of `machine_stack`.
    #[must_use]
    pub fn current_machine_guid(&self) -> Option<StableMachineId> {
        self.machine_stack.last().copied().or_else(|| {
            self.controller
                .layers
                .get(self.selected_layer_idx)
                .map(|l| l.root_machine_guid)
        })
    }

    /// Returns an immutable borrow of the active [`StateMachineAsset`], if valid.
    #[must_use]
    pub fn current_machine(&self) -> Option<&StateMachineAsset> {
        self.current_machine_guid()
            .and_then(|mg| self.controller.state_machines.iter().find(|m| m.guid == mg))
    }

    /// Returns a mutable borrow of the active [`StateMachineAsset`], if valid.
    pub fn current_machine_mut(&mut self) -> Option<&mut StateMachineAsset> {
        self.current_machine_guid().and_then(|mg| {
            self.controller
                .state_machines
                .iter_mut()
                .find(|m| m.guid == mg)
        })
    }

    /// Rebuilds [`Self::rig_avatar`] whenever explicit bone role mappings or the skeleton changes.
    pub fn rebuild_rig_avatar(&mut self) {
        self.rig_mappings
            .retain(|m| m.joint_index < self.active_skeleton.len());
        self.rig_avatar = Some(RigAvatar::from_mappings(
            &self.active_skeleton,
            self.rig_mappings.clone(),
        ));
    }

    /// Synchronizes [`Self::active_skeleton`] with the currently selected ECS entity if it owns a
    /// non-empty [`Skeleton`], keeping `JointMask` lengths and `RigAvatar` mappings coherent.
    pub fn sync_entity_skeleton(&mut self, world: &ae_ecs::World, entity: Option<ae_ecs::Entity>) {
        if self.last_entity == entity {
            return;
        }
        self.last_entity = entity;
        match entity.and_then(|e| world.get_cloned::<Skeleton>(e).ok()) {
            Some(skel) if !skel.is_empty() => {
                self.active_skeleton = skel;
                self.joint_masks.iter_mut().for_each(|(_, mask)| {
                    mask.weights.resize(self.active_skeleton.len(), 0.0);
                });
                self.rebuild_rig_avatar();
            }
            _ => {}
        }
    }
}

/// Pure counter-based deterministic GUID allocator avoiding self-wide mutable borrows.
#[inline]
pub(super) fn alloc_guid(counter: &mut u64) -> u64 {
    *counter = counter.wrapping_add(1).max(1);
    0xAE00_0000_0000_0000 ^ *counter
}

/// Canonical subset of [`HumanoidBoneRole`] exposed inside the interactive Rig mapper.
pub const HUMANOID_MAPPING_ROLES: [(HumanoidBoneRole, &str); 15] = [
    (HumanoidBoneRole::Root, "Root"),
    (HumanoidBoneRole::Hips, "Hips"),
    (HumanoidBoneRole::Spine, "Spine"),
    (HumanoidBoneRole::Chest, "Chest"),
    (HumanoidBoneRole::Neck, "Neck"),
    (HumanoidBoneRole::Head, "Head"),
    (HumanoidBoneRole::LeftUpperArm, "Left Upper Arm"),
    (HumanoidBoneRole::LeftLowerArm, "Left Lower Arm"),
    (HumanoidBoneRole::LeftHand, "Left Hand"),
    (HumanoidBoneRole::RightUpperArm, "Right Upper Arm"),
    (HumanoidBoneRole::RightLowerArm, "Right Lower Arm"),
    (HumanoidBoneRole::RightHand, "Right Hand"),
    (HumanoidBoneRole::LeftUpperLeg, "Left Upper Leg"),
    (HumanoidBoneRole::LeftFoot, "Left Foot"),
    (HumanoidBoneRole::RightFoot, "Right Foot"),
];

fn find_first_blend2d_state(controller: &AnimatorControllerAsset) -> Option<StableNodeId> {
    controller
        .state_machines
        .iter()
        .flat_map(|m| m.states.iter())
        .find(|s| matches!(s.motion, StateMotionAsset::BlendTree2D { .. }))
        .map(|s| s.guid)
}

fn starter_skeleton() -> Skeleton {
    Skeleton::from_joints(vec![
        ae_animation::Joint::new(
            "Hips",
            None,
            glam::Mat4::from_translation(glam::Vec3::new(0.0, 1.0, 0.0)),
            glam::Mat4::from_translation(glam::Vec3::new(0.0, -1.0, 0.0)),
        ),
        ae_animation::Joint::new(
            "Spine",
            Some(0),
            glam::Mat4::from_translation(glam::Vec3::new(0.0, 0.25, 0.0)),
            glam::Mat4::from_translation(glam::Vec3::new(0.0, -1.25, 0.0)),
        ),
        ae_animation::Joint::new(
            "Chest",
            Some(1),
            glam::Mat4::from_translation(glam::Vec3::new(0.0, 0.30, 0.0)),
            glam::Mat4::from_translation(glam::Vec3::new(0.0, -1.55, 0.0)),
        ),
        ae_animation::Joint::new(
            "Head",
            Some(2),
            glam::Mat4::from_translation(glam::Vec3::new(0.0, 0.28, 0.0)),
            glam::Mat4::from_translation(glam::Vec3::new(0.0, -1.83, 0.0)),
        ),
        ae_animation::Joint::new(
            "UpperArm_L",
            Some(2),
            glam::Mat4::from_translation(glam::Vec3::new(-0.22, 0.22, 0.0)),
            glam::Mat4::from_translation(glam::Vec3::new(0.22, -1.77, 0.0)),
        ),
        ae_animation::Joint::new(
            "UpperArm_R",
            Some(2),
            glam::Mat4::from_translation(glam::Vec3::new(0.22, 0.22, 0.0)),
            glam::Mat4::from_translation(glam::Vec3::new(-0.22, -1.77, 0.0)),
        ),
    ])
}

fn default_rig_mappings(skeleton: &Skeleton) -> Vec<RigBoneMapping> {
    if skeleton.len() < 4 {
        Vec::new()
    } else {
        vec![
            RigBoneMapping::new(HumanoidBoneRole::Hips, 0),
            RigBoneMapping::new(HumanoidBoneRole::Spine, 1),
            RigBoneMapping::new(HumanoidBoneRole::Chest, 2),
            RigBoneMapping::new(HumanoidBoneRole::Head, 3),
        ]
    }
}

fn starter_state_template(
    guid: StableNodeId,
    name: &str,
    motion: StateMotionAsset,
    editor_pos: [f32; 2],
) -> StateAsset {
    StateAsset {
        guid,
        name: name.to_string(),
        motion,
        speed: 1.0,
        speed_param_guid: None,
        motion_time_param_guid: None,
        cycle_offset: 0.0,
        cycle_offset_param_guid: None,
        mirror: false,
        mirror_param_guid: None,
        looping: true,
        sync_group: None,
        root_motion_mode: RootMotionMode::default(),
        warp_target: None,
        events: Vec::new(),
        event_windows: Vec::new(),
        curves: Vec::new(),
        warp_windows: Vec::new(),
        editor_pos,
    }
}

fn starter_controller_asset() -> AnimatorControllerAsset {
    AnimatorControllerAsset {
        format_version: ANIMATOR_FORMAT_VERSION,
        codec_id: AnimationCodecId::UncompressedF32,
        guid: stable_guid_from_bytes(b"aeon.starter.animator"),
        name: "DefaultLocomotion".to_string(),
        clip_slots: vec![
            ClipSlotAsset {
                guid: StableClipId(1),
                name: "Idle".to_string(),
                default_clip_asset_guid: 1001,
                duration_secs: 1.6,
            },
            ClipSlotAsset {
                guid: StableClipId(2),
                name: "Walk".to_string(),
                default_clip_asset_guid: 1002,
                duration_secs: 0.9,
            },
            ClipSlotAsset {
                guid: StableClipId(3),
                name: "Run".to_string(),
                default_clip_asset_guid: 1003,
                duration_secs: 0.65,
            },
        ],
        parameters: vec![
            ParameterAsset {
                guid: StableParamId(1),
                name: "MoveX".to_string(),
                default_value: ParameterDefault::Float {
                    default: 0.0,
                    damp_time: 0.08,
                },
            },
            ParameterAsset {
                guid: StableParamId(2),
                name: "MoveY".to_string(),
                default_value: ParameterDefault::Float {
                    default: 0.35,
                    damp_time: 0.08,
                },
            },
            ParameterAsset {
                guid: StableParamId(3),
                name: "IsMoving".to_string(),
                default_value: ParameterDefault::Bool(false),
            },
            ParameterAsset {
                guid: StableParamId(4),
                name: "Action".to_string(),
                default_value: ParameterDefault::Trigger,
            },
        ],
        curve_names: Vec::new(),
        state_machines: vec![
            StateMachineAsset {
                guid: StableMachineId(1),
                name: "BaseMachine".to_string(),
                entry_state_guid: Some(StableNodeId(1)),
                states: vec![
                    starter_state_template(
                        StableNodeId(1),
                        "Idle",
                        StateMotionAsset::Clip(StableClipId(1)),
                        [180.0, 220.0],
                    ),
                    starter_state_template(
                        StableNodeId(2),
                        "Locomotion2D",
                        StateMotionAsset::BlendTree2D {
                            param_x_guid: StableParamId(1),
                            param_y_guid: StableParamId(2),
                            sync_group: None,
                            points: vec![
                                BlendPoint2DAsset {
                                    clip_guid: StableClipId(1),
                                    position: [0.0, 0.0],
                                    speed: 1.0,
                                },
                                BlendPoint2DAsset {
                                    clip_guid: StableClipId(2),
                                    position: [0.0, 0.5],
                                    speed: 1.0,
                                },
                                BlendPoint2DAsset {
                                    clip_guid: StableClipId(3),
                                    position: [0.0, 1.0],
                                    speed: 1.2,
                                },
                                BlendPoint2DAsset {
                                    clip_guid: StableClipId(2),
                                    position: [-0.7, 0.25],
                                    speed: 1.0,
                                },
                                BlendPoint2DAsset {
                                    clip_guid: StableClipId(2),
                                    position: [0.7, 0.25],
                                    speed: 1.0,
                                },
                            ],
                        },
                        [500.0, 220.0],
                    ),
                    starter_state_template(
                        StableNodeId(3),
                        "CombatSubFSM",
                        StateMotionAsset::SubStateMachine(StableMachineId(2)),
                        [340.0, 410.0],
                    ),
                ],
                transitions: vec![
                    TransitionAsset {
                        origin: TransitionOrigin::State(StableNodeId(1)),
                        destination: TransitionDestination::State(StableNodeId(2)),
                        has_exit_time: false,
                        exit_time: 0.9,
                        duration: 0.2,
                        can_transition_to_self: false,
                        priority: 1,
                        mute: false,
                        solo: false,
                        interruption_source: ae_animator::InterruptionSource::CurrentThenNext,
                        ordered_interruption: true,
                        blend_mode: TransitionBlendMode::Crossfade,
                        blend_curve: BlendCurve::EaseInOut,
                        blend_profile: None,
                        conditions: vec![TransitionConditionAsset {
                            param_guid: StableParamId(3),
                            mode: ConditionMode::IfTrue,
                            threshold: 1.0,
                        }],
                    },
                    TransitionAsset {
                        origin: TransitionOrigin::State(StableNodeId(2)),
                        destination: TransitionDestination::State(StableNodeId(1)),
                        has_exit_time: false,
                        exit_time: 0.9,
                        duration: 0.25,
                        can_transition_to_self: false,
                        priority: 0,
                        mute: false,
                        solo: false,
                        interruption_source: ae_animator::InterruptionSource::None,
                        ordered_interruption: true,
                        blend_mode: TransitionBlendMode::Inertialization,
                        blend_curve: BlendCurve::Linear,
                        blend_profile: None,
                        conditions: vec![TransitionConditionAsset {
                            param_guid: StableParamId(3),
                            mode: ConditionMode::IfFalse,
                            threshold: 0.0,
                        }],
                    },
                    TransitionAsset {
                        origin: TransitionOrigin::AnyState,
                        destination: TransitionDestination::State(StableNodeId(3)),
                        has_exit_time: false,
                        exit_time: 0.0,
                        duration: 0.12,
                        can_transition_to_self: false,
                        priority: 2,
                        mute: false,
                        solo: false,
                        interruption_source: ae_animator::InterruptionSource::NextState,
                        ordered_interruption: true,
                        blend_mode: TransitionBlendMode::Crossfade,
                        blend_curve: BlendCurve::Linear,
                        blend_profile: None,
                        conditions: vec![TransitionConditionAsset {
                            param_guid: StableParamId(4),
                            mode: ConditionMode::Trigger,
                            threshold: 1.0,
                        }],
                    },
                ],
            },
            StateMachineAsset {
                guid: StableMachineId(2),
                name: "CombatSubFSM".to_string(),
                entry_state_guid: Some(StableNodeId(10)),
                states: vec![starter_state_template(
                    StableNodeId(10),
                    "Slash",
                    StateMotionAsset::Clip(StableClipId(3)),
                    [300.0, 220.0],
                )],
                transitions: vec![TransitionAsset {
                    origin: TransitionOrigin::State(StableNodeId(10)),
                    destination: TransitionDestination::Exit,
                    has_exit_time: true,
                    exit_time: 0.92,
                    duration: 0.15,
                    can_transition_to_self: false,
                    priority: 0,
                    mute: false,
                    solo: false,
                    interruption_source: ae_animator::InterruptionSource::None,
                    ordered_interruption: true,
                    blend_mode: TransitionBlendMode::Crossfade,
                    blend_curve: BlendCurve::Linear,
                    blend_profile: None,
                    conditions: Vec::new(),
                }],
            },
        ],
        layers: vec![LayerAsset {
            guid: StableLayerId(1),
            name: "Base Layer".to_string(),
            root_machine_guid: StableMachineId(1),
            default_weight: 1.0,
            blend_mode: LayerBlendMode::Override,
            mask_name: None,
            montage_slot: None,
            sync_group: None,
        }],
    }
}