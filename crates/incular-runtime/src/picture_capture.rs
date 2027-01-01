//! UI-thread snapshot recording without opening another window or waiting on the GPU.
use crate::{Application, Runtime};
use incular_platform::WindowId;
use incular_rendering::{LayerImageScene, PictureCaptureError};
use incular_widgets::internal::Key;

impl Runtime {
    /// Records a keyed repaint boundary from the last completed paint.
    /// A dirty or unmounted boundary fails; this does not advance the frame.
    /// Use a unique key (prefer a GlobalKey) for the boundary.
    pub fn record_repaint_boundary_image(
        &mut self,
        key: impl Into<Key>,
        pixel_ratio: f64,
    ) -> Result<LayerImageScene, PictureCaptureError> {
        let tree = self.tree_mut();
        let element = tree
            .element_with_key(&key.into())
            .ok_or(PictureCaptureError::BoundaryUnavailable)?;
        let size = tree
            .element_layout_size(element)
            .ok_or(PictureCaptureError::BoundaryUnavailable)?;
        LayerImageScene::checked_physical_size(size, pixel_ratio)?;
        if tree.repaint_boundary_has_native_surface(element) {
            return Err(PictureCaptureError::UnsupportedContent);
        }
        tree.record_repaint_boundary_for_image(element, pixel_ratio)
            .ok_or(PictureCaptureError::BoundaryUnavailable)
    }
}

impl Application {
    /// Records a keyed boundary in one application window. The returned
    /// immutable scene can outlive the widget or its window.
    pub fn record_repaint_boundary_image(
        &mut self,
        window: WindowId,
        key: impl Into<Key>,
        pixel_ratio: f64,
    ) -> Result<LayerImageScene, PictureCaptureError> {
        self.with_window_runtime(window, |runtime| {
            runtime.record_repaint_boundary_image(key, pixel_ratio)
        })
        .ok_or(PictureCaptureError::BoundaryUnavailable)?
    }
}

impl crate::UiDispatcher {
    /// Queues a recording on the owning window's UI thread. A GlobalKey is
    /// unique and thread-transferable, unlike a local typed key. Await off
    /// the UI turn; an app/window that has closed yields BoundaryUnavailable.
    pub fn record_repaint_boundary_image(
        &self,
        key: incular_widgets::GlobalKey,
        pixel_ratio: f64,
    ) -> impl std::future::Future<Output = Result<LayerImageScene, PictureCaptureError>> + use<>
    {
        let (reply, recording) = tokio::sync::oneshot::channel();
        self.dispatch(move |runtime| {
            if !reply.is_closed() {
                let _ = reply.send(runtime.record_repaint_boundary_image(key, pixel_ratio));
            }
        });
        async move {
            recording
                .await
                .map_err(|_| PictureCaptureError::BoundaryUnavailable)?
        }
    }
}
