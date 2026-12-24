//! Textures an application keeps on the renderer's device, on actual WGPU
//! output (Flutter's external textures).
#![cfg(all(not(target_arch = "wasm32"), not(incular_d3d11)))]

use std::sync::{
    Arc, Mutex,
    atomic::{AtomicU32, Ordering::Relaxed},
};

use incular_core::{Offset, Rect, Size, Transform};
use incular_image::ImageHandle;
use incular_platform::PhysicalSize;
use incular_rendering::{
    BlendMode, Canvas, ColorFilter, DisplayList, ExternalTexture, ExternalTextureBackend,
    ExternalTextureFrame, FilterQuality, ImageSampling, LayerTree, PaintCommand,
};
use incular_wgpu::{
    GpuDevice, GpuTexture, GpuTextureError, RendererError, TextureAlpha, WgpuRenderer,
    external_texture,
};

type Pixel = [u8; 4];
const RED: Pixel = [255, 0, 0, 255];
const GREEN: Pixel = [0, 255, 0, 255];
const BLUE: Pixel = [0, 0, 255, 255];
const WHITE: Pixel = [255; 4];
const CLEAR: Pixel = [0; 4];

fn renderer() -> Option<WgpuRenderer> {
    match pollster::block_on(WgpuRenderer::new_headless()) {
        Ok(renderer) => Some(renderer),
        Err(error) if std::env::var_os("INCULAR_WGPU_REQUIRE_GPU").is_none() => {
            eprintln!("No renderer for external texture readback: {error}");
            None
        }
        Err(error) => panic!("Required wgpu renderer unavailable: {error}"),
    }
}

fn descriptor(
    width: u32,
    height: u32,
    format: wgpu::TextureFormat,
) -> wgpu::TextureDescriptor<'static> {
    wgpu::TextureDescriptor {
        label: Some("test producer"),
        size: wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    }
}

fn write(texture: &GpuTexture, texels: &[Pixel]) {
    let size = texture.texture().size();
    texture.gpu().queue().write_texture(
        texture.texture().as_image_copy(),
        texels.as_flattened(),
        wgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(4 * size.width),
            rows_per_image: None,
        },
        size,
    );
}

fn filled(gpu: &GpuDevice, width: u32, texels: &[Pixel]) -> GpuTexture {
    let height = texels.len() as u32 / width;
    let texture = gpu
        .create_texture(&descriptor(width, height, wgpu::TextureFormat::Rgba8Unorm))
        .unwrap();
    write(&texture, texels);
    texture
}

/// A source that always hands out `texture`.
fn fixed(texture: GpuTexture) -> ExternalTexture {
    external_texture(move |_: &GpuDevice, _| Some(texture.clone()))
}

fn rect(x: f32, y: f32, width: f32, height: f32) -> Rect {
    Rect::from_origin_size(Offset::new(x, y), Size::new(width, height))
}

fn list(frame: ExternalTextureFrame, destination: Rect, sampling: ImageSampling) -> DisplayList {
    let mut canvas = Canvas::default();
    canvas.external_texture(frame, destination, sampling);
    canvas.finish()
}

fn capture(
    renderer: &mut WgpuRenderer,
    list: DisplayList,
    (width, height): (u32, u32),
    scale: f32,
) -> Result<Vec<Pixel>, String> {
    let bounds = rect(0., 0., width as f32, height as f32);
    let mut tree = LayerTree::new();
    let root = tree.create_transform(Transform::IDENTITY);
    let picture = tree.create_picture(list, bounds);
    tree.set_children(root, vec![picture]);
    tree.set_root(root);
    let scene = tree
        .record_offset_layer_for_image(root, bounds, f64::from(scale))
        .unwrap();
    let frame = renderer.capture_layer_image(&scene)?;
    Ok(frame.rgba8.as_chunks::<4>().0.to_vec())
}

/// `texture` over a row of `width` pixels.
fn row(
    renderer: &mut WgpuRenderer,
    texture: &ExternalTexture,
    width: u32,
    sampling: ImageSampling,
) -> Vec<Pixel> {
    let list = list(texture.latest(), rect(0., 0., width as f32, 1.), sampling);
    capture(renderer, list, (width, 1), 1.).unwrap()
}

fn close(actual: Pixel, expected: Pixel) -> bool {
    actual
        .iter()
        .zip(expected)
        .all(|(&a, b)| a.abs_diff(b) <= 1)
}

#[test]
fn a_texture_is_drawn_upright_with_the_requested_filter() {
    let Some(mut renderer) = renderer() else {
        return;
    };
    let gpu = renderer.shared_context().gpu().clone();
    let texture = fixed(filled(&gpu, 2, &[RED, GREEN, BLUE, WHITE]));
    let upright = list(
        texture.latest(),
        rect(1., 0., 2., 2.),
        FilterQuality::None.sampling(),
    );
    assert_eq!(
        capture(&mut renderer, upright, (4, 2), 1.).unwrap(),
        [CLEAR, RED, GREEN, CLEAR, CLEAR, BLUE, WHITE, CLEAR]
    );

    // Every quality gives what it gives for the same image from the CPU.
    let texels = [RED, BLUE, WHITE, GREEN];
    let image = ImageHandle::from_rgba8(4, 1, texels.concat()).unwrap();
    let texture = fixed(filled(&gpu, 4, &texels));
    for quality in [FilterQuality::None, FilterQuality::Low, FilterQuality::High] {
        let mut canvas = Canvas::default();
        canvas.image_with_sampling(
            image.clone(),
            rect(0., 0., 4., 1.),
            rect(0., 0., 11., 1.),
            quality.sampling(),
        );
        let expected = capture(&mut renderer, canvas.finish(), (11, 1), 1.).unwrap();
        let actual = row(&mut renderer, &texture, 11, quality.sampling());
        assert_eq!(actual, expected, "{quality:?}");
    }
    // Medium has no mip levels to use.
    assert_eq!(
        row(
            &mut renderer,
            &texture,
            11,
            FilterQuality::Medium.sampling()
        ),
        row(&mut renderer, &texture, 11, FilterQuality::Low.sampling()),
    );
}

#[test]
fn alpha_is_read_as_the_texture_says() {
    let Some(mut renderer) = renderer() else {
        return;
    };
    let gpu = renderer.shared_context().gpu().clone();
    let texture = filled(&gpu, 1, &[[128, 64, 0, 128]]);
    // Readback is straight.
    for (alpha, expected) in [
        (TextureAlpha::Premultiplied, [255, 128, 0, 128]),
        (TextureAlpha::Straight, [128, 64, 0, 128]),
        (TextureAlpha::Opaque, [128, 64, 0, 255]),
    ] {
        let texture = fixed(texture.clone().with_alpha(alpha));
        for sampling in [
            ImageSampling::Nearest,
            ImageSampling::Linear,
            ImageSampling::MatrixCubic,
        ] {
            let pixels = row(&mut renderer, &texture, 3, sampling);
            assert!(
                pixels.iter().all(|&pixel| close(pixel, expected)),
                "{alpha:?} {sampling:?}: {pixels:?}"
            );
        }
    }
    // Transparent premultiplied texels do not darken their neighbours.
    let edge = fixed(filled(&gpu, 2, &[WHITE, CLEAR]));
    for pixel in row(&mut renderer, &edge, 8, ImageSampling::Linear) {
        assert!(pixel[3] == 0 || pixel[0] >= 250, "{pixel:?}");
    }
}

#[test]
fn formats_show_their_encoded_colors() {
    let Some(mut renderer) = renderer() else {
        return;
    };
    let gpu = renderer.shared_context().gpu().clone();
    for (format, texel) in [
        (wgpu::TextureFormat::Rgba8UnormSrgb, [200, 100, 50, 255]),
        (wgpu::TextureFormat::Bgra8Unorm, [50, 100, 200, 255]),
        (wgpu::TextureFormat::Bgra8UnormSrgb, [50, 100, 200, 255]),
    ] {
        let texture = gpu.create_texture(&descriptor(1, 1, format)).unwrap();
        write(&texture, &[texel]);
        assert_eq!(
            row(&mut renderer, &fixed(texture), 1, ImageSampling::Linear),
            [[200, 100, 50, 255]],
            "{format:?}"
        );
    }
}

#[test]
fn a_crop_keeps_the_texels_around_it_out() {
    let Some(mut renderer) = renderer() else {
        return;
    };
    let gpu = renderer.shared_context().gpu().clone();
    let texture = filled(&gpu, 4, &[RED, GREEN, GREEN, WHITE]);
    let cropped = fixed(texture.clone().cropped(1, 0, 2, 1).unwrap());
    for sampling in [
        ImageSampling::Nearest,
        ImageSampling::Linear,
        ImageSampling::MatrixCubic,
    ] {
        assert_eq!(
            row(&mut renderer, &cropped, 9, sampling),
            [GREEN; 9],
            "{sampling:?}"
        );
    }
    for (x, y, width, height) in [
        (0, 0, 0, 1),
        (3, 0, 2, 1),
        (0, 1, 1, 1),
        (u32::MAX, 0, 2, 1),
    ] {
        assert_eq!(
            texture.clone().cropped(x, y, width, height),
            Err(GpuTextureError::InvalidCrop)
        );
    }
}

#[test]
fn transforms_clips_opacity_and_filters_apply_as_to_images() {
    let Some(mut renderer) = renderer() else {
        return;
    };
    let gpu = renderer.shared_context().gpu().clone();
    let texels = [RED, GREEN, BLUE, WHITE];
    let texture = fixed(filled(&gpu, 2, &texels));
    let image = ImageHandle::from_rgba8(2, 2, texels.concat()).unwrap();
    let external = PaintCommand::ExternalTexture {
        frame: texture.latest(),
        destination: rect(0., 0., 6., 6.),
        sampling: ImageSampling::Linear,
    };
    let cpu = PaintCommand::Image {
        image,
        source: rect(0., 0., 2., 2.),
        destination: rect(0., 0., 6., 6.),
        sampling: ImageSampling::Linear,
        is_anti_alias: false,
        opacity: 1.,
    };
    let filter = ColorFilter::blend(
        incular_core::Color::rgba(0, 0, 255, 128),
        BlendMode::SrcOver,
    );
    let scene = |draw: &PaintCommand| {
        let mut list = DisplayList::new();
        list.push(PaintCommand::PushClip {
            rect: rect(1., 1., 9., 5.),
        });
        list.push(PaintCommand::PushImageOpacity { alpha: 0.5 });
        list.push(PaintCommand::PushTransform {
            transform: Transform::translation(Offset::new(6., 0.)).then(Transform::rotation(0.5)),
        });
        list.push(draw.clone());
        list.push(PaintCommand::PopTransform);
        list.push(PaintCommand::PopEffect);
        list.push(PaintCommand::PushImageColorFilter {
            filter: Arc::new(filter),
        });
        list.push(draw.clone());
        list.push(PaintCommand::PopEffect);
        list.push(PaintCommand::PopClip);
        list
    };
    let expected = capture(&mut renderer, scene(&cpu), (12, 8), 1.5).unwrap();
    let actual = capture(&mut renderer, scene(&external), (12, 8), 1.5).unwrap();
    assert!(expected.iter().any(|pixel| *pixel != CLEAR));
    for (index, (&actual, expected)) in actual.iter().zip(expected).enumerate() {
        assert!(close(actual, expected), "{index}: {actual:?} {expected:?}");
    }
}

#[test]
fn the_source_is_asked_for_new_frames_and_new_sizes_only() {
    let Some(mut renderer) = renderer() else {
        return;
    };
    let gpu = renderer.shared_context().gpu().clone();
    let asked = Arc::new(Mutex::new(Vec::new()));
    let sizes = Arc::clone(&asked);
    let current = Arc::new(Mutex::new(filled(&gpu, 1, &[RED])));
    let handed_out = Arc::clone(&current);
    let texture = external_texture(move |_: &GpuDevice, size| {
        sizes.lock().unwrap().push(size);
        Some(handed_out.lock().unwrap().clone())
    });
    assert!(!texture.has_frame());
    assert_eq!(
        row(&mut renderer, &texture, 3, ImageSampling::Linear),
        [RED; 3]
    );
    assert!(texture.has_frame());
    assert_eq!(
        row(&mut renderer, &texture, 3, ImageSampling::Linear),
        [RED; 3]
    );
    assert_eq!(*asked.lock().unwrap(), [PhysicalSize::new(3, 1)]);

    // The same texture, written again on the renderer's queue.
    write(&current.lock().unwrap(), &[GREEN]);
    texture.advance();
    assert_eq!(
        row(&mut renderer, &texture, 3, ImageSampling::Linear),
        [GREEN; 3]
    );
    // Another texture.
    *current.lock().unwrap() = filled(&gpu, 2, &[BLUE, BLUE]);
    texture.advance();
    assert_eq!(
        row(&mut renderer, &texture, 3, ImageSampling::Linear),
        [BLUE; 3]
    );
    assert_eq!(asked.lock().unwrap().len(), 3);

    // Device pixels, whatever turned or scaled the picture.
    let mut turned = DisplayList::new();
    turned.push(PaintCommand::PushTransform {
        transform: Transform::translation(Offset::new(8., 0.))
            .then(Transform::rotation(std::f64::consts::FRAC_PI_2 as _)),
    });
    turned.push(PaintCommand::ExternalTexture {
        frame: texture.latest(),
        destination: rect(0., 0., 4., 2.),
        sampling: ImageSampling::Linear,
    });
    turned.push(PaintCommand::PopTransform);
    capture(&mut renderer, turned, (8, 8), 2.).unwrap();
    assert_eq!(asked.lock().unwrap()[3..], [PhysicalSize::new(8, 4)]);
}

#[test]
fn a_held_frame_survives_later_writes() {
    let Some(mut renderer) = renderer() else {
        return;
    };
    let gpu = renderer.shared_context().gpu().clone();
    // The format whose copy needs another one's view, and a crop to keep.
    let gpu_texture = gpu
        .create_texture(&descriptor(2, 1, wgpu::TextureFormat::Rgba8UnormSrgb))
        .unwrap();
    write(&gpu_texture, &[WHITE, RED]);
    let texture = fixed(gpu_texture.clone().cropped(1, 0, 1, 1).unwrap());
    let show = |renderer: &mut WgpuRenderer, frame: &ExternalTextureFrame| {
        let list = list(frame.clone(), rect(0., 0., 2., 1.), ImageSampling::Linear);
        capture(renderer, list, (2, 1), 1.).unwrap()
    };
    let live = texture.latest();
    assert_eq!(show(&mut renderer, &live), [RED; 2]);
    let held = live.hold();
    assert!(!held.has_frame());
    assert_eq!(show(&mut renderer, &held), [RED; 2]);
    assert!(held.has_frame());
    write(&gpu_texture, &[WHITE, BLUE]);
    texture.advance();
    assert_eq!(show(&mut renderer, &held), [RED; 2]);
    assert_eq!(show(&mut renderer, &held.hold()), [RED; 2]);
    assert_eq!(show(&mut renderer, &texture.latest()), [BLUE; 2]);
    // With nothing drawn before, holding takes the newest frame.
    let fresh = fixed(gpu_texture.clone());
    let held = fresh.latest().hold();
    let shown = show(&mut renderer, &held);
    write(&gpu_texture, &[RED, RED]);
    assert_eq!(show(&mut renderer, &held), shown);
}

fn window_list(frame: ExternalTextureFrame) -> DisplayList {
    list(frame, rect(0., 0., 4., 4.), ImageSampling::Linear)
}

#[test]
fn a_texture_of_another_device_is_a_typed_error() {
    let (Some(mut renderer), Some(other)) = (renderer(), renderer()) else {
        return;
    };
    let other_gpu = other.shared_context().gpu().clone();
    assert_ne!(renderer.shared_context().gpu(), &other_gpu);
    let foreign = fixed(filled(&other_gpu, 1, &[RED]));
    renderer.resize(PhysicalSize::new(4, 4));
    let error = renderer
        .render(&window_list(foreign.latest()), 1.)
        .expect_err("a texture of a live other device");
    assert!(
        matches!(
            error,
            RendererError::ExternalTexture(GpuTextureError::OtherDevice)
        ),
        "{error}"
    );

    struct Foreign;
    impl ExternalTextureBackend for Foreign {
        fn has_frame(&self) -> bool {
            false
        }
        fn hold(self: Arc<Self>) -> Arc<dyn ExternalTextureBackend> {
            self
        }
    }
    let unknown = ExternalTexture::new(Arc::new(Foreign));
    assert!(matches!(
        renderer.render(&window_list(unknown.latest()), 1.),
        Err(RendererError::ExternalTexture(
            GpuTextureError::UnknownBackend
        ))
    ));

    // Neither stops the renderer.
    let own = fixed(filled(renderer.shared_context().gpu(), 1, &[GREEN]));
    assert_eq!(row(&mut renderer, &own, 1, ImageSampling::Linear), [GREEN]);
}

#[test]
fn a_lost_device_draws_nothing_and_the_next_one_asks_again() {
    let Some(mut first) = renderer() else {
        return;
    };
    // Makes a texture for whatever device asks, as a player would.
    let made = Arc::new(AtomicU32::new(0));
    let count = Arc::clone(&made);
    let player = external_texture(move |gpu: &GpuDevice, _| {
        count.fetch_add(1, Relaxed);
        Some(filled(gpu, 1, &[RED]))
    });
    let gpu = first.shared_context().gpu().clone();
    let stale_texture = filled(&gpu, 1, &[BLUE]);
    let stale = fixed(stale_texture.clone());
    assert_eq!(row(&mut first, &player, 1, ImageSampling::Linear), [RED]);
    assert_eq!(row(&mut first, &stale, 1, ImageSampling::Linear), [BLUE]);
    let held = player.latest().hold();
    let held_list = || list(held.clone(), rect(0., 0., 1., 1.), ImageSampling::Linear);
    assert_eq!(capture(&mut first, held_list(), (1, 1), 1.).unwrap(), [RED]);

    gpu.device().destroy();
    let _ = gpu.device().poll(wgpu::PollType::Poll);
    assert!(gpu.is_lost());
    assert!(!player.has_frame() && !held.has_frame());
    player.advance();
    assert_eq!(
        gpu.create_texture(&descriptor(1, 1, wgpu::TextureFormat::Rgba8Unorm)),
        Err(GpuTextureError::DeviceLost)
    );
    // The renderer reports the loss as an error, and does not ask the source.
    first.resize(PhysicalSize::new(4, 4));
    assert!(matches!(
        first.render(&window_list(player.latest()), 1.),
        Err(RendererError::DeviceLost)
    ));
    assert_eq!(made.load(Relaxed), 1);
    drop(first);

    let mut second = renderer().expect("a second device");
    assert_eq!(row(&mut second, &player, 1, ImageSampling::Linear), [RED]);
    assert_eq!(made.load(Relaxed), 2);
    // The held frame went with its device; it holds the next one shown.
    assert_eq!(
        capture(&mut second, held_list(), (1, 1), 1.).unwrap(),
        [RED]
    );
    // A source that has not noticed shows nothing instead of failing.
    assert_eq!(row(&mut second, &stale, 1, ImageSampling::Linear), [CLEAR]);
}

#[test]
fn dropping_the_renderer_retires_its_device() {
    let Some(renderer) = renderer() else {
        return;
    };
    let gpu = renderer.shared_context().gpu().clone();
    assert!(!gpu.is_lost());
    drop(renderer);
    assert!(gpu.is_lost());
}

#[test]
fn unusable_textures_are_refused_with_the_reason() {
    let Some(renderer) = renderer() else {
        return;
    };
    let gpu = renderer.shared_context().gpu().clone();
    let good = descriptor(4, 4, wgpu::TextureFormat::Rgba8Unorm);
    assert!(matches!(
        gpu.create_texture(&descriptor(4, 4, wgpu::TextureFormat::Rgba16Float)),
        Err(GpuTextureError::UnsupportedFormat(name)) if name == "Rgba16Float"
    ));
    let layered = wgpu::TextureDescriptor {
        size: wgpu::Extent3d {
            depth_or_array_layers: 2,
            ..good.size
        },
        ..good.clone()
    };
    assert_eq!(
        gpu.create_texture(&layered),
        Err(GpuTextureError::UnsupportedShape)
    );
    let raw = gpu.device().create_texture(&wgpu::TextureDescriptor {
        usage: wgpu::TextureUsages::TEXTURE_BINDING,
        ..good.clone()
    });
    assert_eq!(
        gpu.import_texture(raw),
        Err(GpuTextureError::MissingUsage(wgpu::TextureUsages::COPY_SRC))
    );
    // An sRGB texture that allows no other view.
    let raw = gpu.device().create_texture(&wgpu::TextureDescriptor {
        format: wgpu::TextureFormat::Rgba8UnormSrgb,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_SRC,
        ..good.clone()
    });
    assert!(matches!(
        gpu.import_texture(raw),
        Err(GpuTextureError::Rejected(_))
    ));
    assert!(matches!(
        gpu.create_texture(&descriptor(0, 4, wgpu::TextureFormat::Rgba8Unorm)),
        Err(GpuTextureError::Rejected(_))
    ));
}

#[test]
fn new_frames_of_a_kept_texture_allocate_like_a_still_image() {
    let Some(mut renderer) = renderer() else {
        return;
    };
    renderer.resize(PhysicalSize::new(4, 4));
    let gpu = renderer.shared_context().gpu().clone();
    let gpu_texture = filled(&gpu, 1, &[RED]);
    let texture = fixed(gpu_texture);
    let image = ImageHandle::from_rgba8(1, 1, RED.to_vec()).unwrap();
    let mut measure = |scene: &dyn Fn() -> DisplayList| {
        // Lists are recorded outside the count.
        let scenes: Vec<_> = (0..64).map(|_| scene()).collect();
        let (warmup, scenes) = scenes.split_at(16);
        for list in warmup {
            renderer.render(list, 1.).unwrap();
        }
        // A buffer that grows once in a while is not a cost of every frame.
        scenes
            .chunks(16)
            .map(|scenes| {
                incular_tests::alloc::allocations_during(|| {
                    for list in scenes {
                        renderer.render(list, 1.).unwrap();
                    }
                })
            })
            .min()
            .unwrap()
    };
    let still = measure(&|| {
        let mut canvas = Canvas::default();
        canvas.image_with_sampling(
            image.clone(),
            rect(0., 0., 1., 1.),
            rect(0., 0., 4., 4.),
            ImageSampling::Linear,
        );
        canvas.finish()
    });
    let moving = measure(&|| {
        texture.advance();
        window_list(texture.latest())
    });
    assert!(moving <= still, "{moving} against {still}");
}

/// A texture another Direct3D 11 device draws, as a video decoder has it.
#[cfg(windows)]
mod shared_handles {
    use super::*;
    use std::os::windows::io::{AsHandle, FromRawHandle, OwnedHandle};
    use windows::{
        Win32::{
            Foundation::HMODULE,
            Graphics::{Direct3D::*, Direct3D11::*, Dxgi::Common::*, Dxgi::*},
        },
        core::{Interface, PCWSTR},
    };

    struct Producer {
        context: ID3D11DeviceContext,
        view: ID3D11RenderTargetView,
        handle: OwnedHandle,
        query: ID3D11Query,
    }

    impl Producer {
        fn new(format: DXGI_FORMAT) -> windows::core::Result<Self> {
            let (mut device, mut context) = (None, None);
            // SAFETY: owned outputs, initialized descriptions, and objects of
            // the one device throughout. The handle is owned once.
            unsafe {
                D3D11CreateDevice(
                    None,
                    D3D_DRIVER_TYPE_HARDWARE,
                    HMODULE::default(),
                    D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                    Some(&[D3D_FEATURE_LEVEL_11_1, D3D_FEATURE_LEVEL_11_0]),
                    D3D11_SDK_VERSION,
                    Some(&mut device),
                    None,
                    Some(&mut context),
                )?;
                let (device, context) = (device.unwrap(), context.unwrap());
                let desc = D3D11_TEXTURE2D_DESC {
                    Width: 4,
                    Height: 2,
                    MipLevels: 1,
                    ArraySize: 1,
                    Format: format,
                    SampleDesc: DXGI_SAMPLE_DESC {
                        Count: 1,
                        Quality: 0,
                    },
                    Usage: D3D11_USAGE_DEFAULT,
                    BindFlags: (D3D11_BIND_SHADER_RESOURCE.0 | D3D11_BIND_RENDER_TARGET.0) as u32,
                    CPUAccessFlags: 0,
                    MiscFlags: (D3D11_RESOURCE_MISC_SHARED.0
                        | D3D11_RESOURCE_MISC_SHARED_NTHANDLE.0)
                        as u32,
                };
                let mut texture = None;
                device.CreateTexture2D(&desc, None, Some(&mut texture))?;
                let texture = texture.unwrap();
                let mut view = None;
                device.CreateRenderTargetView(&texture, None, Some(&mut view))?;
                let handle = texture.cast::<IDXGIResource1>()?.CreateSharedHandle(
                    None,
                    (DXGI_SHARED_RESOURCE_READ | DXGI_SHARED_RESOURCE_WRITE).0,
                    PCWSTR::null(),
                )?;
                let mut query = None;
                device.CreateQuery(
                    &D3D11_QUERY_DESC {
                        Query: D3D11_QUERY_EVENT,
                        MiscFlags: 0,
                    },
                    Some(&mut query),
                )?;
                Ok(Self {
                    context,
                    view: view.unwrap(),
                    handle: OwnedHandle::from_raw_handle(handle.0),
                    query: query.unwrap(),
                })
            }
        }

        /// Fills the texture and waits until the GPU is done.
        fn fill(&self, color: [f32; 4]) {
            // SAFETY: objects of one device, used on this thread only.
            unsafe {
                self.context.ClearRenderTargetView(&self.view, &color);
                self.context.End(&self.query);
                self.context.Flush();
                let mut done = windows::core::BOOL(0);
                while !done.as_bool() {
                    self.context
                        .GetData(
                            &self.query,
                            Some((&raw mut done).cast()),
                            size_of_val(&done) as u32,
                            0,
                        )
                        .unwrap();
                    std::thread::yield_now();
                }
            }
        }
    }

    #[test]
    fn a_shared_direct3d_texture_shows_without_a_copy() {
        let Some(mut renderer) = renderer() else {
            return;
        };
        let gpu = renderer.shared_context().gpu().clone();
        let producer = Producer::new(DXGI_FORMAT_B8G8R8A8_UNORM).expect("a D3D11 producer");
        if gpu.device().adapter_info().backend != wgpu::Backend::Dx12 {
            assert_eq!(
                gpu.open_shared_texture(producer.handle.as_handle()),
                Err(GpuTextureError::SharedHandlesUnsupported)
            );
            return;
        }
        producer.fill([1., 0., 0., 1.]);
        let opened = gpu
            .open_shared_texture(producer.handle.as_handle())
            .expect("the same GPU opens the handle");
        assert_eq!(opened.size(), PhysicalSize::new(4, 2));
        let texture = fixed(opened);
        assert_eq!(
            row(&mut renderer, &texture, 3, ImageSampling::Linear),
            [RED; 3]
        );
        let held = texture.latest().hold();
        let held_list = || list(held.clone(), rect(0., 0., 1., 1.), ImageSampling::Linear);
        assert_eq!(
            capture(&mut renderer, held_list(), (1, 1), 1.).unwrap(),
            [RED]
        );
        // Later frames arrive in the same memory.
        for (color, expected) in [([0., 1., 0., 1.], GREEN), ([0., 0., 1., 1.], BLUE)] {
            producer.fill(color);
            texture.advance();
            assert_eq!(
                row(&mut renderer, &texture, 3, ImageSampling::Linear),
                [expected; 3]
            );
        }
        assert_eq!(
            capture(&mut renderer, held_list(), (1, 1), 1.).unwrap(),
            [RED]
        );
    }

    #[test]
    fn unusable_shared_handles_are_refused() {
        let Some(renderer) = renderer() else {
            return;
        };
        let gpu = renderer.shared_context().gpu().clone();
        if gpu.device().adapter_info().backend != wgpu::Backend::Dx12 {
            return;
        }
        let float = Producer::new(DXGI_FORMAT_R16G16B16A16_FLOAT).expect("a D3D11 producer");
        assert!(matches!(
            gpu.open_shared_texture(float.handle.as_handle()),
            Err(GpuTextureError::UnsupportedFormat(_))
        ));
        let file = std::fs::File::open(std::env::current_exe().unwrap()).unwrap();
        assert!(matches!(
            gpu.open_shared_texture(file.as_handle()),
            Err(GpuTextureError::Rejected(_))
        ));
    }
}

/// Memory an Apple framework hands out, as a video decoder does.
#[cfg(target_os = "macos")]
mod io_surfaces {
    use super::*;
    use objc2_core_foundation::{CFDictionary, CFNumber, CFRetained, CFString};
    use objc2_io_surface::{
        IOSurfaceLockOptions, IOSurfaceRef, kIOSurfaceBytesPerElement, kIOSurfaceHeight,
        kIOSurfacePixelFormat, kIOSurfaceWidth,
    };

    fn surface(format: &[u8; 4]) -> CFRetained<IOSurfaceRef> {
        // SAFETY: constants of the framework, and values of the types the
        // keys ask for.
        unsafe {
            let values = [4, 2, 4, i32::from_be_bytes(*format)].map(CFNumber::new_i32);
            let properties = CFDictionary::<CFString, CFNumber>::from_slices(
                &[
                    kIOSurfaceWidth,
                    kIOSurfaceHeight,
                    kIOSurfaceBytesPerElement,
                    kIOSurfacePixelFormat,
                ],
                &values.each_ref().map(|value| &**value),
            );
            IOSurfaceRef::new(properties.as_opaque()).expect("an IOSurface")
        }
    }

    fn fill(surface: &IOSurfaceRef, texel: Pixel) {
        // SAFETY: the surface is locked for writing, and the rows lie within
        // its allocation.
        unsafe {
            let options = IOSurfaceLockOptions::empty();
            assert_eq!(surface.lock(options, std::ptr::null_mut()), 0);
            let start = surface.base_address().cast::<u8>().as_ptr();
            for y in 0..surface.height() {
                let row = start.add(y * surface.bytes_per_row()).cast::<Pixel>();
                std::slice::from_raw_parts_mut(row, surface.width()).fill(texel);
            }
            assert_eq!(surface.unlock(options, std::ptr::null_mut()), 0);
        }
    }

    #[test]
    fn an_io_surface_shows_without_a_copy() {
        let Some(mut renderer) = renderer() else {
            return;
        };
        let gpu = renderer.shared_context().gpu().clone();
        for (format, red, blue) in [(b"BGRA", BLUE, RED), (b"RGBA", RED, BLUE)] {
            let surface = surface(format);
            fill(&surface, red);
            let opened = gpu.open_io_surface(&surface).expect("Metal opens it");
            assert_eq!(opened.size(), PhysicalSize::new(4, 2));
            let texture = fixed(opened);
            let shown =
                |renderer: &mut WgpuRenderer| row(renderer, &texture, 3, ImageSampling::Linear);
            assert_eq!(shown(&mut renderer), [RED; 3]);
            fill(&surface, blue);
            texture.advance();
            assert_eq!(shown(&mut renderer), [BLUE; 3]);
        }
        assert!(matches!(
            gpu.open_io_surface(&surface(b"L565")),
            Err(GpuTextureError::UnsupportedFormat(_))
        ));
    }
}

/// Memory another Linux process or device exports.
#[cfg(target_os = "linux")]
mod dma_bufs {
    use super::*;
    use incular_wgpu::DmaBuf;
    use std::{
        fs::File,
        io,
        os::{
            fd::{AsRawFd, FromRawFd, OwnedFd},
            unix::fs::FileExt,
        },
    };

    const WIDTH: u32 = 64;
    const HEIGHT: u32 = 16;
    const LINEAR: u64 = 0;

    fn buffer(fd: OwnedFd, format: &[u8; 4]) -> DmaBuf {
        DmaBuf {
            fd,
            width: WIDTH,
            height: HEIGHT,
            format: u32::from_le_bytes(*format),
            modifier: LINEAR,
            stride: 4 * WIDTH,
            offset: 0,
        }
    }

    /// Ordinary memory exported as a dma-buf by the `udmabuf` driver.
    fn exported(texel: Pixel) -> io::Result<OwnedFd> {
        #[repr(C)]
        struct Create {
            memfd: u32,
            flags: u32,
            offset: u64,
            size: u64,
        }
        /// `_IOW('u', 0x42, struct udmabuf_create)`
        const UDMABUF_CREATE: u32 = 0x4018_7542;

        fn check(result: i32) -> io::Result<i32> {
            (result >= 0)
                .then_some(result)
                .ok_or_else(io::Error::last_os_error)
        }

        let driver = File::options()
            .read(true)
            .write(true)
            .open("/dev/udmabuf")?;
        // SAFETY: the name is terminated, every descriptor is open, and the
        // argument has the layout the driver reads.
        unsafe {
            let memory = check(libc::memfd_create(
                c"incular test".as_ptr(),
                libc::MFD_ALLOW_SEALING,
            ))?;
            let memory = File::from_raw_fd(memory);
            let texels = texel.repeat((WIDTH * HEIGHT) as usize);
            memory.set_len(texels.len() as u64)?;
            memory.write_all_at(&texels, 0)?;
            check(libc::fcntl(
                memory.as_raw_fd(),
                libc::F_ADD_SEALS,
                libc::F_SEAL_SHRINK,
            ))?;
            let create = Create {
                memfd: memory.as_raw_fd() as u32,
                flags: 0,
                offset: 0,
                size: texels.len() as u64,
            };
            let fd = check(libc::ioctl(
                driver.as_raw_fd(),
                UDMABUF_CREATE as _,
                &raw const create,
            ))?;
            Ok(OwnedFd::from_raw_fd(fd))
        }
    }

    #[test]
    fn a_dma_buf_shows_without_a_copy() {
        let Some(mut renderer) = renderer() else {
            return;
        };
        let gpu = renderer.shared_context().gpu().clone();
        if !gpu.supports_dma_bufs() {
            eprintln!("Not tested: this driver opens no dma-bufs");
            return;
        }
        // Premultiplied red at half alpha, in the byte order of each format.
        for (format, texel, expected) in [
            (b"AR24", [0, 0, 128, 128], [128, 0, 0, 128]),
            (b"AB24", [128, 0, 0, 128], [128, 0, 0, 128]),
            (b"XB24", [255, 0, 0, 0], RED),
        ] {
            let memory = match exported(texel) {
                Ok(memory) => memory,
                Err(error) => {
                    eprintln!("Not tested: no dma-buf to open: {error}");
                    return;
                }
            };
            let opened = gpu.open_dma_buf(buffer(memory, format)).expect("it opens");
            let texture = fixed(opened);
            assert_eq!(
                row(&mut renderer, &texture, 3, ImageSampling::Linear),
                [expected; 3]
            );
        }
    }

    #[test]
    fn unusable_dma_bufs_are_refused() {
        let Some(renderer) = renderer() else {
            return;
        };
        let gpu = renderer.shared_context().gpu().clone();
        let not_one = || OwnedFd::from(File::open("/dev/null").unwrap());
        let refused = |format| gpu.open_dma_buf(buffer(not_one(), format)).unwrap_err();
        if gpu.supports_dma_bufs() {
            assert!(matches!(
                refused(b"NV12"),
                GpuTextureError::UnsupportedFormat(_)
            ));
            assert!(matches!(refused(b"AR24"), GpuTextureError::Rejected(_)));
        } else {
            assert_eq!(refused(b"AR24"), GpuTextureError::SharedHandlesUnsupported);
        }
    }
}
