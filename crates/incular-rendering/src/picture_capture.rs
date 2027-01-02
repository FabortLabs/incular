//! Explicit picture export recording through the existing retained layer path.
use crate::{DisplayList, LayerImageScene, LayerTree, PaintCommand};
use incular_core::{Offset, Rect, Size, Transform};

/// Validation and execution failures of an explicit retained-picture capture.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PictureCaptureError {
    InvalidDimensions,
    InvalidRecording,
    BoundaryUnavailable,
    UnsupportedContent,
    Renderer(String),
    Readback(String),
    Encode(String),
    Unsupported(String),
}

impl std::fmt::Display for PictureCaptureError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::InvalidDimensions => f.write_str("capture dimensions or pixel ratio are invalid"),
            Self::InvalidRecording => f.write_str("capture recording has unbalanced canvas state"),
            Self::BoundaryUnavailable => {
                f.write_str("the repaint boundary is missing, hidden, dirty, or has not painted")
            }
            Self::UnsupportedContent => {
                f.write_str("this recording contains external/native texture content")
            }
            Self::Renderer(message) => write!(f, "capture renderer: {message}"),
            Self::Readback(message) => write!(f, "capture readback: {message}"),
            Self::Encode(message) => write!(f, "PNG encoding: {message}"),
            Self::Unsupported(message) => write!(f, "picture capture unavailable: {message}"),
        }
    }
}

impl std::error::Error for PictureCaptureError {}

impl LayerImageScene {
    /// Records a display list in local coordinates, with the same raster
    /// path used by offset layers. Fractional physical extents round up.
    pub fn from_display_list(
        display_list: DisplayList,
        logical_size: Size,
        pixel_ratio: f64,
    ) -> Result<Self, PictureCaptureError> {
        Self::checked_physical_size(logical_size, pixel_ratio)?;
        if display_list.recording_scope_imbalance() != 0 {
            return Err(PictureCaptureError::InvalidRecording);
        }
        // Raw DisplayLists need validation too; Canvas's imbalance flag
        // alone covers only lists recorded through Canvas::finish.
        let mut depth = [0usize; 6];
        for command in crate::expand_pictures(display_list.commands()) {
            use PaintCommand::*;
            let (scope, push) = match command {
                PushTransform { .. } => (0, true),
                PopTransform => (0, false),
                PushClip { .. }
                | PushClipRectDifference { .. }
                | PushClipRRect { .. }
                | PushClipOval { .. }
                | PushClipPath { .. } => (1, true),
                PopClip => (1, false),
                PushOpacity { .. } => (2, true),
                PopOpacity => (2, false),
                PushSlot { .. } => (3, true),
                PopSlot => (3, false),
                PushSurfacePartition { .. } => (4, true),
                PopSurfacePartition => (4, false),
                PushCanvasLayer { .. }
                | PushCanvasFilterLayer { .. }
                | PushBlur { .. }
                | PushMorphology { .. }
                | PushViewportStretch { .. }
                | PushDropShadow { .. }
                | PushColorFilter { .. }
                | PushImageColorFilter { .. }
                | PushImageOpacity { .. }
                | PushBlend { .. }
                | PushShaderMask { .. }
                | PushBackdropFilter { .. }
                | PushMatrixFilter { .. }
                | PushProjectiveTransform { .. } => (5, true),
                PopEffect => (5, false),
                _ => continue,
            };
            if push {
                depth[scope] += 1;
            } else {
                depth[scope] = depth[scope]
                    .checked_sub(1)
                    .ok_or(PictureCaptureError::InvalidRecording)?;
            }
        }
        if depth != [0; 6] {
            return Err(PictureCaptureError::InvalidRecording);
        }
        let bounds = Rect::from_origin_size(Offset::ZERO, logical_size);
        let mut tree = LayerTree::new();
        let root = tree.create_transform(Transform::IDENTITY);
        // A retained frame may itself contain picture references/slots.
        // Flatten those once before wrapping it as a fresh picture.
        let picture = tree.create_picture(display_list.expanded(), bounds);
        tree.set_root(root);
        tree.set_children(root, [picture]);
        tree.record_offset_layer_for_image(root, bounds, pixel_ratio)
            .ok_or(PictureCaptureError::InvalidRecording)
    }

    /// Validates logical extent and scaling before any GPU allocation.
    pub fn checked_physical_size(
        size: Size,
        pixel_ratio: f64,
    ) -> Result<(u32, u32), PictureCaptureError> {
        let scale = pixel_ratio as f32;
        if !pixel_ratio.is_finite() || !scale.is_finite() || scale <= 0. {
            return Err(PictureCaptureError::InvalidDimensions);
        }
        let pixels = |extent: f32| {
            let physical = (f64::from(extent) * pixel_ratio).ceil();
            if physical > 0. && physical <= f64::from(u32::MAX) {
                Ok(physical as u32)
            } else {
                Err(PictureCaptureError::InvalidDimensions)
            }
        };
        Ok((pixels(size.width)?, pixels(size.height)?))
    }
}
