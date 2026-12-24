//! A surface gives up a lost GPU device and goes on with the next one.
#![cfg(not(incular_d3d11))]

use std::sync::{
    Arc, Mutex,
    mpsc::{self, Receiver},
};
use std::time::Duration;

use incular_core::{Color, Offset, Rect, Size};
use incular_host::{Compositor, HostSurface, PresentOutcome};
use incular_platform::{PhysicalSize, WindowMetrics};
use incular_rendering::{Canvas, DisplayList, ImageSampling, Paint, PaintCommand};
use incular_runtime::Application;
use incular_wgpu::{GpuDevice, GpuTexture, GpuTextureSource, WgpuRenderer, external_texture};
use incular_widgets::Widget;

const SIZE: PhysicalSize = PhysicalSize::new(4, 4);

fn renderer() -> Option<WgpuRenderer> {
    match pollster::block_on(WgpuRenderer::new_headless()) {
        Ok(mut renderer) => {
            renderer.resize(SIZE);
            Some(renderer)
        }
        Err(error) if std::env::var_os("INCULAR_WGPU_REQUIRE_GPU").is_none() => {
            eprintln!("No renderer for GPU recovery: {error}");
            None
        }
        Err(error) => panic!("Required wgpu renderer unavailable: {error}"),
    }
}

fn bounds() -> Rect {
    Rect::from_origin_size(Offset::ZERO, Size::new(4., 4.))
}

fn filled(color: Color) -> DisplayList {
    let mut canvas = Canvas::default();
    canvas.draw_rect(bounds(), &Paint::new().color(color));
    canvas.finish()
}

fn settle_next(
    surface: &mut HostSurface,
    app: &mut Application,
    compositor: &mut Compositor,
    wakes: &Receiver<()>,
) -> PresentOutcome {
    loop {
        if let Some(completion) = compositor.take_completion() {
            return surface.settle(app, completion);
        }
        wakes
            .recv_timeout(Duration::from_secs(20))
            .expect("the compositor finished a frame");
    }
}

#[test]
fn a_surface_goes_on_with_the_renderer_of_a_new_device() {
    let Some(first) = renderer() else {
        return;
    };
    let mut app = Application::new(|_| Widget::box_(Size::new(4., 4.), Color::WHITE)).unwrap();
    let (woke, wakes) = mpsc::channel();
    let mut compositor = Compositor::new(move || {
        let _ = woke.send(());
    })
    .unwrap();
    let gpu = first.shared_context().gpu().clone();
    let mut surface = HostSurface::threaded(
        app.primary_window(),
        first,
        WindowMetrics::new(SIZE, 1.),
        &compositor,
    );
    let show = |surface: &mut HostSurface, app: &mut Application| {
        assert!(matches!(
            surface.present(app, filled(Color::WHITE)),
            PresentOutcome::Queued
        ));
    };
    show(&mut surface, &mut app);
    assert!(matches!(
        settle_next(&mut surface, &mut app, &mut compositor, &wakes),
        PresentOutcome::Presented { .. }
    ));

    gpu.lose();
    show(&mut surface, &mut app);
    show(&mut surface, &mut app);
    assert!(matches!(
        settle_next(&mut surface, &mut app, &mut compositor, &wakes),
        PresentOutcome::DeviceLost
    ));

    surface.detach();
    assert!(!surface.is_attached());
    assert!(surface.attached_renderer().is_none() && surface.idle_renderer().is_none());
    assert_eq!(surface.frames_in_flight(), 0);
    // Nothing is drawn, and nothing panics, while there is no renderer.
    assert!(matches!(
        surface.present(&mut app, filled(Color::WHITE)),
        PresentOutcome::DeviceLost
    ));
    let larger = PhysicalSize::new(6, 6);
    assert!(surface.resize(larger, 1.).metrics_changed);

    let mut second = renderer().expect("a second device");
    second.resize(larger);
    surface.attach(second);
    show(&mut surface, &mut app);
    // The other frame of the lost device may arrive first. It is not taken for
    // one of the new renderer.
    let outcome = loop {
        let outcome = settle_next(&mut surface, &mut app, &mut compositor, &wakes);
        if !matches!(outcome, PresentOutcome::Skipped) {
            break outcome;
        }
        assert_eq!(surface.frames_in_flight(), 1);
    };
    assert!(matches!(outcome, PresentOutcome::Presented { .. }));
    assert_eq!(surface.frames_in_flight(), 0);
}

/// A player that keeps its last texture, as most do.
#[derive(Clone, Default)]
struct Player(Arc<Mutex<PlayerState>>);

#[derive(Default)]
struct PlayerState {
    texture: Option<GpuTexture>,
    made: u32,
    released: u32,
}

impl GpuTextureSource for Player {
    fn texture(&self, gpu: &GpuDevice, _: PhysicalSize) -> Option<GpuTexture> {
        let mut state = self.0.lock().unwrap();
        if state.texture.is_none() {
            state.made += 1;
            state.texture = gpu
                .create_texture(&wgpu::TextureDescriptor {
                    label: None,
                    size: wgpu::Extent3d::default(),
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: wgpu::TextureDimension::D2,
                    format: wgpu::TextureFormat::Rgba8Unorm,
                    usage: wgpu::TextureUsages::COPY_DST,
                    view_formats: &[],
                })
                .ok();
        }
        state.texture.clone()
    }

    fn release(&self, gpu: &GpuDevice) {
        let mut state = self.0.lock().unwrap();
        if state
            .texture
            .as_ref()
            .is_some_and(|texture| texture.gpu() == gpu)
        {
            state.texture = None;
        }
        state.released += 1;
    }
}

/// Takes the device away as a driver does. Direct3D 12 then refuses to make
/// another one until nothing holds on to it, so this also checks that the
/// renderer, its context and the sources of its textures all let go.
#[test]
fn a_removed_device_is_let_go_of_everywhere() {
    let Some(mut first) = renderer() else {
        return;
    };
    let player = Player::default();
    let texture = external_texture(player.clone());
    let scene = || {
        let mut canvas = Canvas::default();
        canvas.external_texture(texture.latest(), bounds(), ImageSampling::Linear);
        canvas.finish()
    };
    first.render(&scene(), 1.).unwrap();
    {
        let shared = first.shared_context();
        remove(shared.gpu());
        assert!(shared.gpu().is_lost());
    }
    texture.advance();
    assert!(matches!(
        first.render(&scene(), 1.),
        Err(incular_wgpu::RendererError::DeviceLost)
    ));
    let software = first.shared_context().is_software();
    drop(first);
    {
        let state = player.0.lock().unwrap();
        assert_eq!((state.made, state.released), (1, 1));
        assert!(state.texture.is_none());
    }

    let mut second = renderer().expect("a device after the removal");
    assert_eq!(second.shared_context().is_software(), software);
    assert!(!second.shared_context().gpu().is_lost());
    let list = scene();
    assert!(
        list.commands()
            .iter()
            .any(|command| matches!(command, PaintCommand::ExternalTexture { .. }))
    );
    second.render(&list, 1.).unwrap();
    assert_eq!(player.0.lock().unwrap().made, 2);
}

fn remove(gpu: &GpuDevice) {
    #[cfg(windows)]
    {
        use windows::Win32::Graphics::Direct3D12::ID3D12Device5;
        use windows::core::Interface as _;

        // SAFETY: the device outlives the guard, and removing it is what a
        // driver may do at any time.
        if let Some(device) = unsafe { gpu.device().as_hal::<wgpu::hal::api::Dx12>() } {
            let device: ID3D12Device5 = device.raw_device().cast().expect("Windows 10 1809");
            unsafe { device.RemoveDevice() };
            return;
        }
    }
    gpu.lose();
}
