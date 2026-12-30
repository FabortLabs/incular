//! A 1080p NV12 frame from CPU memory to a finished window frame: handed to
//! the renderer as it is, against converted to RGBA on the CPU first, which
//! is what a renderer without YUV textures needs.
use criterion::{Criterion, criterion_group, criterion_main};
use incular_core::{Offset, Rect, Size};
use incular_platform::PhysicalSize;
use incular_rendering::{Canvas, ExternalTexture, ImageSampling};
use incular_wgpu::{
    GpuDevice, GpuTexture, TextureAlpha, WgpuRenderer, YuvLayout, YuvPlane, external_texture,
};

const WIDTH: usize = 1920;
const HEIGHT: usize = 1080;

fn fixed(texture: GpuTexture) -> ExternalTexture {
    external_texture(move |_: &GpuDevice, _| Some(texture.clone()))
}

/// Announces new contents, draws them and waits until the GPU is done.
fn show(renderer: &mut WgpuRenderer, gpu: &GpuDevice, texture: &ExternalTexture) {
    texture.advance();
    let bounds = Rect::from_origin_size(Offset::ZERO, Size::new(960., 540.));
    let mut canvas = Canvas::default();
    canvas.external_texture(texture.latest(), bounds, ImageSampling::Linear);
    renderer.render(&canvas.finish(), 1.).expect("a frame");
    gpu.device()
        .poll(wgpu::PollType::wait_indefinitely())
        .expect("the frame finishes");
}

/// BT.709 with limited range, in fixed point.
fn convert(luma: &[u8], chroma: &[u8], rgba: &mut [u8]) {
    for (y, row) in rgba
        .as_chunks_mut::<{ 4 * WIDTH }>()
        .0
        .iter_mut()
        .enumerate()
    {
        let luma = &luma[y * WIDTH..][..WIDTH];
        let chroma = &chroma[y / 2 * WIDTH..][..WIDTH];
        for (x, pixel) in row.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            let y = 298 * (i32::from(luma[x]) - 16) + 128;
            let u = i32::from(chroma[x & !1]) - 128;
            let v = i32::from(chroma[x | 1]) - 128;
            let byte = |value: i32| (value >> 8).clamp(0, 255) as u8;
            *pixel = [
                byte(y + 459 * v),
                byte(y - 55 * u - 136 * v),
                byte(y + 541 * u),
                255,
            ];
        }
    }
}

fn bench(c: &mut Criterion) {
    let mut renderer = match pollster::block_on(WgpuRenderer::new_headless()) {
        Ok(renderer) => renderer,
        Err(error) => {
            eprintln!("skipped: {error}");
            return;
        }
    };
    renderer.resize(PhysicalSize::new(960, 540));
    let gpu = renderer.shared_context().gpu().clone();
    let luma: Vec<u8> = (0..WIDTH * HEIGHT).map(|i| (i % 220) as u8 + 16).collect();
    let chroma: Vec<u8> = (0..WIDTH * HEIGHT / 2).map(|i| (i % 200) as u8).collect();

    let mut group = c.benchmark_group("yuv_frames_1080p");
    group.sample_size(20);
    let size = PhysicalSize::new(WIDTH as u32, HEIGHT as u32);
    let frame = gpu
        .create_yuv_texture(YuvLayout::Nv12, size)
        .expect("a texture");
    let texture = fixed(frame.clone());
    let plane = |data| YuvPlane {
        data,
        stride: WIDTH as u32,
    };
    group.bench_function("nv12_planes", |b| {
        b.iter(|| {
            frame
                .write_yuv(&[plane(&luma), plane(&chroma)])
                .expect("it fits");
            show(&mut renderer, &gpu, &texture);
        });
    });

    let frame = gpu
        .create_texture(&wgpu::TextureDescriptor {
            label: None,
            size: wgpu::Extent3d {
                width: size.width,
                height: size.height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        })
        .expect("a texture")
        .with_alpha(TextureAlpha::Opaque);
    let texture = fixed(frame.clone());
    let mut rgba = vec![0; 4 * WIDTH * HEIGHT];
    group.bench_function("cpu_rgba", |b| {
        b.iter(|| {
            convert(&luma, &chroma, &mut rgba);
            gpu.queue().write_texture(
                frame.texture().as_image_copy(),
                &rgba,
                wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(4 * WIDTH as u32),
                    rows_per_image: None,
                },
                frame.texture().size(),
            );
            show(&mut renderer, &gpu, &texture);
        });
    });
    group.finish();
}

criterion_group!(benches, bench);
criterion_main!(benches);
