//! RawImage render ownership and immutable capture lifetime on WGPU.
#![cfg(all(any(feature = "vulkan", feature = "gl"), target_os = "linux"))]

use incular_config::Constraints;
use incular_core::{Size, time::Instant};
use incular_image::ImageHandle;
use incular_rendering::{FilterQuality, LayerImageScene};
use incular_wgpu::WgpuRenderer;
use incular_widgets::{RawImage, RepaintBoundary, Widget, internal::WidgetTree};

fn scene(image: Option<ImageHandle>) -> Widget {
    let raw = RawImage::new()
        .width(16.)
        .height(16.)
        .fit(incular_widgets::BoxFit::Fill);
    let raw = if let Some(image) = image {
        raw.image(image)
    } else {
        raw
    };
    Widget::from(raw).with_key("image")
}

fn frame(tree: &mut WidgetTree) -> LayerImageScene {
    tree.layout(Constraints::tight(Size::new(16., 16.)))
        .unwrap();
    tree.update_compositor(Instant::now()).unwrap();
    let _ = tree.paint();
    tree.record_repaint_boundary_for_image(tree.root().unwrap(), 1.)
        .unwrap()
}

fn assert_pixels(renderer: &mut WgpuRenderer, scene: &LayerImageScene, expected: [u8; 4]) {
    let raster = renderer.capture_layer_image(scene).unwrap();
    assert_eq!((raster.width, raster.height), (16, 16));
    assert!(
        raster
            .rgba8
            .as_chunks::<4>()
            .0
            .iter()
            .all(|pixel| *pixel == expected),
        "expected the entire frame to be {expected:?}; first differing chunk: {:?}",
        raster
            .rgba8
            .as_chunks::<4>()
            .0
            .iter()
            .find(|&pixel| *pixel != expected),
    );
}

fn renderer() -> Option<WgpuRenderer> {
    let executor = tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap();
    match executor.block_on(WgpuRenderer::new_headless()) {
        Ok(renderer) => Some(renderer),
        Err(error) if std::env::var_os("INCULAR_WGPU_REQUIRE_GPU").is_none() => {
            eprintln!("No renderer for RawImage ownership: {error}");
            None
        }
        Err(error) => panic!("Required WGPU renderer unavailable: {error}"),
    }
}

#[test]
fn image_replacement_drops_the_live_owner_without_invalidating_an_earlier_scene() {
    let Some(mut renderer) = renderer() else {
        return;
    };
    let red_pixel = [255, 0, 0, 255];
    let blue_pixel = [0, 0, 255, 255];
    let red = ImageHandle::from_rgba8(4, 4, red_pixel.repeat(16)).unwrap();
    let blue = ImageHandle::from_rgba8(4, 4, blue_pixel.repeat(16)).unwrap();
    let red_weak = red.downgrade();
    let blue_weak = blue.downgrade();

    let mut tree = WidgetTree::new();
    tree.mount(RepaintBoundary::new(scene(Some(red.clone()))).into())
        .unwrap();
    let first = frame(&mut tree);
    let view = tree.element_with_key(&"image".into()).unwrap();
    let render = tree.render_id(view).unwrap();
    let paints = tree.diagnostics().paints;
    let layouts = tree.diagnostics().layouts;

    tree.update(view, scene(Some(red))).unwrap();
    let resubmitted = frame(&mut tree);
    assert_eq!(tree.diagnostics().paints, paints);
    assert_eq!(tree.diagnostics().layouts, layouts);
    drop(resubmitted);

    tree.update(view, scene(Some(blue))).unwrap();
    let second = frame(&mut tree);
    assert_eq!(tree.render_id(view), Some(render));
    assert_eq!(tree.diagnostics().layouts, layouts);
    assert_pixels(&mut renderer, &second, blue_pixel);

    tree.update(view, scene(None)).unwrap();
    let cleared = frame(&mut tree);
    assert_eq!(tree.render_id(view), Some(render));
    assert_eq!(tree.diagnostics().layouts, layouts);
    assert_pixels(&mut renderer, &cleared, [0; 4]);
    assert!(!blue_weak.is_dropped());
    drop(second);
    assert!(
        blue_weak.is_dropped(),
        "upload cache must not retain decoded pixels"
    );

    // Render the old scene only after the live tree no longer has this source.
    assert!(!red_weak.is_dropped());
    drop(tree);
    assert_pixels(&mut renderer, &first, red_pixel);
    drop(first);
    assert!(
        red_weak.is_dropped(),
        "the last independent scene owns the old pixels"
    );
}

#[test]
fn minified_raw_images_use_medium_filtering_unless_explicitly_overridden() {
    let Some(mut renderer) = renderer() else {
        return;
    };
    let source = (0..16)
        .flat_map(|_| {
            (0..16).flat_map(|x| {
                let gray = if x < 8 && x != 3 { 255 } else { 0 };
                [gray, gray, gray, 255]
            })
        })
        .collect::<Vec<_>>();
    let image = ImageHandle::from_rgba8(16, 16, source).unwrap();
    let bounds = Constraints::tight(Size::new(2., 2.));
    let mut tree = WidgetTree::new();
    let mut rgba_at_quality = |quality: Option<FilterQuality>| {
        let raw = RawImage::new().image(image.clone()).width(2.).height(2.);
        let raw = if let Some(quality) = quality {
            raw.filter_quality(quality)
        } else {
            raw
        };
        let widget = RepaintBoundary::new(raw).into();
        let root = if let Some(root) = tree.root() {
            tree.update(root, widget).unwrap();
            root
        } else {
            tree.mount(widget).unwrap()
        };
        tree.layout(bounds).unwrap();
        tree.update_compositor(Instant::now()).unwrap();
        let _ = tree.paint();
        let recorded = tree.record_repaint_boundary_for_image(root, 1.).unwrap();
        let pixels = renderer.capture_layer_image(&recorded).unwrap();
        assert_eq!((pixels.width, pixels.height), (2, 2));
        pixels.rgba8
    };
    let row = |gray| [gray, gray, gray, 255, 0, 0, 0, 255].repeat(2);
    let default = rgba_at_quality(None::<FilterQuality>);
    assert_eq!(default, rgba_at_quality(Some(FilterQuality::Medium)));
    assert_eq!(default, row(223));
    assert_eq!(rgba_at_quality(Some(FilterQuality::Low)), row(128));
}
