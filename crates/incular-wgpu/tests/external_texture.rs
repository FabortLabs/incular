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
    GpuDevice, GpuTexture, GpuTextureError, RendererError, TextureAlpha, WgpuRenderer, YuvColor,
    YuvLayout, YuvMatrix, YuvPlane, YuvRange, external_texture,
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

const LAYOUTS: [YuvLayout; 8] = [
    YuvLayout::Nv12,
    YuvLayout::Nv21,
    YuvLayout::P010,
    YuvLayout::I420,
    YuvLayout::I422,
    YuvLayout::I444,
    YuvLayout::Yuy2,
    YuvLayout::Uyvy,
];

/// The planes a producer of `layout` hands out for a picture whose 8-bit
/// samples `[y, u, v]` are given by position, with their strides. Rows end in
/// padding that must not show.
fn packed(
    layout: YuvLayout,
    (width, height): (u32, u32),
    sample: impl Fn(u32, u32) -> [u8; 3],
) -> Vec<(Vec<u8>, u32)> {
    // For each plane: how many pixels a group of samples covers, and which
    // sample of which pixel in the group each of its bytes is.
    type Group = ((u32, u32), &'static [(u32, usize)]);
    let groups: &[Group] = match layout {
        YuvLayout::Nv12 | YuvLayout::P010 => &[((1, 1), &[(0, 0)]), ((2, 2), &[(0, 1), (0, 2)])],
        YuvLayout::Nv21 => &[((1, 1), &[(0, 0)]), ((2, 2), &[(0, 2), (0, 1)])],
        YuvLayout::I420 => &[
            ((1, 1), &[(0, 0)]),
            ((2, 2), &[(0, 1)]),
            ((2, 2), &[(0, 2)]),
        ],
        YuvLayout::I422 => &[
            ((1, 1), &[(0, 0)]),
            ((2, 1), &[(0, 1)]),
            ((2, 1), &[(0, 2)]),
        ],
        YuvLayout::I444 => &[
            ((1, 1), &[(0, 0)]),
            ((1, 1), &[(0, 1)]),
            ((1, 1), &[(0, 2)]),
        ],
        YuvLayout::Yuy2 => &[((2, 1), &[(0, 0), (0, 1), (1, 0), (0, 2)])],
        YuvLayout::Uyvy => &[((2, 1), &[(0, 1), (0, 0), (0, 2), (1, 0)])],
        other => panic!("no such producer: {other:?}"),
    };
    groups
        .iter()
        .map(|&((across, down), bytes)| {
            let mut data = Vec::new();
            for y in (0..height).step_by(down as usize) {
                for x in (0..width).step_by(across as usize) {
                    for &(right, channel) in bytes {
                        let value = sample((x + right).min(width - 1), y)[channel];
                        if layout == YuvLayout::P010 {
                            data.extend((u16::from(value) << 8).to_le_bytes());
                        } else {
                            data.push(value);
                        }
                    }
                }
                data.extend([0xaa; 6]);
            }
            let rows = height.div_ceil(down);
            let stride = data.len() as u32 / rows;
            // Producers may leave the last padding out.
            data.truncate(data.len() - 6);
            (data, stride)
        })
        .collect()
}

fn write_packed(texture: &GpuTexture, planes: &[(Vec<u8>, u32)]) {
    let planes: Vec<_> = planes
        .iter()
        .map(|(data, stride)| YuvPlane {
            data,
            stride: *stride,
        })
        .collect();
    texture.write_yuv(&planes).unwrap();
}

/// `None` if the device has no 16-bit textures for the layout.
fn yuv_frame(
    gpu: &GpuDevice,
    layout: YuvLayout,
    (width, height): (u32, u32),
    sample: impl Fn(u32, u32) -> [u8; 3],
) -> Option<GpuTexture> {
    let texture = match gpu.create_yuv_texture(layout, PhysicalSize::new(width, height)) {
        Err(GpuTextureError::UnsupportedFormat(_)) if layout == YuvLayout::P010 => {
            eprintln!("Not tested: P010 on this device");
            return None;
        }
        texture => texture.unwrap(),
    };
    write_packed(&texture, &packed(layout, (width, height), sample));
    Some(texture)
}

/// Eight bits of YUV cannot hold every color exactly.
fn assert_yuv(actual: &[Pixel], expected: &[Pixel], what: &str) {
    assert_eq!(actual.len(), expected.len());
    for (index, (actual, expected)) in actual.iter().zip(expected).enumerate() {
        assert!(
            actual
                .iter()
                .zip(expected)
                .all(|(a, &b)| a.abs_diff(b) <= 3),
            "{what}, pixel {index}: {actual:?}, not {expected:?}"
        );
    }
}

#[test]
fn yuv_colors_are_those_of_their_standard() {
    let Some(mut renderer) = renderer() else {
        return;
    };
    let gpu = renderer.shared_context().gpu().clone();
    use YuvMatrix::*;
    use YuvRange::*;
    // Red, green and blue as each standard writes them.
    let table = [
        (
            Bt601,
            Limited,
            [[81, 90, 240], [145, 54, 34], [41, 240, 110]],
        ),
        (Bt601, Full, [[76, 85, 255], [150, 44, 21], [29, 255, 107]]),
        (
            Bt709,
            Limited,
            [[63, 102, 240], [173, 42, 26], [32, 240, 118]],
        ),
        (Bt709, Full, [[54, 99, 255], [182, 30, 12], [18, 255, 116]]),
        (
            Bt2020,
            Limited,
            [[74, 97, 240], [164, 47, 25], [29, 240, 119]],
        ),
    ];
    for layout in [YuvLayout::Nv12, YuvLayout::P010] {
        for (matrix, range, [red, green, blue]) in table {
            let (black, white) = match range {
                Limited => (16, 235),
                Full => (0, 255),
            };
            for (sample, expected) in [
                (red, RED),
                (green, GREEN),
                (blue, BLUE),
                ([white, 128, 128], WHITE),
                ([black, 128, 128], [0, 0, 0, 255]),
            ] {
                let Some(texture) = yuv_frame(&gpu, layout, (2, 2), |_, _| sample) else {
                    continue;
                };
                let color = YuvColor::new(matrix, range);
                let texture = fixed(texture.with_yuv_color(color));
                let shown = row(&mut renderer, &texture, 3, ImageSampling::Linear);
                assert_yuv(&shown, &[expected; 3], &format!("{layout:?} {color:?}"));
            }
        }
    }
    // HD video needs no word about its colors.
    let plain = yuv_frame(&gpu, YuvLayout::I420, (2, 2), |_, _| table[2].2[0]).unwrap();
    let shown = row(&mut renderer, &fixed(plain), 1, ImageSampling::Linear);
    assert_yuv(&shown, &[RED], "default");
}

#[test]
fn every_yuv_layout_shows_each_sample_in_its_place() {
    let Some(mut renderer) = renderer() else {
        return;
    };
    let gpu = renderer.shared_context().gpu().clone();
    // An odd size, whose last color samples cover half as many pixels.
    let (width, height) = (5, 5);
    let pixel = |x: u32, y: u32| match (x / 2, y / 2) {
        (0, 0) => ([63, 102, 240], RED),
        (1, 0) => ([173, 42, 26], GREEN),
        (0, 1) => ([32, 240, 118], BLUE),
        // Only the luma differs within a pair.
        _ if x.is_multiple_of(2) => ([235, 128, 128], WHITE),
        _ => ([16, 128, 128], [0, 0, 0, 255]),
    };
    let expected: Vec<Pixel> = (0..height)
        .flat_map(|y| (0..width).map(move |x| pixel(x, y).1))
        .collect();
    for layout in LAYOUTS {
        let Some(texture) = yuv_frame(&gpu, layout, (width, height), |x, y| pixel(x, y).0) else {
            continue;
        };
        assert_eq!(texture.yuv_layout(), Some(layout));
        assert_eq!(texture.size(), PhysicalSize::new(width, height));
        let show = |renderer: &mut WgpuRenderer, texture: GpuTexture, (width, height)| {
            let list = list(
                fixed(texture).latest(),
                rect(0., 0., width as f32, height as f32),
                ImageSampling::Nearest,
            );
            capture(renderer, list, (width, height), 1.).unwrap()
        };
        let shown = show(&mut renderer, texture.clone(), (width, height));
        assert_yuv(&shown, &expected, &format!("{layout:?}"));
        let cropped = texture.cropped(2, 1, 3, 2).unwrap();
        let shown = show(&mut renderer, cropped, (3, 2));
        let inside = [&expected[7..10], &expected[12..15]].concat();
        assert_yuv(&shown, &inside, &format!("{layout:?} cropped"));
    }
}

#[test]
fn yuv_frames_are_filtered_clipped_and_composed_like_rgb_ones() {
    let Some(mut renderer) = renderer() else {
        return;
    };
    let gpu = renderer.shared_context().gpu().clone();
    // Full-range grays are the same numbers in both.
    let grays = [0, 200, 90, 255, 30, 140, 180, 60];
    let yuv = yuv_frame(&gpu, YuvLayout::Nv12, (4, 2), |x, y| {
        [grays[(y * 4 + x) as usize], 128, 128]
    })
    .unwrap()
    .with_yuv_color(YuvColor::new(YuvMatrix::Bt601, YuvRange::Full));
    let rgb = filled(&gpu, 4, &grays.map(|gray| [gray, gray, gray, 255]));
    let filter = Arc::new(ColorFilter::blend(
        incular_core::Color::rgba(0, 0, 255, 128),
        BlendMode::SrcOver,
    ));
    let scene = |texture: &GpuTexture, sampling| {
        let draw = PaintCommand::ExternalTexture {
            frame: fixed(texture.clone()).latest(),
            destination: rect(0., 0., 8., 5.),
            sampling,
        };
        let mut list = DisplayList::new();
        list.push(PaintCommand::PushClip {
            rect: rect(1., 1., 11., 7.),
        });
        list.push(PaintCommand::PushImageOpacity { alpha: 0.5 });
        list.push(PaintCommand::PushTransform {
            transform: Transform::translation(Offset::new(6., 0.)).then(Transform::rotation(0.5)),
        });
        list.push(draw.clone());
        list.push(PaintCommand::PopTransform);
        list.push(PaintCommand::PopEffect);
        list.push(PaintCommand::PushImageColorFilter {
            filter: Arc::clone(&filter),
        });
        list.push(draw);
        list.push(PaintCommand::PopEffect);
        list.push(PaintCommand::PopClip);
        list
    };
    let cropped = |texture: &GpuTexture| texture.clone().cropped(1, 0, 2, 2).unwrap();
    for sampling in [
        ImageSampling::Nearest,
        ImageSampling::Linear,
        ImageSampling::MatrixCubic,
    ] {
        for (yuv, rgb) in [(yuv.clone(), rgb.clone()), (cropped(&yuv), cropped(&rgb))] {
            let expected = capture(&mut renderer, scene(&rgb, sampling), (12, 9), 1.5).unwrap();
            let actual = capture(&mut renderer, scene(&yuv, sampling), (12, 9), 1.5).unwrap();
            assert!(expected.iter().any(|pixel| *pixel != CLEAR));
            for (index, (&actual, expected)) in actual.iter().zip(expected).enumerate() {
                // Half transparent, a step of the picture is two of these.
                assert!(
                    actual.iter().zip(expected).all(|(a, b)| a.abs_diff(b) <= 2),
                    "{sampling:?}, {index}: {actual:?} {expected:?}"
                );
            }
        }
    }
}

#[test]
fn a_yuv_texture_is_written_again_and_held() {
    let Some(mut renderer) = renderer() else {
        return;
    };
    let gpu = renderer.shared_context().gpu().clone();
    for layout in LAYOUTS {
        let Some(frame) = yuv_frame(&gpu, layout, (4, 2), |_, _| [63, 102, 240]) else {
            continue;
        };
        let texture = fixed(frame.clone());
        let what = format!("{layout:?}");
        let shown = row(&mut renderer, &texture, 2, ImageSampling::Linear);
        assert_yuv(&shown, &[RED; 2], &what);
        let held = texture.latest().hold();
        let show_held = |renderer: &mut WgpuRenderer| {
            let list = list(held.clone(), rect(0., 0., 2., 1.), ImageSampling::Linear);
            capture(renderer, list, (2, 1), 1.).unwrap()
        };
        assert_yuv(&show_held(&mut renderer), &[RED; 2], &what);
        write_packed(&frame, &packed(layout, (4, 2), |_, _| [173, 42, 26]));
        texture.advance();
        let shown = row(&mut renderer, &texture, 2, ImageSampling::Linear);
        assert_yuv(&shown, &[GREEN; 2], &what);
        assert_yuv(&show_held(&mut renderer), &[RED; 2], &what);
    }
}

#[test]
fn a_yuv_texture_of_the_producer_shows_and_is_held() {
    let Some(mut renderer) = renderer() else {
        return;
    };
    let gpu = renderer.shared_context().gpu().clone();
    // One texture for each plane.
    let plane = |size, format, bytes: &[u8]| {
        let texture = gpu.device().create_texture(&wgpu::TextureDescriptor {
            usage: wgpu::TextureUsages::TEXTURE_BINDING
                | wgpu::TextureUsages::COPY_SRC
                | wgpu::TextureUsages::COPY_DST,
            ..descriptor(size, size, format)
        });
        let row = bytes.len() as u32 / size;
        gpu.queue().write_texture(
            texture.as_image_copy(),
            bytes,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(row),
                rows_per_image: None,
            },
            texture.size(),
        );
        texture
    };
    let luma = plane(2, wgpu::TextureFormat::R8Unorm, &[63; 4]);
    let chroma = plane(1, wgpu::TextureFormat::Rg8Unorm, &[102, 240]);
    let size = PhysicalSize::new(2, 2);
    let planes = vec![luma.clone(), chroma.clone()];
    let imported = gpu.import_yuv_planes(YuvLayout::Nv12, size, planes);
    let shown = row(
        &mut renderer,
        &fixed(imported.unwrap()),
        2,
        ImageSampling::Linear,
    );
    assert_yuv(&shown, &[RED; 2], "planes");
    let refused = |layout, size, planes| gpu.import_yuv_planes(layout, size, planes).unwrap_err();
    assert_eq!(
        refused(YuvLayout::Nv12, size, vec![luma.clone()]),
        GpuTextureError::InvalidPlanes
    );
    assert_eq!(
        refused(
            YuvLayout::Nv12,
            PhysicalSize::new(4, 4),
            vec![luma.clone(), chroma.clone()]
        ),
        GpuTextureError::InvalidPlanes
    );
    assert!(matches!(
        refused(YuvLayout::Nv12, size, vec![chroma, luma]),
        GpuTextureError::UnsupportedFormat(_)
    ));

    // One texture with both.
    let features = gpu.device().features();
    if !features.contains(wgpu::Features::TEXTURE_FORMAT_NV12) {
        eprintln!("Not tested: NV12 textures on this device");
        return;
    }
    let native = gpu
        .create_texture(&descriptor(4, 2, wgpu::TextureFormat::NV12))
        .unwrap();
    assert_eq!(native.yuv_layout(), Some(YuvLayout::Nv12));
    let fill = |y: u8, [u, v]: [u8; 2]| {
        for (aspect, bytes, width, height) in [
            (wgpu::TextureAspect::Plane0, vec![y; 8], 4, 2),
            (wgpu::TextureAspect::Plane1, vec![u, v, u, v], 2, 1),
        ] {
            gpu.queue().write_texture(
                wgpu::TexelCopyTextureInfo {
                    aspect,
                    ..native.texture().as_image_copy()
                },
                &bytes,
                wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(4),
                    rows_per_image: None,
                },
                wgpu::Extent3d {
                    width,
                    height,
                    depth_or_array_layers: 1,
                },
            );
        }
    };
    fill(63, [102, 240]);
    let texture = fixed(native.clone());
    let shown = row(&mut renderer, &texture, 2, ImageSampling::Linear);
    assert_yuv(&shown, &[RED; 2], "NV12");
    let held = texture.latest().hold();
    let show_held = |renderer: &mut WgpuRenderer| {
        let list = list(held.clone(), rect(0., 0., 2., 1.), ImageSampling::Linear);
        capture(renderer, list, (2, 1), 1.).unwrap()
    };
    assert_yuv(&show_held(&mut renderer), &[RED; 2], "held NV12");
    fill(173, [42, 26]);
    texture.advance();
    let shown = row(&mut renderer, &texture, 2, ImageSampling::Linear);
    assert_yuv(&shown, &[GREEN; 2], "NV12");
    assert_yuv(&show_held(&mut renderer), &[RED; 2], "held NV12");
}

#[test]
fn unusable_yuv_frames_are_refused() {
    let Some(renderer) = renderer() else {
        return;
    };
    let gpu = renderer.shared_context().gpu().clone();
    let size = PhysicalSize::new(4, 4);
    for size in [PhysicalSize::new(0, 4), PhysicalSize::new(4, u32::MAX)] {
        assert_eq!(
            gpu.create_yuv_texture(YuvLayout::Nv12, size),
            Err(GpuTextureError::UnsupportedShape)
        );
    }
    let texture = gpu.create_yuv_texture(YuvLayout::Nv12, size).unwrap();
    let bytes = [0; 64];
    let plane = |length, stride| YuvPlane {
        data: &bytes[..length],
        stride,
    };
    // The last row may end early, no other.
    assert_eq!(texture.write_yuv(&[plane(28, 8), plane(12, 8)]), Ok(()));
    for planes in [
        vec![plane(28, 8)],
        vec![plane(28, 8), plane(12, 8), plane(12, 8)],
        vec![plane(27, 8), plane(12, 8)],
        vec![plane(28, 8), plane(11, 8)],
        vec![plane(28, 3), plane(12, 8)],
        vec![plane(28, 8), plane(12, 0)],
        vec![plane(28, u32::MAX), plane(12, 8)],
    ] {
        assert_eq!(
            texture.write_yuv(&planes),
            Err(GpuTextureError::InvalidPlanes)
        );
    }
    let rgb = filled(&gpu, 1, &[RED]);
    assert_eq!(
        rgb.write_yuv(&[plane(4, 4)]),
        Err(GpuTextureError::InvalidPlanes)
    );
}

#[test]
fn new_frames_of_a_kept_texture_allocate_like_a_still_image() {
    let Some(mut renderer) = renderer() else {
        return;
    };
    renderer.resize(PhysicalSize::new(4, 4));
    let gpu = renderer.shared_context().gpu().clone();
    let rgb = fixed(filled(&gpu, 1, &[RED]));
    let yuv = fixed(yuv_frame(&gpu, YuvLayout::Nv12, (2, 2), |_, _| [63, 102, 240]).unwrap());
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
    for texture in [rgb, yuv] {
        let moving = measure(&|| {
            texture.advance();
            window_list(texture.latest())
        });
        // The driver's own bookkeeping may add one now and then, but a new
        // frame has to cost nothing in each of the 16.
        assert!(moving < still + 16, "{moving} against {still}");
    }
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
        views: Vec<ID3D11RenderTargetView>,
        handle: OwnedHandle,
        query: ID3D11Query,
    }

    impl Producer {
        /// Filled through views of `planes`, one for each plane of `format`.
        fn new(format: DXGI_FORMAT, planes: &[DXGI_FORMAT]) -> windows::core::Result<Self> {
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
                let mut views = Vec::new();
                for &format in planes {
                    let desc = D3D11_RENDER_TARGET_VIEW_DESC {
                        Format: format,
                        ViewDimension: D3D11_RTV_DIMENSION_TEXTURE2D,
                        ..Default::default()
                    };
                    let mut view = None;
                    device.CreateRenderTargetView(&texture, Some(&desc), Some(&mut view))?;
                    views.push(view.unwrap());
                }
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
                    views,
                    handle: OwnedHandle::from_raw_handle(handle.0),
                    query: query.unwrap(),
                })
            }
        }

        /// Fills the texture and waits until the GPU is done.
        fn fill(&self, color: [f32; 4]) {
            self.fill_planes(&[color]);
        }

        fn fill_planes(&self, values: &[[f32; 4]]) {
            // SAFETY: objects of one device, used on this thread only.
            unsafe {
                for (view, value) in self.views.iter().zip(values) {
                    self.context.ClearRenderTargetView(view, value);
                }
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
        let producer = Producer::new(DXGI_FORMAT_B8G8R8A8_UNORM, &[DXGI_FORMAT_B8G8R8A8_UNORM])
            .expect("a D3D11 producer");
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
    fn a_shared_nv12_texture_shows_without_a_copy() {
        let Some(mut renderer) = renderer() else {
            return;
        };
        let gpu = renderer.shared_context().gpu().clone();
        let features = gpu.device().features();
        if gpu.device().adapter_info().backend != wgpu::Backend::Dx12
            || !features.contains(wgpu::Features::TEXTURE_FORMAT_NV12)
        {
            eprintln!("Not tested: this device opens no shared NV12 textures");
            return;
        }
        let planes = [DXGI_FORMAT_R8_UNORM, DXGI_FORMAT_R8G8_UNORM];
        let producer = match Producer::new(DXGI_FORMAT_NV12, &planes) {
            Ok(producer) => producer,
            Err(error) => {
                eprintln!("Not tested: Direct3D 11 shares no NV12 texture: {error}");
                return;
            }
        };
        let fill = |[y, u, v]: [u8; 3]| {
            let [y, u, v] = [y, u, v].map(|sample| f32::from(sample) / 255.);
            producer.fill_planes(&[[y, 0., 0., 0.], [u, v, 0., 0.]]);
        };
        fill([63, 102, 240]);
        let opened = gpu
            .open_shared_texture(producer.handle.as_handle())
            .expect("the same GPU opens the handle");
        assert_eq!(opened.yuv_layout(), Some(YuvLayout::Nv12));
        let texture = fixed(opened);
        let shown = row(&mut renderer, &texture, 3, ImageSampling::Linear);
        assert_yuv(&shown, &[RED; 3], "shared");
        fill([173, 42, 26]);
        texture.advance();
        let shown = row(&mut renderer, &texture, 3, ImageSampling::Linear);
        assert_yuv(&shown, &[GREEN; 3], "shared");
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
        let float = Producer::new(DXGI_FORMAT_R16G16B16A16_FLOAT, &[]).expect("a D3D11 producer");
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
    use objc2_core_foundation::{CFArray, CFDictionary, CFNumber, CFRetained, CFString, CFType};
    use objc2_io_surface::{
        IOSurfaceLockOptions, IOSurfaceRef, kIOSurfaceBytesPerElement, kIOSurfaceHeight,
        kIOSurfacePixelFormat, kIOSurfacePlaneBytesPerElement, kIOSurfacePlaneHeight,
        kIOSurfacePlaneInfo, kIOSurfacePlaneWidth, kIOSurfaceWidth,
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

    /// Four by two pixels in planes of `[width, height, bytes per texel]`, as
    /// a camera gives them.
    fn planar_surface(format: &[u8; 4], planes: &[[i32; 3]]) -> CFRetained<IOSurfaceRef> {
        // SAFETY: as in `surface`.
        unsafe {
            let planes: Vec<_> = planes
                .iter()
                .map(|plane| {
                    let values = plane.map(CFNumber::new_i32);
                    CFDictionary::<CFString, CFNumber>::from_slices(
                        &[
                            kIOSurfacePlaneWidth,
                            kIOSurfacePlaneHeight,
                            kIOSurfacePlaneBytesPerElement,
                        ],
                        &values.each_ref().map(|value| &**value),
                    )
                })
                .collect();
            let planes = CFArray::from_retained_objects(&planes);
            let [width, height, format] =
                [4, 2, i32::from_be_bytes(*format)].map(CFNumber::new_i32);
            let properties = CFDictionary::<CFString, CFType>::from_slices(
                &[
                    kIOSurfaceWidth,
                    kIOSurfaceHeight,
                    kIOSurfacePixelFormat,
                    kIOSurfacePlaneInfo,
                ],
                &[&**width, &**height, &**format, planes.as_opaque()],
            );
            IOSurfaceRef::new(properties.as_opaque()).expect("an IOSurface")
        }
    }

    /// Repeats what `planes` gives for each plane in its rows.
    fn fill_planes(surface: &IOSurfaceRef, planes: &[&[u8]]) {
        // SAFETY: the surface is locked for writing, and the rows lie within
        // the planes it describes.
        unsafe {
            let options = IOSurfaceLockOptions::empty();
            assert_eq!(surface.lock(options, std::ptr::null_mut()), 0);
            for (plane, samples) in planes.iter().enumerate() {
                let start = surface.base_address_of_plane(plane).cast::<u8>().as_ptr();
                let row = surface.width_of_plane(plane) * surface.bytes_per_element_of_plane(plane);
                for y in 0..surface.height_of_plane(plane) {
                    let start = start.add(y * surface.bytes_per_row_of_plane(plane));
                    let bytes = std::slice::from_raw_parts_mut(start, row);
                    for (byte, sample) in bytes.iter_mut().zip(samples.iter().cycle()) {
                        *byte = *sample;
                    }
                }
            }
            assert_eq!(surface.unlock(options, std::ptr::null_mut()), 0);
        }
    }

    #[test]
    fn a_yuv_io_surface_shows_without_a_copy() {
        let Some(mut renderer) = renderer() else {
            return;
        };
        let gpu = renderer.shared_context().gpu().clone();
        type Case<'a> = (&'a [u8; 4], &'a [[i32; 3]], [&'a [&'a [u8]]; 2]);
        // Red and then green in BT.709, in the range each format has.
        let cases: [Case<'_>; 4] = [
            (
                b"420v",
                &[[4, 2, 1], [2, 1, 2]],
                [&[&[63], &[102, 240]], &[&[173], &[42, 26]]],
            ),
            (
                b"420f",
                &[[4, 2, 1], [2, 1, 2]],
                [&[&[54], &[99, 255]], &[&[182], &[30, 12]]],
            ),
            (
                b"x420",
                &[[4, 2, 2], [2, 1, 4]],
                [
                    &[&[0, 63], &[0, 102, 0, 240]],
                    &[&[0, 173], &[0, 42, 0, 26]],
                ],
            ),
            (
                b"y420",
                &[[4, 2, 1], [2, 1, 1], [2, 1, 1]],
                [&[&[63], &[102], &[240]], &[&[173], &[42], &[26]]],
            ),
        ];
        for (format, planes, [red, green]) in cases {
            let surface = planar_surface(format, planes);
            fill_planes(&surface, red);
            let opened = match gpu.open_io_surface(&surface) {
                Err(GpuTextureError::UnsupportedFormat(_)) if format == b"x420" => {
                    eprintln!("Not tested: 10-bit surfaces on this device");
                    continue;
                }
                opened => opened.expect("Metal opens it"),
            };
            assert_eq!(opened.size(), PhysicalSize::new(4, 2));
            let texture = fixed(opened);
            let what = format.escape_ascii().to_string();
            let shown = row(&mut renderer, &texture, 3, ImageSampling::Linear);
            assert_yuv(&shown, &[RED; 3], &what);
            fill_planes(&surface, green);
            texture.advance();
            let shown = row(&mut renderer, &texture, 3, ImageSampling::Linear);
            assert_yuv(&shown, &[GREEN; 3], &what);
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
    use incular_wgpu::{DmaBuf, DmaBufPlane};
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

    /// Enough bytes per row for the alignment any driver asks for.
    const STRIDE: u32 = 4 * WIDTH;

    /// Planes of these heights below each other.
    fn buffer(fd: OwnedFd, format: &[u8; 4], heights: &[u32]) -> DmaBuf {
        let mut offset = 0;
        let planes = heights
            .iter()
            .map(|height| {
                let plane = DmaBufPlane {
                    fd: fd.try_clone().unwrap(),
                    stride: STRIDE,
                    offset,
                };
                offset += STRIDE * height;
                plane
            })
            .collect();
        DmaBuf {
            width: WIDTH,
            height: HEIGHT,
            format: u32::from_le_bytes(*format),
            modifier: LINEAR,
            planes,
        }
    }

    /// Ordinary memory exported as a dma-buf by the `udmabuf` driver.
    fn exported(mut bytes: Vec<u8>) -> io::Result<OwnedFd> {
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
            // The driver takes whole pages.
            bytes.resize(bytes.len().next_multiple_of(1 << 16), 0);
            memory.set_len(bytes.len() as u64)?;
            memory.write_all_at(&bytes, 0)?;
            check(libc::fcntl(
                memory.as_raw_fd(),
                libc::F_ADD_SEALS,
                libc::F_SEAL_SHRINK,
            ))?;
            let create = Create {
                memfd: memory.as_raw_fd() as u32,
                flags: 0,
                offset: 0,
                size: bytes.len() as u64,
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
            let memory = match exported(texel.repeat((WIDTH * HEIGHT) as usize)) {
                Ok(memory) => memory,
                Err(error) => {
                    eprintln!("Not tested: no dma-buf to open: {error}");
                    return;
                }
            };
            let opened = gpu
                .open_dma_buf(buffer(memory, format, &[HEIGHT]))
                .expect("it opens");
            let texture = fixed(opened);
            assert_eq!(
                row(&mut renderer, &texture, 3, ImageSampling::Linear),
                [expected; 3]
            );
        }
    }

    #[test]
    fn yuv_dma_bufs_show_without_a_copy() {
        let Some(mut renderer) = renderer() else {
            return;
        };
        let gpu = renderer.shared_context().gpu().clone();
        if !gpu.supports_dma_bufs() {
            eprintln!("Not tested: this driver opens no dma-bufs");
            return;
        }
        let half = HEIGHT / 2;
        // Red in BT.709; for each plane its rows and what repeats in them.
        type Rows<'a> = &'a [(u32, &'a [u8])];
        let formats: [(&[u8; 4], Rows<'_>); 6] = [
            (b"NV12", &[(HEIGHT, &[63]), (half, &[102, 240])]),
            (b"NV21", &[(HEIGHT, &[63]), (half, &[240, 102])]),
            (b"YU12", &[(HEIGHT, &[63]), (half, &[102]), (half, &[240])]),
            (b"YV12", &[(HEIGHT, &[63]), (half, &[240]), (half, &[102])]),
            (b"YUYV", &[(HEIGHT, &[63, 102, 63, 240])]),
            (b"UYVY", &[(HEIGHT, &[102, 63, 240, 63])]),
        ];
        for (format, planes) in formats {
            let bytes = planes
                .iter()
                .flat_map(|(height, samples)| {
                    samples.repeat((STRIDE * height) as usize / samples.len())
                })
                .collect();
            let memory = match exported(bytes) {
                Ok(memory) => memory,
                Err(error) => {
                    eprintln!("Not tested: no dma-buf to open: {error}");
                    return;
                }
            };
            let heights: Vec<_> = planes.iter().map(|(height, _)| *height).collect();
            let opened = gpu
                .open_dma_buf(buffer(memory, format, &heights))
                .expect("it opens");
            let shown = row(&mut renderer, &fixed(opened), 3, ImageSampling::Linear);
            assert_yuv(&shown, &[RED; 3], &format.escape_ascii().to_string());
        }
    }

    #[test]
    fn unusable_dma_bufs_are_refused() {
        let Some(renderer) = renderer() else {
            return;
        };
        let gpu = renderer.shared_context().gpu().clone();
        let not_one = || OwnedFd::from(File::open("/dev/null").unwrap());
        let refused = |format, heights: &[u32]| {
            gpu.open_dma_buf(buffer(not_one(), format, heights))
                .unwrap_err()
        };
        if gpu.supports_dma_bufs() {
            assert!(matches!(
                refused(b"RG16", &[HEIGHT]),
                GpuTextureError::UnsupportedFormat(_)
            ));
            for (format, heights) in [(b"NV12", vec![HEIGHT]), (b"AR24", vec![HEIGHT; 2])] {
                assert_eq!(refused(format, &heights), GpuTextureError::InvalidPlanes);
            }
            for (format, heights) in [(b"AR24", vec![HEIGHT]), (b"NV12", vec![HEIGHT; 2])] {
                assert!(matches!(
                    refused(format, &heights),
                    GpuTextureError::Rejected(_)
                ));
            }
            // `DRM_FORMAT_MOD_INVALID`, a layout no driver can know.
            let unknown = gpu.open_dma_buf(DmaBuf {
                modifier: 0x00ff_ffff_ffff_ffff,
                ..buffer(not_one(), b"AR24", &[HEIGHT])
            });
            let error = unknown.unwrap_err().to_string();
            assert!(error.contains("memory layout"), "{error}");
        } else {
            assert_eq!(
                refused(b"AR24", &[HEIGHT]),
                GpuTextureError::SharedHandlesUnsupported
            );
        }
    }
}
