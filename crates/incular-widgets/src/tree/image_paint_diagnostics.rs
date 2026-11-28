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
    ) {
        let Some(state) = &mut self.image_paint_diagnostics else {
            return;
        };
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
        if state.previous.get(&info.source) == Some(&info) {
            return;
        }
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
