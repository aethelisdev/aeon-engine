// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Reactive UI appearance, templates, localization, MVVM binding, timeline/spring animation, and
//! painter-ordered CPU draw stream emission (`style`, `template`, `localization`, `binding`,
//! `animation`, `draw_stream`).

pub mod animation;
pub mod binding;
pub mod draw_stream;
pub mod localization;
pub mod migration;
pub mod style;
pub mod template;

pub use migration::{UiAssetMigrationError, UiAssetMigrator};

pub use animation::{
    ScrollDrivenAnimTrack, UiAnimClipAsset, UiAnimError, UiAnimEventMarker, UiAnimFiredEvent,
    UiAnimPlayer, UiAnimPropertyTarget, UiAnimStepReport, UiAnimTrack, UiAnimValue, UiEasing,
    UiKeyframe, UiMotionPathPose, UiMotionPathSampler, UiPerGlyphEffectKind, UiPerGlyphSample,
    UiPlaybackWrapMode, UiSharedElementMorph, UiSpring, UiSpring2D, UiSpringConfig,
    UiStaggerConfig, UiStateMachine, UiStateSnapshot, UiStateTransitionSpec, UiTextAnimator,
    UiTween, UiVisualState, apply_tracks_to_world, compose_additive_scalar, compose_additive_vec4,
    eval_easing,
};
pub use binding::{
    BindingDiagnostic, BindingDiagnosticKind, BindingDiagnosticSeverity, MAX_PROPAGATION_PASSES,
    UiBinding, UiBindingAsset, UiBindingAssetRow, UiBindingEngine, UiBindingError, UiBindingExpr,
    UiBindingMode, UiBindingStepReport, UiBindingTarget, UiCollectionDelta, UiConverterChain,
    UiObservableCollection, UiObservableItem, UiPathSegment, UiPropertyPath, UiValueConverter,
    UiViewModel, UiViewModelValue, UiViewModelWriteOutcome, binding_mode_from_str,
    binding_mode_label,
};
pub use draw_stream::{
    ResolvedUiClipRect, ResolvedUiDrawItem, ResolvedUiDrawStream, ResolvedUiInlineIcon,
    ResolvedUiQuad, ResolvedUiTextLink, ResolvedUiTextRun, ResolvedUiTriangle, UiDrawStreamContext,
    build_resolved_draw_stream, build_resolved_draw_stream_profiled, canonicalize_f32,
    hit_test_text_link,
};
pub use localization::{
    BidiVisualRun, IcuArg, PluralCategory, UiLocaleApplyReport, UiLocaleAsset, UiLocaleError,
    UiLocalizationManager, UiLocalizedText, UiTextDirection, detect_base_direction,
    format_icu_message, format_locale_currency, format_locale_date, format_locale_number,
    format_localized_template, resolve_bidi_visual_runs, resolve_paragraph_direction,
    select_plural_category,
};
pub use style::{
    StyleRuleOrigin, StyleSourceTrace, UiCombinator, UiCompoundSelector, UiInteractionState,
    UiPseudoClass, UiSelector, UiSelectorError, UiSpecificity, UiStyleApplyReport,
    UiStyleDeclValue, UiStyleEngine, UiStyleOverrideMask, UiStyleProperty, UiStyleRule,
    UiStyleRuleDecl, UiStyleSheetAsset, UiThemeAsset, UiThemeError, UiThemeMode, UiTokenValue,
};
pub use template::{
    UiExposedPropBindingTarget, UiExposedPropDef, UiExposedPropValue, UiResolvedTemplateNode,
    UiResolvedTemplateState, UiTemplateApplyReport, UiTemplateAsset, UiTemplateError,
    UiTemplateNodeSnapshot, UiVariantAxis, UiVariantPatchOp, UiVariantRule, UiVariantSet,
    apply_template_to_world, compute_property_override_diff, resolve_template_instance,
};
