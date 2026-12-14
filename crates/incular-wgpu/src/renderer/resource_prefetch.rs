//! Post-submit side work for pictures in the compositor's predicted order.
//! Paint already owns decoded, immutable ImageHandles. Never call a provider,
//! start I/O, or synthesize an image from a dynamic layer here.

use super::frame_budget::{Planner, Work};
use super::*;

const COMMANDS: usize = 512;
const UPLOADS: usize = 2;
const BYTES: usize = 512 * 1024;

#[derive(Default)]
pub(super) struct Demand {
    images: Cursor,
    #[cfg(not(any(incular_d3d11, target_arch = "wasm32")))]
    pipelines: Cursor,
}

#[derive(Default)]
struct Cursor {
    picture: usize,
    command: usize,
}

impl Demand {
    pub(super) fn pending(&self, count: usize) -> bool {
        #[cfg(not(any(incular_d3d11, target_arch = "wasm32")))]
        if self.pipelines.picture < count {
            return true;
        }
        self.images.picture < count
    }
}

impl Cursor {
    /// Separate bounded walks: a pipeline still compiling must not hold up
    /// image uploads, or a large upload hide the first cold pipeline.
    fn walk(
        &mut self,
        list: &DisplayList,
        schedule: PrefetchBudget<'_>,
        mut visit: impl FnMut(&PaintCommand) -> bool,
    ) {
        let mut commands = COMMANDS;
        while let Some(next) = list.prefetch_pictures().get(self.picture) {
            let paints = next.picture().commands();
            while let Some(paint) = paints.get(self.command) {
                if commands == 0 || !schedule.admits(Duration::ZERO) || !visit(paint) {
                    return;
                }
                commands -= 1;
                self.command += 1;
            }
            self.picture += 1;
            self.command = 0;
        }
    }
}

impl WgpuRenderer {
    pub(super) fn prefetch_resources(
        &mut self,
        list: &DisplayList,
        demand: &mut Demand,
        schedule: PrefetchBudget<'_>,
        planner: &mut Planner,
    ) {
        #[cfg(not(any(incular_d3d11, target_arch = "wasm32")))]
        demand.pipelines.walk(list, schedule, |paint| {
            if let Some(pipeline) = self.predicted_pipeline(paint)
                && !pipeline.resolved_without_stencil()
            {
                // Recheck on a later idle frame. No queued backlog if the
                // direction changes or the worker misses its start deadline.
                pipeline.try_prepare(&self.shared.inner.prediction, schedule.deadline());
                return false;
            }
            true
        });

        let mut uploads = UPLOADS;
        let mut bytes = BYTES;
        demand.images.walk(list, schedule, |paint| {
            if let Some(image) = predicted_image(paint) {
                let size = image.decoded().pixels().len();
                if size <= BYTES {
                    if uploads == 0 || size > bytes || !schedule.admits(planner.cost(Work::Image)) {
                        return false;
                    }
                    let started = Instant::now();
                    let Some(uploaded) = self.shared.prefetch_image(image) else {
                        return false;
                    };
                    if uploaded {
                        planner.record(Work::Image, started.elapsed());
                        uploads -= 1;
                        bytes -= size;
                        self.counters.image_texture_creations += 1;
                        self.counters.image_texture_uploads += 1;
                    }
                }
            }
            true
        });
    }

    // Common pipelines already compile at startup. Predict only deferred
    // variants with an unambiguous command-level signal. A future ancestor
    // stencil, if needed, still selects its own variant on demand.
    #[cfg(not(any(incular_d3d11, target_arch = "wasm32")))]
    fn predicted_pipeline(&self, paint: &PaintCommand) -> Option<&DeferredPipeline> {
        match paint {
            PaintCommand::SolidVertices { vertices, color }
                if color.alpha != 0 && !vertices.triangle_indices().is_empty() =>
            {
                Some(&self.vertex_mesh_pipeline)
            }
            PaintCommand::ColoredVertices { vertices, opacity }
            | PaintCommand::GradientVertices {
                vertices, opacity, ..
            } if *opacity != 0 && !vertices.triangle_indices().is_empty() => {
                Some(&self.vertex_mesh_pipeline)
            }
            PaintCommand::TintedAtlasSprite { opacity, .. } if *opacity > 0. => {
                Some(&self.filtered_image_pipeline)
            }
            PaintCommand::PushImageColorFilter { .. } => Some(&self.filtered_image_pipeline),
            _ => None,
        }
    }
}

fn predicted_image(paint: &PaintCommand) -> Option<&ImageHandle> {
    match paint {
        PaintCommand::Image {
            image,
            sampling: ImageSampling::Nearest,
            ..
        } if crate::image_pages::page_sized(image) => None,
        PaintCommand::Image {
            image,
            opacity,
            destination,
            ..
        }
        | PaintCommand::TintedAtlasSprite {
            image,
            opacity,
            destination,
            ..
        } if *opacity > 0. && destination.size.width > 0. && destination.size.height > 0. => {
            Some(image)
        }
        _ => None,
    }
}
