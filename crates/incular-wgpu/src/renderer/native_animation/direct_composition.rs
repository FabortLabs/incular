//! Windows owns only presentation. Both the ordinary swapchain and the
//! transient animation image are wgpu surfaces on the existing DX12 device.
//! Rendering into a *detached* visual first is important: no intermediate
//! frame may show an untranslated or full-opacity source.

use super::*;
use crate::surface::configure_surface;
use windows::{
    Win32::{
        Foundation::HWND, Graphics::DirectComposition::*,
        System::Performance::QueryPerformanceCounter,
    },
    core::{Interface, Result as WinResult},
};

pub(crate) struct Composition {
    target: IDCompositionTarget,
    primary: IDCompositionVisual,
    device: IDCompositionDevice,
    animated: Option<Visual>,
    primary_committed: bool,
}

struct Visual {
    surface: wgpu::Surface<'static>,
    node: IDCompositionVisual,
}

// SAFETY: DirectComposition objects support calls from any thread. We
// transfer the whole tree with its window renderer; only the exclusive
// rendering owner changes the root and commits a transaction.
unsafe impl Send for Composition {}

impl Visual {
    fn new(
        device: &IDCompositionDevice,
        shared: &SharedGpuContext,
        config: &wgpu::SurfaceConfiguration,
    ) -> Option<Self> {
        // SAFETY: the device is live and wgpu retains its own reference to
        // this real IDCompositionVisual. The Win32 target is owned separately.
        let (node, surface) = unsafe {
            let node = device.CreateVisual().ok()?;
            let surface = shared
                .inner
                .instance
                .create_surface_unsafe(wgpu::SurfaceTargetUnsafe::CompositionVisual(node.as_raw()))
                .ok()?;
            (node, surface)
        };
        let caps = surface.get_capabilities(&shared.inner.adapter);
        (caps.formats.contains(&config.format)
            && caps.alpha_modes.contains(&config.alpha_mode)
            && caps.present_modes.contains(&config.present_mode)
            && caps.usages.contains(config.usage))
        .then_some(Self { surface, node })
    }
}

impl Composition {
    pub(crate) fn attach(
        shared: &SharedGpuContext,
        target: &WindowSurfaceTarget,
        ordinary: wgpu::Surface<'static>,
        config: &wgpu::SurfaceConfiguration,
        clear: Color,
    ) -> (wgpu::Surface<'static>, Option<Self>) {
        if target.native_animation
            && clear.alpha == 0
            && config.alpha_mode == wgpu::CompositeAlphaMode::PreMultiplied
            && matches!(
                config.format,
                wgpu::TextureFormat::Bgra8Unorm | wgpu::TextureFormat::Rgba8Unorm
            )
            && shared.inner.adapter.get_info().backend == wgpu::Backend::Dx12
            && let Some((surface, tree)) = Self::try_attach(shared, target, config)
        {
            return (surface, Some(tree));
        }
        (ordinary, None)
    }

    fn try_attach(
        shared: &SharedGpuContext,
        owner: &WindowSurfaceTarget,
        config: &wgpu::SurfaceConfiguration,
    ) -> Option<(wgpu::Surface<'static>, Self)> {
        let handle = owner.owner.window_handle().ok()?;
        let wgpu::rwh::RawWindowHandle::Win32(window) = handle.as_raw() else {
            return None;
        };
        // SAFETY: the renderer retains the HWND owner. Like wgpu's DX12
        // backend we use no Direct2D drawing device, and the bottom target
        // leaves child HWNDs in their ordinary stacking order.
        let (device, target) = unsafe {
            let device: IDCompositionDevice = DCompositionCreateDevice2(None).ok()?;
            let target = device
                .CreateTargetForHwnd(HWND(window.hwnd.get() as *mut _), false)
                .ok()?;
            (device, target)
        };
        let Visual { surface, node } = Visual::new(&device, shared, config)?;
        Some((
            surface,
            Self {
                target,
                primary: node,
                device,
                animated: None,
                primary_committed: false,
            },
        ))
    }

    pub(crate) fn animated_size(&self) -> Option<PhysicalSize> {
        let config = self.animated.as_ref()?.surface.get_configuration()?;
        Some(PhysicalSize::new(config.width, config.height))
    }

    pub(crate) fn active(&self) -> bool {
        self.animated.is_some()
    }

    fn detached(
        &self,
        shared: &SharedGpuContext,
        config: &wgpu::SurfaceConfiguration,
    ) -> Option<(Visual, wgpu::SurfaceTexture)> {
        let visual = Visual::new(&self.device, shared, config)?;
        configure_surface(&visual.surface, &shared.inner.device, config);
        let wgpu::CurrentSurfaceTexture::Success(frame) = visual.surface.get_current_texture()
        else {
            return None;
        };
        Some((visual, frame))
    }

    fn show(&mut self, visual: Visual, plan: &Plan) -> WinResult<bool> {
        let mut clock = 0;
        // SAFETY: the counter writes a valid i64. All COM objects belong
        // to this device and remain live through Commit. The three channels
        // share one QPC origin even when recording crosses a display tick.
        unsafe {
            QueryPerformanceCounter(&mut clock)?;
            let Some(segment) = plan.segment(Instant::now()) else {
                return Ok(false);
            };
            let channel = |index: usize| -> WinResult<IDCompositionAnimation> {
                let from = segment.from[index];
                let to = segment.to[index];
                let animation = self.device.CreateAnimation()?;
                animation.SetAbsoluteBeginTime(clock)?;
                if segment.delay > 0. {
                    animation.AddCubic(0., from, 0., 0., 0.)?;
                }
                animation.AddCubic(
                    segment.delay,
                    from,
                    (to - from) / segment.duration as f32,
                    0.,
                    0.,
                )?;
                animation.End(segment.delay + segment.duration, to)?;
                Ok(animation)
            };
            if segment.from[2] != segment.to[2] || segment.to[2] != 1. {
                let effect = self.device.CreateEffectGroup()?;
                effect.SetOpacity(&channel(2)?)?;
                visual.node.SetEffect(&effect)?;
            } else {
                visual
                    .node
                    .SetBitmapInterpolationMode(DCOMPOSITION_BITMAP_INTERPOLATION_MODE_LINEAR)?;
                visual.node.SetOffsetX(&channel(0)?)?;
                visual.node.SetOffsetY(&channel(1)?)?;
            }
            self.target.SetRoot(&visual.node)?;
            // Mark this dirty before Commit: even if Commit fails,
            // restore() must overwrite the pending root transaction.
            self.primary_committed = false;
            self.device.Commit()?;
        }
        self.animated = Some(visual);
        Ok(true)
    }

    fn restore(&mut self) -> WinResult<()> {
        if !self.primary_committed {
            // SAFETY: wgpu configured and presented the primary visual
            // before this call. SetRoot removes all previous animated state.
            unsafe {
                self.target.SetRoot(&self.primary)?;
                self.device.Commit()?;
            }
            self.animated = None;
            self.primary_committed = true;
        }
        Ok(())
    }
}

impl WgpuRenderer {
    fn composition(&mut self) -> Option<&mut Composition> {
        self.window_gpu.native.as_mut()?.composition.as_mut()
    }

    pub(in crate::renderer) fn render_with_native_animation(
        &mut self,
        list: &DisplayList,
        scale_factor: f64,
    ) -> Result<FrameOutcome, RendererError> {
        if self.composition().is_none()
            || !self.window_gpu.presentation.configured
            || self.scene_origin != incular_core::Offset::ZERO
        {
            return self.render_composited(list, scale_factor, None);
        }
        let scale = normalized_scale(scale_factor);
        let now = Instant::now();
        let scene = list
            .revision()
            .zip(list.slot_table())
            .map(|(revision, table)| (revision, scale, Some(table.revision())));
        if self.native_animation_delegated() {
            if !self.capture_requested
                && self.presented_scene == scene
                && scene.is_some()
                && list
                    .slot_table()
                    .is_some_and(|table| table.is_animating(now))
            {
                return Ok(FrameOutcome::Unchanged);
            }
            // At the endpoint, sample the exact portable resting scene and
            // release the extra swapchain. Capture and interruption follow
            // this same path; a naked source is never returned to callers.
            self.presented_scene = None;
        }
        if !self.capture_requested
            && let Some(plan) = Plan::new(list, scale, self.physical_size(), now)
            && let Some((visual, frame)) = self
                .window_gpu
                .native
                .as_ref()
                .and_then(|native| native.composition.as_ref())
                .and_then(|tree| tree.detached(&self.shared, &self.config))
        {
            self.release_opacity_sources(list.retired_opacity_sources());
            let submitted = self.render_composited(&plan.source, scale_factor, Some(frame));
            if let Some(outcome) = detached_frame(submitted)?
                && let Some(tree) = self.composition()
                && matches!(tree.show(visual, &plan), Ok(true))
            {
                self.presented_scene = scene;
                return Ok(outcome);
            }
            // A detached failed presentation has not changed the window.
            self.presented_scene = None;
        }
        let outcome = self.render_composited(list, scale_factor, None)?;
        if matches!(outcome, FrameOutcome::Presented(_))
            && let Some(tree) = self.composition()
            && tree.restore().is_err()
        {
            // If the tree cannot commit even the ordinary frame, drop the
            // target before configuring the stock HWND surface. Do not retry
            // delegation on a broken device.
            let native = self
                .window_gpu
                .native
                .as_mut()
                .expect("attached native surface");
            native.composition = None;
            native.surface = self.shared.create_surface(native.target.clone())?;
            self.refresh_surface_alpha_plan()?;
            let native = self.window_gpu.native.as_ref();
            configure_surface(
                &native.expect("replacement surface").surface,
                &self.device,
                &self.config,
            );
            self.window_gpu.presentation.surface_lost();
            return self.render_composited(list, scale_factor, None);
        }
        Ok(outcome)
    }
}
