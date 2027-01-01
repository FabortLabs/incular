#![cfg(all(not(target_arch = "wasm32"), not(incular_d3d11)))]

use std::{
    cell::{Cell, RefCell},
    future::poll_fn,
    rc::Rc,
    task::Poll,
};

use incular_core::{Color, Offset, Rect, Size};
use incular_rendering::PaintCommand;
use incular_wgpu::{CapturedFrame, ShaderWarmUp, ShaderWarmUpError, WgpuRenderer};

fn pixel(image: &CapturedFrame, x: usize, y: usize) -> [u8; 4] {
    let pixel = (y * image.width as usize + x) * 4;
    image.rgba8[pixel..pixel + 4].try_into().unwrap()
}

/// `None`, with a note, when this machine has no GPU adapter.
fn headless() -> Option<WgpuRenderer> {
    match pollster::block_on(WgpuRenderer::new_headless()) {
        Ok(renderer) => Some(renderer),
        Err(error) if std::env::var_os("INCULAR_WGPU_REQUIRE_GPU").is_none() => {
            eprintln!("Shader warm-up test skipped: {error}");
            None
        }
        Err(error) => panic!("Required wgpu renderer unavailable: {error}"),
    }
}

#[test]
fn renderer_initialization_runs_the_custom_async_warm_up_and_captures_real_pixels() {
    if headless().is_none() {
        return;
    }
    let stages = Rc::new(RefCell::new(Vec::new()));
    let sampled = Rc::new(RefCell::new(None));
    let warm = ShaderWarmUp::new_async({
        let stages = stages.clone();
        move |mut canvas| async move {
            stages.borrow_mut().push("begin");
            let mut polled = false;
            poll_fn(|cx| {
                if std::mem::replace(&mut polled, true) {
                    Poll::Ready(())
                } else {
                    cx.waker().wake_by_ref();
                    Poll::Pending
                }
            })
            .await;
            stages.borrow_mut().push("after await");
            canvas.push(PaintCommand::Rect {
                rect: Rect::from_origin_size(Offset::new(5., 7.), Size::new(10., 12.)),
                color: Color::rgba(219, 45, 83, 255),
            });
            canvas
        }
    })
    .on_capture({
        let stages = stages.clone();
        let sampled = sampled.clone();
        move |image| {
            stages.borrow_mut().push("capture");
            *sampled.borrow_mut() = Some((
                image.width,
                image.height,
                image.rgba8.len(),
                pixel(image, 6, 8),
                pixel(image, 20, 30),
            ));
        }
    });
    let mut renderer =
        pollster::block_on(WgpuRenderer::new_headless_with_shader_warm_up(warm)).unwrap();
    assert_eq!(*stages.borrow(), ["begin", "after await", "capture"]);
    let (width, height, size, inside, outside) = sampled.borrow().unwrap();
    assert_eq!((width, height, size), (100, 100, 40_000));
    assert_eq!(inside, [219, 45, 83, 255]);
    assert_ne!(outside, inside);

    let called = Rc::new(Cell::new(false));
    let invalid = ShaderWarmUp::new({
        let called = called.clone();
        move |_| called.set(true)
    })
    .size(Size::new(0., 100.));
    assert!(matches!(
        pollster::block_on(renderer.execute_shader_warm_up(invalid)),
        Err(ShaderWarmUpError::InvalidSize),
    ));
    assert!(!called.get(), "validate before running the user's recorder");

    let dimensions = Rc::new(Cell::new(None));
    let fractional = ShaderWarmUp::new(|_| {})
        .size(Size::new(21.2, 9.1))
        .on_capture({
            let dimensions = dimensions.clone();
            move |image| dimensions.set(Some((image.width, image.height)))
        });
    pollster::block_on(renderer.execute_shader_warm_up(fractional)).unwrap();
    assert_eq!(dimensions.get(), Some((22, 10)));
}

#[test]
fn bare_renderer_runs_no_warm_up_until_one_is_explicitly_requested() {
    let Some(mut renderer) = headless() else {
        return;
    };
    let cold = renderer.counters();
    assert_eq!(cold.frames, 0);
    assert_eq!(cold.draw_calls, 0);
    assert_eq!(cold.offscreen_render_passes, 0);
    assert_eq!(cold.total_pipeline_creations(), 0);
    assert_eq!(renderer.shared_context().diagnostics().pipeline_count, 0);

    let captured = Rc::new(Cell::new(None));
    let warm = ShaderWarmUp::new(|canvas| {
        canvas.push(PaintCommand::Rect {
            rect: Rect::from_origin_size(Offset::new(1., 1.), Size::new(3., 3.)),
            color: Color::rgba(245, 101, 23, 255),
        });
    })
    .size(Size::new(8., 8.))
    .on_capture({
        let captured = captured.clone();
        move |capture| captured.set(Some((pixel(capture, 2, 2), pixel(capture, 0, 0))))
    });
    pollster::block_on(renderer.execute_shader_warm_up(warm)).unwrap();
    assert_eq!(captured.get(), Some(([245, 101, 23, 255], [0, 0, 0, 0])));
    let warmed = renderer.counters();
    assert!(warmed.rectangle_pipeline_creations > cold.rectangle_pipeline_creations);
    assert!(renderer.shared_context().diagnostics().pipeline_count > 0);
    assert_eq!(warmed.frames, 0, "warm-up must not present a window frame");
}
