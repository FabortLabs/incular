//! External textures of the native Direct3D 11 renderer, on its output.

use std::os::windows::io::{AsHandle, FromRawHandle, OwnedHandle};
use std::sync::{Arc, Mutex};

use incular_core::{Offset, Rect, Size, Transform};
use incular_rendering::{Canvas, ExternalTexture, ExternalTextureFrame, ImageSampling, LayerTree};
use windows::Win32::Graphics::Dxgi::{
    DXGI_SHARED_RESOURCE_READ, DXGI_SHARED_RESOURCE_WRITE, IDXGIResource1,
};
use windows::core::PCWSTR;

use super::*;
use crate::{
    GpuDevice, GpuTexture, TextureAlpha, WgpuRenderer, YuvLayout, YuvPlane, external_texture,
};
use incular_platform::PhysicalSize;

type Pixel = [u8; 4];
const RED: Pixel = [255, 0, 0, 255];
const GREEN: Pixel = [0, 255, 0, 255];
const BLUE: Pixel = [0, 0, 255, 255];

fn renderer() -> WgpuRenderer {
    pollster::block_on(WgpuRenderer::new_headless()).expect("a Direct3D 11 device or WARP")
}

fn desc(format: DXGI_FORMAT) -> D3D11_TEXTURE2D_DESC {
    D3D11_TEXTURE2D_DESC {
        Width: 2,
        Height: 1,
        MipLevels: 1,
        ArraySize: 1,
        Format: format,
        SampleDesc: DXGI_SAMPLE_DESC {
            Count: 1,
            Quality: 0,
        },
        Usage: D3D11_USAGE_DEFAULT,
        BindFlags: D3D11_BIND_SHADER_RESOURCE.0 as u32,
        ..Default::default()
    }
}

/// Two RGBA texels on `device`.
fn texture(
    device: &ID3D11Device,
    desc: &D3D11_TEXTURE2D_DESC,
    texels: [Pixel; 2],
) -> ID3D11Texture2D {
    let data = D3D11_SUBRESOURCE_DATA {
        pSysMem: texels.as_ptr().cast(),
        SysMemPitch: 8,
        SysMemSlicePitch: 0,
    };
    let mut texture = None;
    // SAFETY: the data covers the one 2x1 level and outlives the call.
    unsafe { device.CreateTexture2D(desc, Some(&data), Some(&mut texture)) }.unwrap();
    texture.unwrap()
}

fn write(gpu: &GpuDevice, texture: &ID3D11Texture2D, texels: [Pixel; 2]) {
    // SAFETY: the data covers the one 2x1 level of a default texture.
    unsafe {
        gpu.d3d11_device()
            .GetImmediateContext()
            .unwrap()
            .UpdateSubresource(texture, 0, None, texels.as_ptr().cast(), 8, 0);
    }
}

fn row(renderer: &mut WgpuRenderer, frame: ExternalTextureFrame) -> Result<Vec<Pixel>, String> {
    let bounds = Rect::from_origin_size(Offset::ZERO, Size::new(2., 1.));
    let mut canvas = Canvas::default();
    canvas.external_texture(frame, bounds, ImageSampling::Linear);
    let mut tree = LayerTree::new();
    let root = tree.create_transform(Transform::IDENTITY);
    let picture = tree.create_picture(canvas.finish(), bounds);
    tree.set_children(root, vec![picture]);
    tree.set_root(root);
    let scene = tree
        .record_offset_layer_for_image(root, bounds, 1.)
        .unwrap();
    let frame = renderer.capture_layer_image(&scene)?;
    Ok(frame.rgba8.as_chunks::<4>().0.to_vec())
}

fn fixed(texture: GpuTexture) -> ExternalTexture {
    external_texture(move |_: &GpuDevice, _| Some(texture.clone()))
}

#[test]
fn a_texture_shows_updates_and_can_be_held() {
    let mut renderer = renderer();
    let gpu = renderer.shared_context().gpu().clone();
    let first = texture(
        gpu.d3d11_device(),
        &desc(DXGI_FORMAT_R8G8B8A8_UNORM),
        [RED, GREEN],
    );
    let current = Arc::new(Mutex::new(gpu.import_d3d11_texture(first.clone()).unwrap()));
    let source = Arc::clone(&current);
    let external = external_texture(move |_: &GpuDevice, _| Some(source.lock().unwrap().clone()));
    assert_eq!(row(&mut renderer, external.latest()).unwrap(), [RED, GREEN]);
    let held = external.latest().hold();
    assert_eq!(row(&mut renderer, held.clone()).unwrap(), [RED, GREEN]);

    write(&gpu, &first, [BLUE, BLUE]);
    external.advance();
    assert_eq!(row(&mut renderer, external.latest()).unwrap(), [BLUE, BLUE]);
    assert_eq!(row(&mut renderer, held).unwrap(), [RED, GREEN]);

    // Red and blue trade places in the other channel order.
    let swapped = texture(
        gpu.d3d11_device(),
        &desc(DXGI_FORMAT_B8G8R8A8_UNORM),
        [RED, GREEN],
    );
    *current.lock().unwrap() = gpu.import_d3d11_texture(swapped).unwrap();
    external.advance();
    assert_eq!(
        row(&mut renderer, external.latest()).unwrap(),
        [BLUE, GREEN]
    );
}

#[test]
fn alpha_and_crops_apply() {
    let mut renderer = renderer();
    let gpu = renderer.shared_context().gpu().clone();
    let raw = texture(
        gpu.d3d11_device(),
        &desc(DXGI_FORMAT_R8G8B8A8_TYPELESS),
        [RED, [0, 128, 0, 128]],
    );
    let cropped = gpu
        .import_d3d11_texture(raw)
        .unwrap()
        .cropped(1, 0, 1, 1)
        .unwrap();
    for (alpha, expected) in [
        (TextureAlpha::Premultiplied, [0, 255, 0, 128]),
        (TextureAlpha::Straight, [0, 128, 0, 128]),
        (TextureAlpha::Opaque, [0, 128, 0, 255]),
    ] {
        let external = fixed(cropped.clone().with_alpha(alpha));
        for pixel in row(&mut renderer, external.latest()).unwrap() {
            assert!(
                pixel.iter().zip(expected).all(|(&a, b)| a.abs_diff(b) <= 1),
                "{alpha:?}: {pixel:?}"
            );
        }
    }
}

#[test]
fn unusable_textures_are_typed_errors() {
    let mut renderer = renderer();
    let gpu = renderer.shared_context().gpu().clone();
    let other = self::renderer();
    let other_gpu = other.shared_context().gpu().clone();
    let foreign = texture(
        other_gpu.d3d11_device(),
        &desc(DXGI_FORMAT_R8G8B8A8_UNORM),
        [RED; 2],
    );
    assert_eq!(
        gpu.import_d3d11_texture(foreign.clone()),
        Err(GpuTextureError::OtherDevice)
    );
    let foreign = fixed(other_gpu.import_d3d11_texture(foreign).unwrap());
    let error = row(&mut renderer, foreign.latest()).unwrap_err();
    assert!(error.contains("another GPU device"), "{error}");
    let srgb = texture(
        gpu.d3d11_device(),
        &desc(DXGI_FORMAT_R8G8B8A8_UNORM_SRGB),
        [RED; 2],
    );
    assert!(matches!(
        gpu.import_d3d11_texture(srgb),
        Err(GpuTextureError::UnsupportedFormat(_))
    ));
    let target = D3D11_TEXTURE2D_DESC {
        BindFlags: D3D11_BIND_RENDER_TARGET.0 as u32,
        ..desc(DXGI_FORMAT_R8G8B8A8_UNORM)
    };
    assert_eq!(
        gpu.import_d3d11_texture(texture(gpu.d3d11_device(), &target, [RED; 2])),
        Err(GpuTextureError::MissingUsage(
            TextureUsages::TEXTURE_BINDING
        ))
    );
    // The other renderer going away blanks its texture instead.
    drop(other);
    assert_eq!(row(&mut renderer, foreign.latest()).unwrap(), [[0; 4]; 2]);
}

#[test]
fn a_shared_handle_opens_on_the_renderers_device() {
    let mut renderer = renderer();
    let gpu = renderer.shared_context().gpu().clone();
    let producer = self::renderer();
    let shared = D3D11_TEXTURE2D_DESC {
        BindFlags: (D3D11_BIND_SHADER_RESOURCE.0 | D3D11_BIND_RENDER_TARGET.0) as u32,
        MiscFlags: (D3D11_RESOURCE_MISC_SHARED.0 | D3D11_RESOURCE_MISC_SHARED_NTHANDLE.0) as u32,
        ..desc(DXGI_FORMAT_R8G8B8A8_UNORM)
    };
    let producer_gpu = producer.shared_context().gpu().clone();
    let raw = texture(producer_gpu.d3d11_device(), &shared, [RED, BLUE]);
    // SAFETY: the texture was made for sharing by NT handle, which is owned once.
    let handle = unsafe {
        OwnedHandle::from_raw_handle(
            raw.cast::<IDXGIResource1>()
                .unwrap()
                .CreateSharedHandle(
                    None,
                    (DXGI_SHARED_RESOURCE_READ | DXGI_SHARED_RESOURCE_WRITE).0,
                    PCWSTR::null(),
                )
                .unwrap()
                .0,
        )
    };
    finish(&producer_gpu);
    let external = fixed(gpu.open_shared_texture(handle.as_handle()).unwrap());
    assert_eq!(row(&mut renderer, external.latest()).unwrap(), [RED, BLUE]);
    write(&producer_gpu, &raw, [GREEN, RED]);
    finish(&producer_gpu);
    external.advance();
    assert_eq!(row(&mut renderer, external.latest()).unwrap(), [GREEN, RED]);
}

fn assert_yuv(actual: &[Pixel], expected: Pixel, what: &str) {
    for pixel in actual {
        assert!(
            pixel.iter().zip(expected).all(|(&a, b)| a.abs_diff(b) <= 3),
            "{what}: {pixel:?}, not {expected:?}"
        );
    }
}

#[test]
fn yuv_frames_from_memory_show_and_can_be_held() {
    let mut renderer = renderer();
    let gpu = renderer.shared_context().gpu().clone();
    // Red and then green in BT.709, in the bytes that repeat in each plane.
    type Samples = &'static [&'static [u8]];
    let layouts: [(YuvLayout, [Samples; 2]); 8] = [
        (
            YuvLayout::Nv12,
            [&[&[63], &[102, 240]], &[&[173], &[42, 26]]],
        ),
        (
            YuvLayout::Nv21,
            [&[&[63], &[240, 102]], &[&[173], &[26, 42]]],
        ),
        (
            YuvLayout::P010,
            [
                &[&[0, 63], &[0, 102, 0, 240]],
                &[&[0, 173], &[0, 42, 0, 26]],
            ],
        ),
        (
            YuvLayout::I420,
            [&[&[63], &[102], &[240]], &[&[173], &[42], &[26]]],
        ),
        (
            YuvLayout::I422,
            [&[&[63], &[102], &[240]], &[&[173], &[42], &[26]]],
        ),
        (
            YuvLayout::I444,
            [&[&[63], &[102], &[240]], &[&[173], &[42], &[26]]],
        ),
        (
            YuvLayout::Yuy2,
            [&[&[63, 102, 63, 240]], &[&[173, 42, 173, 26]]],
        ),
        (
            YuvLayout::Uyvy,
            [&[&[102, 63, 240, 63]], &[&[42, 173, 26, 173]]],
        ),
    ];
    for (layout, [red, green]) in layouts {
        let what = format!("{layout:?}");
        let frame = gpu
            .create_yuv_texture(layout, PhysicalSize::new(4, 4))
            .unwrap();
        // Rows without padding, as webcams give them, and with some.
        let write = |samples: Samples, padding: u32| {
            let planes: Vec<_> = samples
                .iter()
                .enumerate()
                .map(|(index, samples)| {
                    let row = match (layout, index) {
                        (YuvLayout::P010 | YuvLayout::Yuy2 | YuvLayout::Uyvy, _) => 8,
                        (YuvLayout::I420 | YuvLayout::I422, 1..) => 2,
                        _ => 4,
                    };
                    let stride = row + padding;
                    (samples.repeat(4 * stride as usize / samples.len()), stride)
                })
                .collect();
            let planes: Vec<_> = planes
                .iter()
                .map(|(data, stride)| YuvPlane {
                    data,
                    stride: *stride,
                })
                .collect();
            frame.write_yuv(&planes).unwrap();
        };
        write(red, 0);
        let external = fixed(frame.clone());
        assert_yuv(&row(&mut renderer, external.latest()).unwrap(), RED, &what);
        let held = external.latest().hold();
        assert_yuv(&row(&mut renderer, held.clone()).unwrap(), RED, &what);
        write(green, 8);
        external.advance();
        assert_yuv(
            &row(&mut renderer, external.latest()).unwrap(),
            GREEN,
            &what,
        );
        assert_yuv(&row(&mut renderer, held).unwrap(), RED, &what);
    }
}

#[test]
fn a_decoders_nv12_texture_shows_and_can_be_held() {
    let mut renderer = renderer();
    let gpu = renderer.shared_context().gpu().clone();
    let desc = D3D11_TEXTURE2D_DESC {
        Width: 4,
        Height: 2,
        ..desc(DXGI_FORMAT_NV12)
    };
    // Two rows of luma, then one of color.
    let samples = [63, 63, 63, 63, 63, 63, 63, 63, 102, 240, 102, 240];
    let data = D3D11_SUBRESOURCE_DATA {
        pSysMem: samples.as_ptr().cast(),
        SysMemPitch: 4,
        SysMemSlicePitch: 0,
    };
    let mut raw = None;
    // SAFETY: the data covers both planes and outlives the call.
    let made = unsafe {
        gpu.d3d11_device()
            .CreateTexture2D(&desc, Some(&data), Some(&mut raw))
    };
    if let Err(error) = made {
        eprintln!("Not tested: this device has no NV12 textures: {error}");
        return;
    }
    let frame = gpu.import_d3d11_texture(raw.unwrap()).unwrap();
    assert_eq!(frame.yuv_layout(), Some(YuvLayout::Nv12));
    assert_eq!(frame.size(), PhysicalSize::new(4, 2));
    // Only textures made for it take frames from memory.
    let refused = frame.write_yuv(&[
        YuvPlane {
            data: &samples[..8],
            stride: 4,
        },
        YuvPlane {
            data: &samples[8..],
            stride: 4,
        },
    ]);
    assert_eq!(
        refused,
        Err(GpuTextureError::MissingUsage(
            ::wgpu::TextureUsages::COPY_DST
        ))
    );
    let external = fixed(frame);
    let shown = row(&mut renderer, external.latest()).unwrap();
    assert_yuv(&shown, RED, "NV12");
    let held = external.latest().hold();
    assert_yuv(&row(&mut renderer, held).unwrap(), RED, "held NV12");
}

/// Waits until the device has done everything asked of it.
fn finish(gpu: &GpuDevice) {
    let device = gpu.d3d11_device();
    let desc = D3D11_QUERY_DESC {
        Query: D3D11_QUERY_EVENT,
        MiscFlags: 0,
    };
    let mut query = None;
    let mut done = windows::core::BOOL(0);
    // SAFETY: one device throughout; `done` has the size an event query writes.
    unsafe {
        device.CreateQuery(&desc, Some(&mut query)).unwrap();
        let query = query.unwrap();
        let context = device.GetImmediateContext().unwrap();
        context.End(&query);
        context.Flush();
        while !done.as_bool() {
            context
                .GetData(
                    &query,
                    Some((&raw mut done).cast()),
                    size_of_val(&done) as u32,
                    0,
                )
                .unwrap();
            std::thread::yield_now();
        }
    }
}
