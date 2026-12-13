//! Optional size reporting at the point a retained image actually paints.

use incular_core::Size;
use std::{rc::Rc, sync::Arc};

/// Decoded and displayed dimensions seen in one image paint. Both are in
/// physical pixels; the display size is the allocated box, not the fitted
/// image's cropped or letterboxed destination.
#[derive(Clone, Debug, PartialEq)]
pub struct ImagePaintSizeInfo {
    pub source: Arc<str>,
    pub image_size: Size,
    pub display_size: Size,
}

/// A debug observer of a retained image's size at paint time.
pub type ImagePaintObserver = Rc<dyn Fn(&ImagePaintSizeInfo)>;

/// Flutter's initial allowance for decoded memory above displayed memory.
pub const DEFAULT_DEBUG_IMAGE_OVERHEAD_ALLOWANCE: u64 = 128 * 1024;

impl ImagePaintSizeInfo {
    /// Estimates RGBA storage including mip levels, as Flutter does.
    #[must_use]
    pub fn estimated_bytes(size: Size) -> u64 {
        (f64::from(size.width) * f64::from(size.height) * 4. * (4. / 3.)) as u64
    }
}

/// A debug-only oversized decode warning emitted from an actual paint.
#[derive(Clone, Debug, PartialEq)]
pub struct OversizedImageWarning {
    pub size: ImagePaintSizeInfo,
    pub device_pixel_ratio: f64,
    pub overhead_bytes: u64,
}

impl std::fmt::Display for OversizedImageWarning {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let info = &self.size;
        let width = info.display_size.width as u64;
        let height = info.display_size.height as u64;
        write!(
            f,
            "Image {} has a display size of {width}×{height} but a decode size of {}×{}, which uses an additional {}KB (assuming a device pixel ratio of {:?}).\n\nConsider resizing the asset ahead of time, supplying a cacheWidth parameter of {width}, a cacheHeight parameter of {height}, or using a ResizeImage.",
            info.source,
            info.image_size.width as u64,
            info.image_size.height as u64,
            self.overhead_bytes / 1024,
            self.device_pixel_ratio
        )
    }
}

pub type OversizedImageObserver = Rc<dyn Fn(&OversizedImageWarning)>;

/// Opt-in oversized image visualization. None when diagnostics are off.
#[derive(Clone)]
pub struct DebugOversizedImages {
    pub overhead_allowance: u64,
    pub on_warning: Option<OversizedImageObserver>,
}

impl Default for DebugOversizedImages {
    fn default() -> Self {
        Self {
            overhead_allowance: DEFAULT_DEBUG_IMAGE_OVERHEAD_ALLOWANCE,
            on_warning: None,
        }
    }
}

#[cfg(debug_assertions)]
use super::*;

#[cfg(debug_assertions)]
pub(super) struct ImagePaintDiagnostics {
    observer: ImagePaintObserver,
    previous: FastHashMap<Arc<str>, ImagePaintSizeInfo>,
    pending: FastHashMap<Arc<str>, ImagePaintSizeInfo>,
}

#[cfg(debug_assertions)]
impl WidgetTree {
    pub(super) fn report_image_paint(
        &mut self,
        image: &ImageHandle,
        size: Size,
        debug_label: Option<&Arc<str>>,
    ) -> bool {
        if (self.image_paint_diagnostics.is_none() && self.debug_oversized_images.is_none())
            || size.width <= 0.
            || size.height <= 0.
        {
            return false;
        }
        let scale = self.environment.scale_factor;
        let scale = if scale.is_finite() && scale > 0. {
            scale
        } else {
            1.
        };
        let display_extent =
            |extent: f32| (f64::from(extent) * scale).min(f64::from(f32::MAX)) as f32;
        let decoded = image.decoded();
        let (width, height) = (decoded.width(), decoded.height());
        let source = debug_label
            .cloned()
            .unwrap_or_else(|| match image.source() {
                incular_image::ImageSource::Asset(label) => Arc::from(label.as_str()),
                incular_image::ImageSource::FileSystem(path) => {
                    Arc::from(path.to_string_lossy().as_ref())
                }
                _ => Arc::from(format!("<Unknown Image({width}×{height})>")),
            });
        let info = ImagePaintSizeInfo {
            source,
            image_size: Size::new(width as f32, height as f32),
            display_size: Size::new(display_extent(size.width), display_extent(size.height)),
        };
        let invert = self
            .debug_oversized_images
            .as_ref()
            .is_some_and(|diagnostics| {
                let overhead = ImagePaintSizeInfo::estimated_bytes(info.image_size)
                    .saturating_sub(ImagePaintSizeInfo::estimated_bytes(info.display_size));
                if overhead <= diagnostics.overhead_allowance {
                    return false;
                }
                let warning = OversizedImageWarning {
                    size: info.clone(),
                    device_pixel_ratio: scale,
                    overhead_bytes: overhead,
                };
                if let Some(observer) = &diagnostics.on_warning {
                    observer(&warning);
                }
                true
            });
        if let Some(state) = &mut self.image_paint_diagnostics
            && state.previous.get(&info.source) != Some(&info)
        {
            (state.observer)(&info);
            let area = |size: Size| f64::from(size.width) * f64::from(size.height);
            if state
                .pending
                .get(&info.source)
                .is_none_or(|current| area(current.display_size) < area(info.display_size))
            {
                state.pending.insert(info.source.clone(), info);
            }
        }
        invert
    }

    pub(super) fn finish_image_paint_diagnostics(&mut self) {
        if let Some(state) = &mut self.image_paint_diagnostics
            && !state.pending.is_empty()
        {
            std::mem::swap(&mut state.previous, &mut state.pending);
            state.pending.clear();
        }
    }
}

impl super::WidgetTree {
    /// Enables debug-only warnings and visual highlighting for overly large
    /// image decodes. Removing it repaints with the authored colors again.
    pub fn set_debug_invert_oversized_images(
        &mut self,
        diagnostics: Option<DebugOversizedImages>,
    ) -> bool {
        #[cfg(debug_assertions)]
        {
            if self.debug_oversized_images.is_none() && diagnostics.is_none() {
                return false;
            }
            self.debug_oversized_images = diagnostics.map(Box::new);
            let images: Vec<_> = self
                .renders
                .iter()
                .filter_map(|(id, node)| {
                    matches!(node.object.kind(), RenderKind::Image { .. })
                        .then_some(RenderObjectId(id))
                })
                .collect();
            for image in images {
                self.mark_render_dirty(image, DirtyFlags::PAINT, false);
            }
            true
        }
        #[cfg(not(debug_assertions))]
        {
            let _ = diagnostics;
            false
        }
    }

    /// Observes actual image paints in this view's physical pixels. Already
    /// reported geometry is not emitted again until it changes. Disabled
    /// in release builds; this does not invalidate retained pictures.
    pub fn set_debug_on_paint_image(&mut self, observer: Option<ImagePaintObserver>) {
        #[cfg(debug_assertions)]
        {
            self.image_paint_diagnostics = observer.map(|observer| {
                Box::new(ImagePaintDiagnostics {
                    observer,
                    previous: FastHashMap::default(),
                    pending: FastHashMap::default(),
                })
            });
        }
        #[cfg(not(debug_assertions))]
        let _ = observer;
    }
}
