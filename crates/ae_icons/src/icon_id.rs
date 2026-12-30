// SPDX-License-Identifier: MPL-2.0
// Copyright (c) 2026 AethelisDEV / Aeon Engine. All rights reserved.

//! Canonical SVG-first editor icon identifier enum and embedded vector asset registry.
//!
//! Each UI icon maps directly to a standalone, pixel-grid-aligned `viewBox="0 0 16 16"` SVG
//! under `assets/icons/src/`. Tintable monochrome icons use pure `#FFFFFF` so shader color
//! multiplication never double-darkens glyphs; multi-color icons report `true` from
//! [`IconId::is_multicolor`] and must be drawn with a white (`[1.0; 4]`) tint multiplier.

/// Unique identifier for every embedded SVG icon shipped with Aeon Engine.
///
/// Discriminants are stable within the current build and match [`IconId::ALL`] order.
#[repr(u16)]
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum IconId {
    /// Entity selection pointer arrow.
    Select = 0,
    /// Three-axis translation gizmo tool.
    Translate = 1,
    /// Dual-arrow rotation gizmo tool.
    Rotate = 2,
    /// Corner frame scaling gizmo tool.
    Scale = 3,
    /// Visible entity eye icon.
    EyeOpen = 4,
    /// Hidden entity eye icon with red slash (multi-color).
    EyeClosed = 5,
    /// Closed directory folder icon.
    Folder = 6,
    /// Isometric solid 3D cube icon.
    Cube = 7,
    /// Light bulb entity icon.
    Light = 8,
    /// Cinema camera entity icon.
    Camera = 9,
    /// Wireframe latitude/longitude sphere icon.
    Sphere = 10,
    /// Plus / add action icon.
    Plus = 11,
    /// Wireframe isometric cube rendering-mode icon.
    Wireframe = 12,
    /// World-space coordinate axes icon.
    World = 13,
    /// Local-space radiating coordinate axes icon.
    Local = 14,
    /// Speaker and wave arcs audio icon.
    Audio = 15,
    /// Symmetrical 8-tooth settings gear icon.
    Gear = 16,
    /// Four-point shader/keyframe sparkle icon.
    Sparkle = 17,
    /// Down-pointing triangle chevron.
    ChevronDown = 18,
    /// Up-pointing triangle chevron.
    ChevronUp = 19,
    /// Full-scale vector Aeon brand mark mapped to `EDITOR_LOGO_LAYER` (slot 20).
    AeonLogo = 20,
    /// 3x3 grid snapping toggle icon.
    SnapGrid = 21,
    /// Circular rotation snapping toggle icon.
    SnapRotate = 22,
    /// Open directory folder icon.
    FolderOpen = 23,
    /// Forward play transport triangle.
    Play = 24,
    /// Reverse play transport triangle.
    PlayReverse = 25,
    /// Dual-bar pause transport icon.
    Pause = 26,
    /// Solid square stop transport icon.
    Stop = 27,
    /// Open palm viewport pan tool icon.
    Hand = 28,
    /// Curved left undo action arrow.
    Undo = 29,
    /// Closed padlock icon.
    Lock = 30,
    /// Open padlock icon.
    Unlock = 31,
    /// Three vertical overflow menu squares.
    MoreVert = 32,
    /// Compact video capture camera icon.
    VideoCamera = 33,
    /// Framed prompt window console icon.
    Terminal = 34,
    /// Five-pointed favorite star icon.
    Star = 35,
    /// Framed UI designer panel icon.
    UiPanel = 36,
    /// Branching hierarchy outliner tree icon.
    Hierarchy = 37,
    /// Framed bar-chart profiler stats icon.
    Stats = 38,
    /// Framed inspector information panel icon.
    InfoPanel = 39,
    /// Four-corner fullscreen focus frame icon.
    Fullscreen = 40,
    /// Circular user profile silhouette icon.
    User = 41,
    /// Clock face history/timeline icon.
    Clock = 42,
    /// Vertically split viewport layout icon.
    SplitView = 43,
    /// Two-by-two grid with plus sign add-item icon.
    AppsAdd = 44,
    /// Solid trash bin delete icon with vertical slots.
    Trash = 45,
    /// Exclamation triangle warning icon.
    Warning = 46,
    /// Question mark help icon.
    Help = 47,
    /// Three-row horizontal list view icon.
    List = 48,
    /// Curved right redo action arrow.
    Redo = 49,
    /// Clapperboard animation timeline icon.
    Animation = 50,
    /// Quadrant-shaded material shader sphere icon.
    Material = 51,
    /// Connected state-graph animator icon.
    Animator = 52,
    /// Framed landscape image/sprite icon.
    Image = 53,
    /// Folded code document script icon.
    Script = 54,
    /// Lightning bolt velocity/force icon.
    Lightning = 55,
    /// Three horizontal range sliders icon.
    Sliders = 56,
    /// Typography serif `T` text icon.
    Text = 57,
    /// Rounded square with punched checkmark icon.
    Checkbox = 58,
    /// Isometric shipping box package/export icon.
    Package = 59,
    /// Painter's palette styling/theme icon.
    Palette = 60,
    /// Pill-shaped interactive button icon.
    Button = 61,
    /// Editable text input box with I-beam caret.
    TextInput = 62,
    /// Outlined jigsaw puzzle plugin/module icon.
    Plugin = 63,
    /// Nested isometric cube emblem mark.
    LogoCube = 64,
    /// Navigation compass icon.
    Compass = 65,
    /// Keyboard shortcuts icon.
    Keyboard = 66,
    /// Computer mouse input controls icon.
    Mouse = 67,
    /// Experimental laboratory flask icon.
    Flask = 68,
    /// Magnifying glass search icon.
    Search = 69,
    /// Floppy disk save action icon.
    Save = 70,
    /// Circular reload/refresh arrow icon.
    Refresh = 71,
    /// Stacked document copy/duplicate icon.
    Copy = 72,
    /// Diagonal cross close/dismiss icon.
    Close = 73,
    /// Funnel filter icon.
    Filter = 74,
    /// Horseshoe snapping magnet icon.
    Magnet = 75,
    /// Meridian globe localization/web icon.
    Globe = 76,
    /// Right-triangle drafting set square icon.
    SetSquare = 77,
    /// Split heraldic shield collider/security icon.
    Shield = 78,
    /// Horizontal measurement ruler icon.
    Ruler = 79,
    /// Classic game controller input icon.
    Gamepad = 80,
    /// Running figure locomotion/character-controller icon.
    Runner = 81,
    /// Angled metadata/entity tag icon.
    Tag = 82,
    /// Desktop display monitor hardware icon.
    Monitor = 83,
    /// Standalone check mark confirmation icon.
    Check = 84,
    /// Concentric bullseye target/anchor icon.
    Target = 85,
    /// Arcade/virtual joystick analog control icon.
    Joystick = 86,
    /// Solid droplet opacity/alpha/fluid icon.
    Droplet = 87,
    /// Stacked diamond layers/Z-order icon.
    Layers = 88,
    /// Interlocking chain link parenting/joint icon.
    Link = 89,
    /// Diagonal pencil edit/notes icon.
    Edit = 90,
    /// Sweeping broom clear/reset icon.
    Clear = 91,
    /// Single-frame step forward transport icon.
    StepForward = 92,
    /// Jump to timeline start transport icon.
    SkipStart = 93,
    /// Upright rocket speed/launch icon.
    Rocket = 94,
    /// Open circle power/exit icon.
    Power = 95,
    /// Folded document with plus sign new-file icon.
    FileNew = 96,
    /// Desktop window frame icon.
    Window = 97,
    /// Atmospheric cloud/sky environment icon.
    Cloud = 98,
    /// Half-filled contrast/shadow circle icon.
    Shadow = 99,
    /// Nautical anchor layout constraint icon.
    Anchor = 100,
    /// Map pin world-anchor icon.
    Pin = 101,
    /// Pennant flag marker icon.
    Flag = 102,
    /// Dual sine wave fluid/signal icon.
    Wave = 103,
    /// Horizontal mist/fog atmospheric icon.
    Fog = 104,
    /// Vertical mobile phone viewport icon.
    Mobile = 105,
    /// Wide tablet viewport icon.
    Tablet = 106,
    /// Widescreen television viewport icon.
    Tv = 107,
    /// Faceted diamond gem experimental/feature icon.
    Gem = 108,
    /// Crossed scissors cutout/mask icon.
    Cut = 109,
    /// Crystal sphere material/shader icon.
    Crystal = 110,
    /// Staggered brick roughness/surface icon.
    Roughness = 111,
    /// Bold right-pointing arrow transition/velocity icon.
    ArrowRight = 112,
    /// Stylized wind gusts force/action icon.
    Wind = 113,
    /// Notification bell toast/alert icon.
    Bell = 114,
    /// Speech bubble tooltip/comment icon.
    Tooltip = 115,
    /// Multi-tab container UI widget icon.
    Tabs = 116,
    /// Ear audio listener icon.
    Ear = 117,
    /// Radiating beacon sensor/trigger icon.
    Sensor = 118,
    /// Hex nut metallic material/hardware icon.
    Bolt = 119,
    /// Sun behind cloud IBL environment icon.
    SunCloud = 120,
    /// Reflective framed mirror SSR icon.
    Mirror = 121,
    /// Dual-pane foldable display icon.
    Foldable = 122,
    /// Vertical pill capsule primitive icon.
    Capsule = 123,
    /// Isometric ring torus primitive icon.
    Torus = 124,
    /// Moving platform with horizontal travel arrows icon.
    Platform = 125,
    /// Side-view weapon/shoot action icon.
    Gun = 126,
    /// Multi-point explosion starburst icon.
    Explosion = 127,
    /// Recessed cavity ambient-occlusion icon.
    Cavity = 128,
    /// Dashed outer frame with inner box UI padding icon.
    Padding = 129,
    /// Solid square opaque surface mode icon.
    Opaque = 130,
    /// Framed inset solid block icon.
    Block = 131,
    /// Castle battlements scene preset icon.
    Castle = 132,
    /// Window minimize horizontal bar icon.
    WindowMinimize = 133,
    /// Window maximize square frame icon.
    WindowMaximize = 134,
    /// Window restore overlapping frames icon.
    WindowRestore = 135,
    /// Angled broom cleanup / garbage-collection icon.
    Broom = 136,
    /// Curved ribbon spline with control-point dots for `LineRenderer`.
    LineRenderer = 137,
}

macro_rules! icon_manifest {
    ($( $variant:ident => ($stem:literal, $multicolor:literal, $grid:expr) ),+ $(,)?) => {
        impl IconId {
            /// Ordered slice containing every defined [`IconId`] variant.
            pub const ALL: &'static [Self] = &[ $( Self::$variant, )+ ];

            /// Returns the canonical snake_case file stem corresponding to `assets/icons/src/<name>.svg`.
            #[inline]
            #[must_use]
            pub const fn name(self) -> &'static str {
                match self {
                    $( Self::$variant => $stem, )+
                }
            }

            /// Returns the raw embedded UTF-8 SVG document bytes for this icon.
            #[inline]
            #[must_use]
            pub const fn svg_bytes(self) -> &'static [u8] {
                match self {
                    $( Self::$variant => include_bytes!(concat!("../../../assets/icons/src/", $stem, ".svg")), )+
                }
            }

            /// Returns `true` when the SVG contains intrinsic multi-color fills/strokes that
            /// must be rendered with an unmodified white tint (`[1.0, 1.0, 1.0, 1.0]`).
            #[inline]
            #[must_use]
            pub const fn is_multicolor(self) -> bool {
                match self {
                    $( Self::$variant => $multicolor, )+
                }
            }

            /// Returns the expected square pixel grid size (`Some(16)` for standard UI icons,
            /// `None` for large brand marks that retain their original vector viewBox).
            #[inline]
            #[must_use]
            pub const fn expected_grid_size(self) -> Option<u32> {
                match self {
                    $( Self::$variant => $grid, )+
                }
            }

            /// Looks up an [`IconId`] by its canonical snake_case file stem.
            #[inline]
            #[must_use]
            pub fn from_name(name: &str) -> Option<Self> {
                match name {
                    $( $stem => Some(Self::$variant), )+
                    _ => None,
                }
            }
        }
    };
}

icon_manifest! {
    Select => ("select", false, Some(16)),
    Translate => ("translate", false, Some(16)),
    Rotate => ("rotate", false, Some(16)),
    Scale => ("scale", false, Some(16)),
    EyeOpen => ("eye_open", false, Some(16)),
    EyeClosed => ("eye_closed", true, Some(16)),
    Folder => ("folder", false, Some(16)),
    Cube => ("cube", false, Some(16)),
    Light => ("light", false, Some(16)),
    Camera => ("camera", false, Some(16)),
    Sphere => ("sphere", false, Some(16)),
    Plus => ("plus", false, Some(16)),
    Wireframe => ("wireframe", false, Some(16)),
    World => ("world", false, Some(16)),
    Local => ("local", false, Some(16)),
    Audio => ("audio", false, Some(16)),
    Gear => ("gear", false, Some(16)),
    Sparkle => ("sparkle", false, Some(16)),
    ChevronDown => ("chevron_down", false, Some(16)),
    ChevronUp => ("chevron_up", false, Some(16)),
    AeonLogo => ("aeon_logo", true, None),
    SnapGrid => ("snap_grid", false, Some(16)),
    SnapRotate => ("snap_rotate", false, Some(16)),
    FolderOpen => ("folder_open", false, Some(16)),
    Play => ("play", false, Some(16)),
    PlayReverse => ("play_reverse", false, Some(16)),
    Pause => ("pause", false, Some(16)),
    Stop => ("stop", false, Some(16)),
    Hand => ("hand", false, Some(16)),
    Undo => ("undo", false, Some(16)),
    Lock => ("lock", false, Some(16)),
    Unlock => ("unlock", false, Some(16)),
    MoreVert => ("more_vert", false, Some(16)),
    VideoCamera => ("video_camera", false, Some(16)),
    Terminal => ("terminal", false, Some(16)),
    Star => ("star", false, Some(16)),
    UiPanel => ("ui_panel", false, Some(16)),
    Hierarchy => ("hierarchy", false, Some(16)),
    Stats => ("stats", false, Some(16)),
    InfoPanel => ("info_panel", false, Some(16)),
    Fullscreen => ("fullscreen", false, Some(16)),
    User => ("user", false, Some(16)),
    Clock => ("clock", false, Some(16)),
    SplitView => ("split_view", false, Some(16)),
    AppsAdd => ("apps_add", false, Some(16)),
    Trash => ("trash", false, Some(16)),
    Warning => ("warning", false, Some(16)),
    Help => ("help", false, Some(16)),
    List => ("list", false, Some(16)),
    Redo => ("redo", false, Some(16)),
    Animation => ("animation", false, Some(16)),
    Material => ("material", false, Some(16)),
    Animator => ("animator", false, Some(16)),
    Image => ("image", false, Some(16)),
    Script => ("script", false, Some(16)),
    Lightning => ("lightning", false, Some(16)),
    Sliders => ("sliders", false, Some(16)),
    Text => ("text", false, Some(16)),
    Checkbox => ("checkbox", false, Some(16)),
    Package => ("package", false, Some(16)),
    Palette => ("palette", false, Some(16)),
    Button => ("button", false, Some(16)),
    TextInput => ("text_input", false, Some(16)),
    Plugin => ("plugin", false, Some(16)),
    LogoCube => ("logo_cube", false, Some(16)),
    Compass => ("compass", false, Some(16)),
    Keyboard => ("keyboard", false, Some(16)),
    Mouse => ("mouse", false, Some(16)),
    Flask => ("flask", false, Some(16)),
    Search => ("search", false, Some(16)),
    Save => ("save", false, Some(16)),
    Refresh => ("refresh", false, Some(16)),
    Copy => ("copy", false, Some(16)),
    Close => ("close", false, Some(16)),
    Filter => ("filter", false, Some(16)),
    Magnet => ("magnet", false, Some(16)),
    Globe => ("globe", false, Some(16)),
    SetSquare => ("set_square", false, Some(16)),
    Shield => ("shield", false, Some(16)),
    Ruler => ("ruler", false, Some(16)),
    Gamepad => ("gamepad", false, Some(16)),
    Runner => ("runner", false, Some(16)),
    Tag => ("tag", false, Some(16)),
    Monitor => ("monitor", false, Some(16)),
    Check => ("check", false, Some(16)),
    Target => ("target", false, Some(16)),
    Joystick => ("joystick", false, Some(16)),
    Droplet => ("droplet", false, Some(16)),
    Layers => ("layers", false, Some(16)),
    Link => ("link", false, Some(16)),
    Edit => ("edit", false, Some(16)),
    Clear => ("clear", false, Some(16)),
    StepForward => ("step_forward", false, Some(16)),
    SkipStart => ("skip_start", false, Some(16)),
    Rocket => ("rocket", false, Some(16)),
    Power => ("power", false, Some(16)),
    FileNew => ("file_new", false, Some(16)),
    Window => ("window", false, Some(16)),
    Cloud => ("cloud", false, Some(16)),
    Shadow => ("shadow", false, Some(16)),
    Anchor => ("anchor", false, Some(16)),
    Pin => ("pin", false, Some(16)),
    Flag => ("flag", false, Some(16)),
    Wave => ("wave", false, Some(16)),
    Fog => ("fog", false, Some(16)),
    Mobile => ("mobile", false, Some(16)),
    Tablet => ("tablet", false, Some(16)),
    Tv => ("tv", false, Some(16)),
    Gem => ("gem", false, Some(16)),
    Cut => ("cut", false, Some(16)),
    Crystal => ("crystal", false, Some(16)),
    Roughness => ("roughness", false, Some(16)),
    ArrowRight => ("arrow_right", false, Some(16)),
    Wind => ("wind", false, Some(16)),
    Bell => ("bell", false, Some(16)),
    Tooltip => ("tooltip", false, Some(16)),
    Tabs => ("tabs", false, Some(16)),
    Ear => ("ear", false, Some(16)),
    Sensor => ("sensor", false, Some(16)),
    Bolt => ("bolt", false, Some(16)),
    SunCloud => ("sun_cloud", false, Some(16)),
    Mirror => ("mirror", false, Some(16)),
    Foldable => ("foldable", false, Some(16)),
    Capsule => ("capsule", false, Some(16)),
    Torus => ("torus", false, Some(16)),
    Platform => ("platform", false, Some(16)),
    Gun => ("gun", false, Some(16)),
    Explosion => ("explosion", false, Some(16)),
    Cavity => ("cavity", false, Some(16)),
    Padding => ("padding", false, Some(16)),
    Opaque => ("opaque", false, Some(16)),
    Block => ("block", false, Some(16)),
    Castle => ("castle", false, Some(16)),
    WindowMinimize => ("window_minimize", false, Some(16)),
    WindowMaximize => ("window_maximize", false, Some(16)),
    WindowRestore => ("window_restore", false, Some(16)),
    Broom => ("broom", false, Some(16)),
    LineRenderer => ("line_renderer", false, Some(16)),
}
