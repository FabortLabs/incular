use incular_core::Rect;

use crate::{Canvas, LayerId, LayerTree, PictureCacheHints, UnbalancedCanvas};

/// A painting context requires a live layer that can contain children.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct InvalidPaintingContainer(pub LayerId);

impl std::fmt::Display for InvalidPaintingContainer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "painting context requires a live container layer: {:?}",
            self.0
        )
    }
}

impl std::error::Error for InvalidPaintingContainer {}

/// Lazily records a picture within a retained container layer.
///
/// A canvas request or cache hint immediately appends the active picture.
/// Call [Self::stop_recording] to publish its drawing. An incomplete or
/// invalid recording is discarded without changing completed siblings.
pub struct PaintingContext<'a> {
    tree: &'a mut LayerTree,
    container: LayerId,
    estimated_bounds: Rect,
    recording: Option<Recording>,
}

struct Recording {
    layer: LayerId,
    canvas: Canvas,
    hints: PictureCacheHints,
}

impl<'a> PaintingContext<'a> {
    /// Creates a context without appending a picture to the container yet.
    pub fn new(
        tree: &'a mut LayerTree,
        container: LayerId,
        estimated_bounds: Rect,
    ) -> Result<Self, InvalidPaintingContainer> {
        if !tree.is_painting_container(container) {
            return Err(InvalidPaintingContainer(container));
        }
        Ok(Self {
            tree,
            container,
            estimated_bounds,
            recording: None,
        })
    }

    /// The layer tree, including the active picture if recording has begun.
    pub fn layers(&self) -> &LayerTree {
        self.tree
    }

    /// Whether this context has an active picture, without starting one.
    #[must_use]
    pub const fn is_recording(&self) -> bool {
        self.recording.is_some()
    }

    /// Starts recording if needed, or returns the current recording canvas.
    pub fn canvas(&mut self) -> &mut Canvas {
        &mut self.recording().canvas
    }

    /// Hints that the active picture is complex, starting it if needed.
    pub fn set_is_complex_hint(&mut self) {
        self.set_hint(|hints| hints.is_complex = true);
    }

    /// Hints that the active picture is likely to change next frame.
    pub fn set_will_change_hint(&mut self) {
        self.set_hint(|hints| hints.will_change = true);
    }

    /// Publishes the active picture, or returns `Ok(None)` if idle.
    ///
    /// On a canvas finalization error the tentative picture is removed, and the next
    /// recording starts with neither hint set.
    pub fn stop_recording(&mut self) -> Result<Option<LayerId>, UnbalancedCanvas> {
        let Some(Recording {
            layer,
            canvas,
            hints,
        }) = self.recording.take()
        else {
            return Ok(None);
        };
        match canvas.try_finish() {
            Ok(mut display) => {
                display.set_picture_cache_hints(hints);
                self.tree
                    .update_picture(layer, display, self.estimated_bounds);
                Ok(Some(layer))
            }
            Err(error) => {
                self.tree.discard_recording_picture(self.container, layer);
                Err(error)
            }
        }
    }

    fn recording(&mut self) -> &mut Recording {
        self.recording.get_or_insert_with(|| Recording {
            layer: self
                .tree
                .append_recording_picture(self.container, self.estimated_bounds),
            canvas: Canvas::default(),
            hints: PictureCacheHints::NONE,
        })
    }

    fn set_hint(&mut self, update: impl FnOnce(&mut PictureCacheHints)) {
        let record = self.recording();
        let before = record.hints;
        update(&mut record.hints);
        if record.hints != before {
            let (layer, hints) = (record.layer, record.hints);
            self.tree.set_recording_picture_hints(layer, hints);
        }
    }
}

impl Drop for PaintingContext<'_> {
    fn drop(&mut self) {
        if let Some(record) = self.recording.take() {
            self.tree
                .discard_recording_picture(self.container, record.layer);
        }
    }
}
