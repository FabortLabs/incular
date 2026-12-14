use super::RendererError;
#[cfg(incular_d3d11)]
use super::d3d11 as wgpu;
use std::sync::{Arc, OnceLock};

/// A device/format-owned pipeline compiled once, when first needed by a draw.
/// Clones share both successful compilation and a labeled validation failure.
///
/// Content pipelines can be drawn in passes with or without the clip stencil
/// attachment; each form compiles independently on first use, so frames
/// without stencil clips never allocate a stencil texture.
#[derive(Clone)]
pub(crate) struct DeferredPipeline(Arc<DeferredPipelineInner>);

type PipelineResult = Result<wgpu::RenderPipeline, String>;

#[cfg(incular_d3d11)]
pub(crate) type CreatedPipeline = PipelineResult;
#[cfg(not(incular_d3d11))]
pub(crate) type CreatedPipeline = wgpu::RenderPipeline;

struct DeferredPipelineInner {
    /// Scopes validation errors; browsers cannot resolve the scope in place.
    #[cfg(not(incular_d3d11))]
    #[cfg_attr(target_arch = "wasm32", expect(dead_code))]
    device: wgpu::Device,
    label: &'static str,
    stencil_optional: bool,
    /// Builds the pipeline; the flag selects a stencil-tested form.
    create: Box<dyn Fn(bool) -> CreatedPipeline + Send + Sync>,
    /// `[stenciled, stencil-free]`; the second stays empty unless optional.
    values: [OnceLock<PipelineResult>; 2],
}

/// Per-device admission, shared across target formats and windows.
#[derive(Default)]
pub(crate) struct Prediction {
    pub(crate) pause: std::sync::atomic::AtomicUsize,
    #[cfg(not(any(incular_d3d11, target_arch = "wasm32")))]
    pub(crate) busy: std::sync::atomic::AtomicBool,
}

impl DeferredPipeline {
    pub(crate) fn new(
        #[cfg_attr(
            incular_d3d11,
            expect(unused_variables, reason = "D3D11 returns synchronous pipeline errors")
        )]
        device: &wgpu::Device,
        label: &'static str,
        stencil_optional: bool,
        create: impl Fn(bool) -> CreatedPipeline + Send + Sync + 'static,
    ) -> Self {
        Self(Arc::new(DeferredPipelineInner {
            #[cfg(not(incular_d3d11))]
            device: device.clone(),
            label,
            stencil_optional,
            create: Box::new(create),
            values: [OnceLock::new(), OnceLock::new()],
        }))
    }

    /// The pipeline for a pass with a clip stencil attachment.
    pub(crate) fn get(&self) -> Result<&wgpu::RenderPipeline, RendererError> {
        self.get_for(true)
    }

    /// The pipeline matching a pass with (`stenciled`) or without a stencil
    /// attachment. Pipelines with a fixed stencil contract ignore the flag.
    pub(crate) fn get_for(&self, stenciled: bool) -> Result<&wgpu::RenderPipeline, RendererError> {
        let stenciled = stenciled || !self.0.stencil_optional;
        self.0.values[usize::from(!stenciled)]
            .get_or_init(|| {
                #[cfg(incular_d3d11)]
                {
                    (self.0.create)(stenciled)
                }
                #[cfg(all(not(incular_d3d11), not(target_arch = "wasm32")))]
                {
                    let scope = self
                        .0
                        .device
                        .push_error_scope(wgpu::ErrorFilter::Validation);
                    let pipeline = (self.0.create)(stenciled);
                    // Native pipeline creation and validation are synchronous;
                    // resolving this error scope does not wait for GPU execution.
                    match pollster::block_on(scope.pop()) {
                        Some(error) => Err(error.to_string()),
                        None => Ok(pipeline),
                    }
                }
                // Browsers resolve error scopes on a later task, and the page
                // thread cannot block for it. Validation failures reach the
                // device's uncaptured-error handler instead.
                #[cfg(target_arch = "wasm32")]
                Ok((self.0.create)(stenciled))
            })
            .as_ref()
            .map_err(|reason| RendererError::PipelineCreation {
                label: self.0.label.to_owned(),
                reason: reason.clone(),
            })
    }

    #[cfg(not(any(incular_d3d11, target_arch = "wasm32")))]
    pub(crate) fn resolved_without_stencil(&self) -> bool {
        self.0.values[usize::from(self.0.stencil_optional)]
            .get()
            .is_some()
    }

    /// One optional compile per device, no waiting queue. Only enter the
    /// ordinary OnceLock on the worker itself: if visible work wins the
    /// race it compiles immediately, otherwise it joins that same compile.
    #[cfg(not(any(incular_d3d11, target_arch = "wasm32")))]
    pub(crate) fn try_prepare(
        &self,
        gate: &Arc<Prediction>,
        deadline: Option<incular_core::time::Instant>,
    ) {
        use std::sync::atomic::Ordering;
        struct Permit(Arc<Prediction>);
        impl Drop for Permit {
            fn drop(&mut self) {
                self.0.busy.store(false, Ordering::Release);
            }
        }
        if gate.busy.swap(true, Ordering::Acquire) {
            return;
        }
        let permit = Permit(Arc::clone(gate));
        let pipeline = self.clone();
        // Dropping the closure releases the permit even on spawn failure.
        let _ = std::thread::Builder::new()
            .name("incular-pipeline-predict".into())
            .spawn(move || {
                if permit.0.pause.load(Ordering::Relaxed) == 0
                    && deadline.is_none_or(|end| incular_core::time::Instant::now() < end)
                {
                    let _ = pipeline.get_for(false);
                }
            });
    }

    pub(crate) fn is_created(&self) -> bool {
        self.0
            .values
            .iter()
            .any(|value| matches!(value.get(), Some(Ok(_))))
    }
}

/// Starts compiling `pipelines` on worker threads, one each, so a window's
/// first frame waits for the slowest of them rather than their sum, the way
/// Impeller builds its pipelines while the app starts. Both stencil forms
/// are built; backends that cache compiled shaders compile each module once.
/// A draw that needs a pipeline still compiling waits for that one.
///
/// Direct3D 11 embeds bytecode compiled at build time, and browsers cannot
/// block, so neither warms.
#[cfg(not(any(incular_d3d11, target_arch = "wasm32")))]
pub(crate) fn warm(pipelines: &[&DeferredPipeline]) {
    for pipeline in pipelines {
        let pipeline = (*pipeline).clone();
        // Without a thread the pipeline still compiles on first use.
        let _ = std::thread::Builder::new()
            .name("incular-pipeline-warmup".into())
            .spawn(move || {
                let _ = pipeline.get_for(false);
                let _ = pipeline.get_for(true);
            });
    }
}
