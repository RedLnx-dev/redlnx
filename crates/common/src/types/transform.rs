// RedLnx - 2026 - Read the manifesto : https://redlnx.dev
// Agpl3 - © Daniele Di Egidio
//
//
//                  ▄
//                  █   ▄
//                 █▀  ▄▀
//               ▄██▒▄▄█
//              ▄███▄▄███▄▄
//    ▒▒▒▒▒▒▒▒▒▄████████████      ██████╗ ███████╗██████╗ ██╗     ███╗   ██╗██╗  ██╗
//      ▒▒▒▒▒▒▀███████████▄██▄    ██╔══██╗██╔════╝██╔══██╗██║     ████╗  ██║╚██╗██╔╝
//        ▒▒▒▒▄████████████████   ██████╔╝█████╗  ██║  ██║██║     ██╔██╗ ██║ ╚███╔╝
//           ▄████████████████    ██╔══██╗██╔══╝  ██║  ██║██║     ██║╚██╗██║ ██╔██╗
//          ▄███████████▀▀▀▀▀▀    ██║  ██║███████╗██████╔╝███████╗██║ ╚████║██╔╝ ██╗
//          ██████▀▒▒▀██▄         ╚═╝  ╚═╝╚══════╝╚═════╝ ╚══════╝╚═╝  ╚═══╝╚═╝  ╚═╝
//         ████▀▀▒▒▒▒▒▀██▄
//        ██▀▀       ▒▒▒███
//       ▀▀              ▀▀█
//
//    "The old world is dying, and the new world struggles to be born: now is the time of monsters."
//    A. Gramsci
//

//! Transform panel types: crop, upright/perspective and geometry.

use serde::{Deserialize, Serialize};

/// Transform settings for image geometry.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct TransformSettings {
    /// Crop settings.
    pub crop: CropSettings,
    /// Upright/perspective correction mode.
    pub upright_mode: UprightMode,
    /// Perspective correction settings.
    pub perspective: PerspectiveSettings,
    /// Rotation angle in degrees (-45 to +45).
    pub rotation: f32,
    /// Flip horizontally.
    pub flip_horizontal: bool,
    /// Flip vertically.
    pub flip_vertical: bool,
    /// Constrain to crop ratio when rotating.
    pub constrain_crop: bool,
    /// Frame orientation the edit shows, as an EXIF tag (1..=8) on the
    /// file's own scale (XMP `tiff:Orientation`). `None` keeps the file's
    /// EXIF orientation.
    pub orientation: Option<u16>,
}

impl Default for TransformSettings {
    fn default() -> Self {
        Self {
            crop: CropSettings::default(),
            upright_mode: UprightMode::Off,
            perspective: PerspectiveSettings::default(),
            rotation: 0.0,
            flip_horizontal: false,
            flip_vertical: false,
            constrain_crop: true,
            orientation: None,
        }
    }
}

/// Crop settings for image framing.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct CropSettings {
    /// Enable cropping.
    pub enabled: bool,
    /// Crop aspect ratio.
    pub aspect_ratio: AspectRatio,
    /// Custom aspect ratio width (if using custom).
    pub custom_ratio_width: f32,
    /// Custom aspect ratio height (if using custom).
    pub custom_ratio_height: f32,
    /// Crop angle/rotation relative to image.
    pub angle: f32,
    /// Crop left position (0-1 normalized).
    pub left: f32,
    /// Crop top position (0-1 normalized).
    pub top: f32,
    /// Crop right position (0-1 normalized).
    pub right: f32,
    /// Crop bottom position (0-1 normalized).
    pub bottom: f32,
    /// Constrain to original image.
    pub constrain_to_image: bool,
    /// Show crop overlay grid.
    pub show_overlay: bool,
    /// Overlay grid lines (2x2, 3x3, etc.).
    pub grid_lines: u8,
}

impl Default for CropSettings {
    fn default() -> Self {
        Self {
            enabled: false,
            aspect_ratio: AspectRatio::Original,
            custom_ratio_width: 1.0,
            custom_ratio_height: 1.0,
            angle: 0.0,
            left: 0.0,
            top: 0.0,
            right: 1.0,
            bottom: 1.0,
            constrain_to_image: true,
            show_overlay: true,
            grid_lines: 3,
        }
    }
}

/// Aspect ratio presets.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum AspectRatio {
    /// Use original image ratio.
    #[default]
    Original,
    /// 1:1 square.
    Square,
    /// 2:3 (standard photo).
    Ratio2x3,
    /// 3:2 (landscape photo).
    Ratio3x2,
    /// 4:5 (8x10 print).
    Ratio4x5,
    /// 5:4 (print).
    Ratio5x4,
    /// 5:7 (print).
    Ratio5x7,
    /// 7:5.
    Ratio7x5,
    /// 9:16 (vertical video).
    Ratio9x16,
    /// 16:9 (widescreen/video).
    Ratio16x9,
    /// 2.39:1 (cinemascope).
    Ratio239x1,
    /// 1.85:1 (theatrical).
    Ratio185x1,
    /// 21:9 (ultrawide).
    Ratio21x9,
    /// 4:3 (standard monitor).
    Ratio4x3,
    /// 3:4.
    Ratio3x4,
    /// A4 paper ratio.
    A4,
    /// A3 paper ratio.
    A3,
    /// Letter paper ratio.
    Letter,
    /// Legal paper ratio.
    Legal,
    /// Facebook cover photo.
    FacebookCover,
    /// Instagram portrait.
    InstagramPortrait,
    /// Instagram landscape.
    InstagramLandscape,
    /// Custom user-defined ratio.
    Custom,
    /// Freeform/unconstrained.
    Freeform,
}

/// Upright/perspective correction modes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum UprightMode {
    /// No automatic correction.
    #[default]
    Off,
    /// Auto level and perspective correction.
    Auto,
    /// Level only (horizontal).
    Level,
    /// Vertical only (correct converging verticals).
    Vertical,
    /// Full upright (level + vertical + horizontal).
    Full,
    /// Guided upright with user-defined lines.
    Guided,
    /// Manual perspective adjustment.
    Manual,
}

/// Perspective correction settings.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct PerspectiveSettings {
    /// Vertical perspective (-100 to +100).
    /// Positive corrects converging verticals (tilt up).
    pub vertical: f32,
    /// Horizontal perspective (-100 to +100).
    /// Corrects converging horizontals.
    pub horizontal: f32,
    /// Rotate distortion (-100 to +100).
    pub rotate: f32,
    /// Scale adjustment (0-200, 100 = no change).
    pub scale: f32,
    /// Aspect ratio adjustment (-100 to +100).
    pub aspect: f32,
    /// X offset (-100 to +100).
    pub offset_x: f32,
    /// Y offset (-100 to +100).
    pub offset_y: f32,
}

impl Default for PerspectiveSettings {
    fn default() -> Self {
        Self {
            vertical: 0.0,
            horizontal: 0.0,
            rotate: 0.0,
            scale: 100.0,
            aspect: 0.0,
            offset_x: 0.0,
            offset_y: 0.0,
        }
    }
}

/// Guided upright line definition.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct GuidedLine {
    /// Line start X (0-1 normalized).
    pub x1: f32,
    /// Line start Y (0-1 normalized).
    pub y1: f32,
    /// Line end X (0-1 normalized).
    pub x2: f32,
    /// Line end Y (0-1 normalized).
    pub y2: f32,
    /// Line type (horizontal or vertical reference).
    pub line_type: GuidedLineType,
}

/// Type of guided line for perspective correction.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum GuidedLineType {
    /// Horizontal reference line.
    Horizontal,
    /// Vertical reference line.
    Vertical,
    /// Horizontal level line.
    Level,
}

/// Guided upright settings.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GuidedUpright {
    /// User-defined guide lines.
    pub lines: Vec<GuidedLine>,
    /// Auto-detect horizontal lines.
    pub auto_horizontal: bool,
    /// Auto-detect vertical lines.
    pub auto_vertical: bool,
    /// Minimum line confidence (0-1).
    pub confidence_threshold: f32,
}

impl Default for GuidedUpright {
    fn default() -> Self {
        Self {
            lines: Vec::new(),
            auto_horizontal: true,
            auto_vertical: true,
            confidence_threshold: 0.5,
        }
    }
}
