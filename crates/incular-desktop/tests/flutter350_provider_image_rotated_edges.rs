#![cfg(target_os = "linux")]

use incular_config::Constraints;
use incular_core::Size;
use incular_wgpu::WgpuRenderer;
use incular_widgets::{
    Image, RepaintBoundary, Transform, Widget,
    internal::{ElementId, WidgetTree},
};

const BLUE_PNG: &[u8] = include_bytes!(
    "../../../audits/flutter-3.50.0-parity/reference-probes/fixtures/flutter_image_blue_rect.png"
);

// Straight-alpha crop x=340..460, y=240..360 of the pinned reference.
const FLUTTER_AA: &[u8; 120 * 120] = include_bytes!(
    "../../../audits/flutter-3.50.0-parity/reference-probes/fixtures/flutter_rotated_image_aa_120x120.alpha8"
);

// Default hard coverage, captured at the same coordinates and in the same
// mounted Flutter scene as the antialiased fixture.
const FLUTTER_HARD: &[u8; 120 * 120] = include_bytes!(
    "../../../audits/flutter-3.50.0-parity/reference-probes/fixtures/flutter_rotated_image_hard_120x120.alpha8"
);

fn renderer() -> Option<WgpuRenderer> {
    match pollster::block_on(WgpuRenderer::new_headless()) {
        Ok(renderer) => Some(renderer),
        Err(error) if std::env::var_os("INCULAR_WGPU_REQUIRE_GPU").is_none() => {
            eprintln!("No renderer for rotated image: {error}");
            None
        }
        Err(error) => panic!("Required wgpu renderer unavailable: {error}"),
    }
}

fn rotated_widget(image: impl Into<Widget>) -> Widget {
    let angle = std::f32::consts::PI / 180.;
    RepaintBoundary::new(Transform::rotation(angle, image)).into()
}

fn capture(renderer: &mut WgpuRenderer, tree: &mut WidgetTree, boundary: ElementId) -> Vec<u8> {
    capture_at_scale(renderer, tree, boundary, Size::new(800., 600.), 1.)
}

fn capture_at_scale(
    renderer: &mut WgpuRenderer,
    tree: &mut WidgetTree,
    boundary: ElementId,
    logical: Size,
    scale: f32,
) -> Vec<u8> {
    tree.layout(Constraints::tight(logical)).unwrap();
    let _ = tree.paint();
    let record = tree
        .record_repaint_boundary_for_image(boundary, f64::from(scale))
        .unwrap();
    let image = renderer.capture_layer_image(&record).unwrap();
    assert_eq!(
        (image.width, image.height),
        (
            (logical.width * scale) as u32,
            (logical.height * scale) as u32
        )
    );
    image.rgba8
}

fn rotated(renderer: &mut WgpuRenderer, image: impl Into<Widget>) -> Vec<u8> {
    let mut tree = WidgetTree::new();
    let boundary = tree.mount(rotated_widget(image)).unwrap();
    capture(renderer, &mut tree, boundary)
}

#[test]
fn the_default_rotated_provider_image_uses_a_hard_geometric_edge() {
    let Some(mut renderer) = renderer() else {
        return;
    };
    let image = rotated(&mut renderer, Image::memory(BLUE_PNG));
    assert_reference_rotated_image(&image, FLUTTER_HARD);
}

#[test]
fn opting_in_covers_only_pixels_touching_the_rotated_edge() {
    let Some(mut renderer) = renderer() else {
        return;
    };
    let mut tree = WidgetTree::new();
    let boundary = tree.mount(rotated_widget(Image::memory(BLUE_PNG))).unwrap();
    let default = capture(&mut renderer, &mut tree, boundary);
    tree.update(
        boundary,
        rotated_widget(Image::memory(BLUE_PNG).is_anti_alias(true)),
    )
    .unwrap();
    let image = capture(&mut renderer, &mut tree, boundary);
    tree.update(
        boundary,
        rotated_widget(Image::memory(BLUE_PNG).is_anti_alias(false)),
    )
    .unwrap();
    let hard_again = capture(&mut renderer, &mut tree, boundary);
    assert_eq!(default, hard_again);
    assert_ne!(default, image);
    assert_reference_rotated_image(&image, FLUTTER_AA);
}

fn assert_reference_rotated_image(image: &[u8], reference: &[u8; 120 * 120]) {
    for (i, pixel) in image.as_chunks::<4>().0.iter().enumerate() {
        let (x, y) = (i % 800, i / 800);
        let alpha = if (340..460).contains(&x) && (240..360).contains(&y) {
            reference[(y - 240) * 120 + (x - 340)]
        } else {
            0
        };
        let expected = [0, 0, if alpha == 0 { 0 } else { 255 }, alpha];
        assert_eq!(*pixel, expected, "pixel ({x},{y})");
    }
}

#[test]
fn nine_slice_does_not_enable_geometric_antialiasing_at_its_patch_edges() {
    use incular_core::{Offset, Rect};

    let Some(mut renderer) = renderer() else {
        return;
    };
    let draw = |renderer: &mut WgpuRenderer, is_anti_alias| {
        rotated(
            renderer,
            Image::memory(BLUE_PNG)
                .center_slice(Rect::from_origin_size(
                    Offset::new(20., 20.),
                    Size::new(60., 60.),
                ))
                .is_anti_alias(is_anti_alias),
        )
    };
    let hard = draw(&mut renderer, false);
    let requested = draw(&mut renderer, true);
    assert_eq!(hard, requested);
    assert!(
        requested
            .as_chunks::<4>()
            .0
            .iter()
            .all(|px| px[3] == 0 || px[3] == 255)
    );
    assert_eq!(requested[(300 * 800 + 400) * 4 + 3], 255);
}

#[test]
fn changing_only_decoration_image_antialiasing_changes_the_mounted_raster() {
    use incular_image::MemoryImage;
    use incular_widgets::{BoxDecoration, Center, DecoratedBox, DecorationImage, SizedBox};

    let Some(mut renderer) = renderer() else {
        return;
    };
    let image = DecorationImage::from_provider(MemoryImage::new(BLUE_PNG));
    let attach = |image| {
        rotated_widget(Center::new(
            DecoratedBox::new(SizedBox::square(100.)).decoration(BoxDecoration::new().image(image)),
        ))
    };
    assert!(!image.is_anti_alias);
    let antialiased = image.clone().is_anti_alias(true);
    assert_ne!(image, antialiased);
    assert!(antialiased.to_string().ends_with(", use anti-aliasing)"));

    let mut tree = WidgetTree::new();
    let boundary = tree.mount(attach(image.clone())).unwrap();
    let hard = capture(&mut renderer, &mut tree, boundary);
    let hard_image = rotated(&mut renderer, Image::memory(BLUE_PNG));
    assert_eq!(hard, hard_image);

    tree.update(boundary, attach(antialiased)).unwrap();
    let covered = capture(&mut renderer, &mut tree, boundary);
    assert_ne!(covered, hard);
    let covered_image = rotated(&mut renderer, Image::memory(BLUE_PNG).is_anti_alias(true));
    assert_eq!(covered, covered_image);

    tree.update(boundary, attach(image)).unwrap();
    assert_eq!(capture(&mut renderer, &mut tree, boundary), hard);
}

#[test]
fn repeated_decoration_image_opacity_is_applied_to_each_antialiased_tile() {
    use incular_config::Alignment;
    use incular_core::{Color, Offset};
    use incular_image::ImageHandle;
    use incular_rendering::{BlendMode, ColorFilter, FilterQuality};
    use incular_widgets::{
        BoxDecoration, BoxFit, Center, DecoratedBox, DecorationImage, ImageRepeat, Opacity,
        RawImage, SizedBox,
    };

    let Some(mut renderer) = renderer() else {
        return;
    };
    let repeat = |alpha, opacity, color_filter| {
        let pixels = [0, 0, 255, alpha].repeat(8 * 8);
        let pixels = ImageHandle::from_rgba8(8, 8, pixels).unwrap();
        let mut image = DecorationImage::builder()
            .image(pixels)
            .fit(BoxFit::None)
            .alignment(Alignment::CENTER_LEFT)
            .repeat(ImageRepeat::RepeatX)
            .filter_quality(FilterQuality::None)
            .opacity(opacity)
            .is_anti_alias(true)
            .build();
        image.color_filter = color_filter;
        DecoratedBox::new(SizedBox::new().width(40.).height(8.))
            .decoration(BoxDecoration::new().image(image))
    };
    let mut draw = |child: Widget| {
        let center = Center::new(child);
        let moved = Transform::translation(Offset::new(0.5, 0.), center);
        let mut tree = WidgetTree::new();
        let boundary = tree.mount(RepaintBoundary::new(moved).into()).unwrap();
        capture(&mut renderer, &mut tree, boundary)
    };
    let actual = draw(repeat(255, 0.5, None).into());
    let per_tile = draw(repeat(128, 1., None).into());
    let grouped = draw(Opacity::new(0.5, repeat(255, 1., None)).into());
    let raw = RawImage::new()
        .image(ImageHandle::from_rgba8(8, 8, [0, 0, 255, 255].repeat(64)).unwrap())
        .width(40.)
        .height(8.)
        .fit(BoxFit::None)
        .alignment(Alignment::CENTER_LEFT)
        .repeat(ImageRepeat::RepeatX)
        .filter_quality(FilterQuality::None)
        .is_anti_alias(true)
        .opacity(0.5);
    assert_eq!(
        draw(raw.into()),
        actual,
        "RawImage opacity applies to each tile too"
    );

    let alpha = |image: &[u8], x: usize, y: usize| -> u8 { image[(y * 800 + x) * 4 + 3] };
    for x in [388, 396, 404, 412] {
        let (per_tile, grouped, actual) = (
            alpha(&per_tile, x, 300),
            alpha(&grouped, x, 300),
            alpha(&actual, x, 300),
        );
        assert!(
            per_tile.abs_diff(112) <= 1 && grouped.abs_diff(96) <= 1,
            "the independent controls must distinguish composition: {per_tile} vs. {grouped}"
        );
        assert!(
            actual.abs_diff(per_tile) <= 1,
            "tile seam {x}: got {actual}, per-tile {per_tile}, grouped {grouped}"
        );
    }
    assert_eq!(alpha(&actual, 390, 300), 128);
    assert_eq!(alpha(&grouped, 390, 300), 128);
    assert_eq!(alpha(&per_tile, 390, 300), 128);

    let green = Color::rgba(0, 255, 0, 128);
    let tinted = draw(repeat(255, 0.5, Some(ColorFilter::blend(green, BlendMode::SrcIn))).into());
    let replaced = draw(repeat(0, 0., Some(ColorFilter::blend(green, BlendMode::Src))).into());
    for y in 298..=301 {
        for x in 385..=415 {
            let p = (y * 800 + x) * 4;
            let seam = (x + 8 - 388) % 8 == 0;
            assert_eq!(
                &tinted[p..p + 4],
                &[0, 255, 0, if seam { 60 } else { 64 }],
                "translucent tint ({x},{y})",
            );
            assert_eq!(
                &replaced[p..p + 4],
                &[0, 255, 0, if seam { 112 } else { 128 }],
                "transparent source replacement ({x},{y})",
            );
        }
    }
}

#[test]
fn translated_repeated_images_apply_the_soft_canvas_clip_at_both_outer_edges() {
    use incular_config::Alignment;
    use incular_core::{Color, Offset};
    use incular_image::ImageHandle;
    use incular_rendering::{BlendMode, ColorFilter, FilterQuality};
    use incular_widgets::{
        BoxDecoration, BoxFit, Center, DecoratedBox, DecorationImage, ImageRepeat, SizedBox,
    };

    let Some(mut renderer) = renderer() else {
        return;
    };
    let pixels = ImageHandle::from_rgba8(8, 8, [0, 0, 255, 255].repeat(64)).unwrap();
    let rows = [false, true].map(|aa| {
        let image = DecorationImage::builder()
            .image(pixels.clone())
            .fit(BoxFit::None)
            .alignment(Alignment::CENTER_LEFT)
            .repeat(ImageRepeat::RepeatX)
            .filter_quality(FilterQuality::None)
            .color_filter(ColorFilter::blend(
                Color::rgba(0, 255, 0, 128),
                BlendMode::Src,
            ))
            .is_anti_alias(aa)
            .build();
        let scene = RepaintBoundary::new(Transform::translation(
            Offset::new(0.5, 0.),
            Center::new(
                DecoratedBox::new(SizedBox::new().width(40.).height(8.))
                    .decoration(BoxDecoration::new().image(image)),
            ),
        ));
        let mut tree = WidgetTree::new();
        let boundary = tree.mount(scene.into()).unwrap();
        let drawn = capture(&mut renderer, &mut tree, boundary);
        [379, 380, 381, 388, 419, 420, 421].map(|x| {
            let at = (299 * 800 + x) * 4;
            <[u8; 4]>::try_from(&drawn[at..at + 4]).unwrap()
        })
    });
    let color = |alpha| {
        if alpha == 0 {
            [0; 4]
        } else {
            [0, 255, 0, alpha]
        }
    };
    // A hard tile owns the high-coordinate pixel at an exact tie; the
    // independently antialiased clip still halves that pixel's opacity.
    assert_eq!(rows[0], [0, 0, 128, 128, 128, 64, 0].map(color));
    assert_eq!(rows[1], [0, 32, 128, 112, 128, 32, 0].map(color));
}

#[test]
fn nine_slice_decoration_combines_filter_inversion_opacity_and_hard_patch_edges() {
    use incular_config::Alignment;
    use incular_core::{Color, Offset, Rect};
    use incular_image::MemoryImage;
    use incular_rendering::{BlendMode, ColorFilter, FilterQuality};
    use incular_widgets::{
        BoxDecoration, BoxFit, Center, DecoratedBox, DecorationImage, ImageRepeat, SizedBox,
    };

    let Some(mut renderer) = renderer() else {
        return;
    };
    let mut image = DecorationImage::from_provider(MemoryImage::new(BLUE_PNG));
    image.color_filter = Some(ColorFilter::blend(
        Color::rgba(0, 255, 0, 255),
        BlendMode::Src,
    ));
    image.fit = Some(BoxFit::Contain);
    image.alignment = Alignment::BOTTOM_LEFT;
    image.center_slice = Some(Rect::from_origin_size(
        Offset::new(10., 20.),
        Size::new(30., 40.),
    ));
    image.repeat = ImageRepeat::RepeatY;
    image.opacity = 0.5;
    image.filter_quality = FilterQuality::High;
    image.invert_colors = true;
    let scene = |image: DecorationImage| {
        RepaintBoundary::new(Center::new(
            DecoratedBox::new(SizedBox::square(100.)).decoration(BoxDecoration::new().image(image)),
        ))
        .into()
    };
    let mut tree = WidgetTree::new();
    let boundary = tree.mount(scene(image.clone())).unwrap();
    let off = capture(&mut renderer, &mut tree, boundary);
    tree.update(boundary, scene(image.clone().is_anti_alias(true)))
        .unwrap();
    let on = capture(&mut renderer, &mut tree, boundary);
    assert_eq!(on, off);
    for y in 0..600 {
        for x in 0..800 {
            let expected = if (350..450).contains(&x) && (250..350).contains(&y) {
                [255, 0, 255, 255]
            } else {
                [0; 4]
            };
            assert_eq!(&on[(800 * y + x) * 4..][..4], &expected, "pixel ({x},{y})");
        }
    }

    for nine in [false, true] {
        for (mode, opacity, color, invert, expected) in [
            (None, 0.5, Color::TRANSPARENT, false, [0, 0, 255, 128]),
            (
                Some(BlendMode::Src),
                0.5,
                Color::rgba(0, 255, 0, 255),
                true,
                [255, 0, 255, 255],
            ),
            (
                Some(BlendMode::Src),
                0.5,
                Color::rgba(0, 255, 0, 128),
                true,
                [128, 0, 128, 255],
            ),
            (
                Some(BlendMode::SrcIn),
                0.5,
                Color::rgba(0, 255, 0, 128),
                true,
                [64, 0, 64, 255],
            ),
            (
                Some(BlendMode::Src),
                0.,
                Color::rgba(0, 255, 0, 255),
                true,
                [255, 0, 255, 255],
            ),
        ] {
            let mut variant = image.clone().is_anti_alias(true);
            if !nine {
                variant.center_slice = None;
            }
            variant.color_filter = mode.map(|mode| ColorFilter::blend(color, mode));
            variant.opacity = opacity;
            variant.invert_colors = invert;
            tree.update(boundary, scene(variant)).unwrap();
            let rgba = capture(&mut renderer, &mut tree, boundary);
            assert_eq!(
                &rgba[(300 * 800 + 400) * 4..][..4],
                &expected,
                "nine={nine}, mode={mode:?}, opacity={opacity}, color={color:?}",
            );
        }
    }
}

#[test]
fn a_source_filter_cannot_paint_a_halo_around_a_rotated_fitted_image() {
    use incular_core::Color;
    use incular_image::MemoryImage;
    use incular_rendering::{BlendMode, ColorFilter};
    use incular_widgets::{BoxDecoration, BoxFit, Center, DecoratedBox, DecorationImage, SizedBox};

    let Some(mut renderer) = renderer() else {
        return;
    };
    let mut image = DecorationImage::from_provider(MemoryImage::new(BLUE_PNG));
    image.fit = Some(BoxFit::None);
    image.scale = 5.;
    let box_with = |image: DecorationImage| {
        Center::new(
            DecoratedBox::new(SizedBox::square(100.)).decoration(BoxDecoration::new().image(image)),
        )
    };
    let ordinary = rotated(&mut renderer, box_with(image.clone()));
    image.opacity = 0.;
    image.color_filter = Some(ColorFilter::blend(
        Color::rgba(0, 255, 0, 255),
        BlendMode::Src,
    ));
    let filtered = rotated(&mut renderer, box_with(image));
    for (index, (plain, colored)) in ordinary
        .as_chunks::<4>()
        .0
        .iter()
        .zip(filtered.as_chunks::<4>().0.iter())
        .enumerate()
    {
        let expected = match plain[3] {
            0 => [0; 4],
            255 => [0, 255, 0, 255],
            alpha => panic!("hard-edged control pixel {index} had alpha {alpha}"),
        };
        assert_eq!(*colored, expected, "pixel {index}");
    }
}

#[test]
fn a_source_color_filter_preserves_rotated_image_geometric_coverage() {
    use incular_core::Color;
    use incular_image::MemoryImage;
    use incular_rendering::{BlendMode, ColorFilter};
    use incular_widgets::{BoxDecoration, BoxFit, Center, DecoratedBox, DecorationImage, SizedBox};

    let Some(mut renderer) = renderer() else {
        return;
    };
    let mut image = DecorationImage::from_provider(MemoryImage::new(BLUE_PNG));
    image.fit = Some(BoxFit::None);
    image.scale = 5.;
    image.is_anti_alias = true;
    let box_with = |image: DecorationImage| {
        Center::new(
            DecoratedBox::new(SizedBox::square(100.)).decoration(BoxDecoration::new().image(image)),
        )
    };
    let plain = rotated(&mut renderer, box_with(image.clone()));
    image.color_filter = Some(ColorFilter::blend(
        Color::rgba(0, 255, 0, 255),
        BlendMode::Src,
    ));
    let filtered = rotated(&mut renderer, box_with(image.clone()));

    let mut original_fringe = 0;
    let mut filtered_fringe = 0;
    let mut mismatches = 0;
    for (before, after) in plain
        .as_chunks::<4>()
        .0
        .iter()
        .zip(filtered.as_chunks::<4>().0.iter())
    {
        let alpha = before[3];
        original_fringe += usize::from(alpha > 0 && alpha < 255);
        filtered_fringe += usize::from(after[3] > 0 && after[3] < 255);
        let expected = [0, if alpha == 0 { 0 } else { 255 }, 0, alpha];
        mismatches += usize::from(*after != expected);
    }
    assert!(original_fringe > 0);
    assert_eq!(
        mismatches, 0,
        "filtered image must keep the plain coverage exactly; fractional pixels {original_fringe} -> {filtered_fringe}"
    );

    image.opacity = 0.;
    let faded = rotated(
        &mut renderer,
        incular_widgets::Opacity::new(0.5, box_with(image)),
    );
    assert_eq!(&faded[(300 * 800 + 400) * 4..][..4], &[0, 255, 0, 128]);
    for (index, (colored, faded)) in filtered
        .as_chunks::<4>()
        .0
        .iter()
        .zip(faded.as_chunks::<4>().0.iter())
        .enumerate()
    {
        let expected = f32::from(colored[3]) * 128. / 255.;
        assert!(
            (f32::from(faded[3]) - expected).abs() <= 1.,
            "pixel {index}"
        );
    }
}

#[test]
fn repeated_transparent_source_replaces_only_inside_its_clipped_footprint() {
    use incular_core::Color;
    use incular_image::ImageHandle;
    use incular_rendering::BlendMode;
    use incular_widgets::{
        Center, ColoredBox, Directionality, ImageRepeat, RawImage, SizedBox, Stack, StackFit,
        TextDirection,
    };
    let Some(mut renderer) = renderer() else {
        return;
    };
    let source = ImageHandle::from_rgba8(10, 10, vec![0; 400]).unwrap();
    for flip in [false, true] {
        let raw = RawImage::new()
            .image(source.clone())
            .width(40.)
            .height(20.)
            .match_text_direction(flip)
            .repeat(ImageRepeat::RepeatX)
            .blend_mode(BlendMode::Src);
        let scene = RepaintBoundary::new(Directionality::new(
            TextDirection::Rtl,
            Stack::new([
                Widget::from(ColoredBox::new(
                    Color::rgba(255, 0, 0, 255),
                    SizedBox::expand(),
                )),
                Widget::from(Center::new(raw)),
            ])
            .fit(StackFit::Expand),
        ));
        let mut tree = WidgetTree::new();
        let boundary = tree.mount(scene.into()).unwrap();
        let frame = capture(&mut renderer, &mut tree, boundary);
        for y in 0..600 {
            for x in 0..800 {
                let inside = (380..420).contains(&x) && (295..305).contains(&y);
                let at = (y * 800 + x) * 4;
                let expect = if inside { [0; 4] } else { [255, 0, 0, 255] };
                assert_eq!(&frame[at..at + 4], &expect, "({x},{y}), flip={flip}");
            }
        }
    }
}

#[test]
fn raw_image_tint_and_image_opacity_do_not_change_geometric_coverage() {
    use incular_core::Color;
    use incular_image::ImageHandle;
    use incular_rendering::BlendMode;
    use incular_widgets::{ColoredBox, Opacity, RawImage, SizedBox, Stack, StackFit};

    let Some(mut renderer) = renderer() else {
        return;
    };
    let source = ImageHandle::from_rgba8(20, 20, [0, 0, 255, 255].repeat(400)).unwrap();
    let base = RawImage::new().image(source).is_anti_alias(true);
    let original = rotated(&mut renderer, base.clone());
    assert!(
        original
            .as_chunks::<4>()
            .0
            .iter()
            .any(|p| p[3] > 0 && p[3] < 255)
    );
    let mut differences = Vec::new();
    for opacity in [1., 0.5, 0.] {
        let changed = rotated(
            &mut renderer,
            base.clone()
                .color(Color::rgba(0, 255, 0, 255))
                .color_blend_mode(BlendMode::Src)
                .opacity(opacity),
        );
        let mismatches = changed
            .as_chunks::<4>()
            .0
            .iter()
            .zip(original.as_chunks::<4>().0.iter())
            .filter(|(actual, blue)| {
                let expected = if blue[3] == 0 {
                    [0; 4]
                } else {
                    [0, 255, 0, blue[3]]
                };
                **actual != expected
            })
            .count();
        differences.push((opacity, mismatches));
    }
    assert_eq!(differences, [(1., 0), (0.5, 0), (0., 0)]);
    let white = rotated(
        &mut renderer,
        base.clone()
            .color(Color::BLACK)
            .color_blend_mode(BlendMode::Difference)
            .opacity(0.)
            .invert_colors(true),
    );
    for (got, blue) in white
        .as_chunks::<4>()
        .0
        .iter()
        .zip(original.as_chunks::<4>().0.iter())
    {
        let expected = if blue[3] == 0 {
            [0; 4]
        } else {
            [255, 255, 255, blue[3]]
        };
        assert_eq!(*got, expected);
    }
    for invisible in [
        Widget::from(base.clone().opacity(0.)),
        Widget::from(Opacity::new(
            0.,
            base.color(Color::rgba(0, 255, 0, 255))
                .color_blend_mode(BlendMode::Src)
                .opacity(0.),
        )),
    ] {
        // Keep a real opaque background so a fully culled source still
        // produces a GPU capture. Every output pixel must stay red.
        let scene = RepaintBoundary::new(
            Stack::new([
                Widget::from(ColoredBox::new(
                    Color::rgba(255, 0, 0, 255),
                    SizedBox::expand(),
                )),
                Widget::from(Transform::rotation(std::f32::consts::PI / 180., invisible)),
            ])
            .fit(StackFit::Expand),
        );
        let mut tree = WidgetTree::new();
        tree.mount(scene.into()).unwrap();
        let size = Size::new(800., 600.);
        tree.layout(Constraints::tight(size)).unwrap();
        let output = tree.paint();
        let bounds = incular_core::Rect::from_origin_size(incular_core::Offset::ZERO, size);
        // Read back the main painted frame independently of the
        // RepaintBoundary's own capture eligibility.
        let mut layers = incular_rendering::LayerTree::new();
        let root = layers.create_transform(incular_core::Transform::IDENTITY);
        let picture = layers.create_picture(output, bounds);
        layers.set_children(root, vec![picture]);
        layers.set_root(root);
        let recorded = layers
            .record_offset_layer_for_image(root, bounds, 1.)
            .unwrap();
        let frame = renderer.capture_layer_image(&recorded).unwrap();
        assert!(
            frame
                .rgba8
                .as_chunks::<4>()
                .0
                .iter()
                .all(|pixel| *pixel == [255, 0, 0, 255])
        );
    }
}

#[test]
fn zero_opacity_child_does_not_block_snapshot_or_lose_its_reveal_paint() {
    use incular_core::{Color, time::Instant};
    use incular_image::ImageHandle;
    use incular_rendering::BlendMode;
    use incular_widgets::{
        Center, ColoredBox, Directionality, FadeTransition, Opacity, OpacityController, RawImage,
        SizedBox, Stack, StackFit, TextDirection,
    };
    let Some(mut renderer) = renderer() else {
        return;
    };
    let white = ImageHandle::from_rgba8(20, 20, vec![255; 1600]).unwrap();
    let blue = Color::rgba(0, 0, 255, 255);
    let green = Color::rgba(0, 255, 0, 255);
    let red = [255, 0, 0, 255];
    for animated in [false, true] {
        let controller = OpacityController::new();
        controller.set_opacity(0.);
        let build = |opacity, tint| {
            let image = RawImage::new()
                .image(white.clone())
                .width(20.)
                .height(20.)
                .color(tint)
                .color_blend_mode(BlendMode::Src);
            let foreground: Widget = if animated {
                FadeTransition::new(controller.clone(), image).into()
            } else {
                Opacity::new(opacity, image).into()
            };
            RepaintBoundary::new(Directionality::new(
                TextDirection::Ltr,
                Stack::new([
                    Widget::from(ColoredBox::new(
                        Color::rgba(255, 0, 0, 255),
                        SizedBox::expand(),
                    )),
                    Widget::from(Center::new(foreground)),
                ])
                .fit(StackFit::Expand),
            ))
            .into()
        };
        let mut tree = WidgetTree::new();
        let boundary = tree.mount(build(0., blue)).unwrap();
        let now = Instant::now();
        let mut previous_tint = blue;
        for (phase, (alpha, tint, visible)) in [
            (0., blue, false),
            (0.001, green, false),
            (1., green, true),
            (0., green, false),
            (0., blue, false),
            (1., blue, true),
        ]
        .into_iter()
        .enumerate()
        {
            controller.set_opacity(alpha);
            if phase > 0 && (!animated || tint != previous_tint) {
                tree.update(boundary, build(alpha, tint)).unwrap();
            }
            tree.layout(Constraints::tight(Size::new(800., 600.)))
                .unwrap();
            tree.update_compositor(now).unwrap();
            if phase == 2 {
                assert!(
                    tree.record_repaint_boundary_for_image(boundary, 1.)
                        .is_none(),
                    "animated={animated}: the cold image must finish its first paint before capture"
                );
            }
            let _ = tree.paint();
            tree.verify_invariants().unwrap();
            let record = tree
                .record_repaint_boundary_for_image(boundary, 1.)
                .unwrap_or_else(|| panic!("animated={animated}, snapshot after phase {phase}"));
            let image = renderer.capture_layer_image(&record).unwrap();
            let ink = if tint == green {
                [0, 255, 0, 255]
            } else {
                [0, 0, 255, 255]
            };
            assert_eq!((image.width, image.height), (800, 600));
            for (i, pixel) in image.rgba8.as_chunks::<4>().0.iter().enumerate() {
                let (x, y) = (i % 800, i / 800);
                let expected = if visible && (390..410).contains(&x) && (290..310).contains(&y) {
                    ink
                } else {
                    red
                };
                assert_eq!(
                    *pixel, expected,
                    "animated={animated}, phase {phase}, ({x}, {y})"
                );
            }
            previous_tint = tint;
        }
    }
}

#[test]
fn affine_image_coverage_matches_pinned_diagonal_translated_and_sheared_rects() {
    use incular_core::{Offset, Rect, Transform as Affine};
    use incular_image::ImageHandle;
    use incular_rendering::{Canvas, CanvasImagePaint, ImageSampling};
    use incular_widgets::CustomPaint;

    // Centered 64 × 64 crops, first antialiased and then hard.
    const CROPS: &[u8; 6 * 64 * 64] = include_bytes!(
        "../../../audits/flutter-3.50.0-parity/reference-probes/fixtures/flutter_affine_image_quads_64x64.alpha8"
    );
    let Some(mut renderer) = renderer() else {
        return;
    };
    let blue = ImageHandle::from_rgba8(100, 100, [0, 0, 255, 255].repeat(10_000)).unwrap();
    let source = Rect::from_origin_size(Offset::ZERO, Size::new(100., 100.));
    for (index, (side, degrees, shift, skew)) in [
        (19., 45_f32, Offset::ZERO, 0.),
        (42., 17., Offset::new(0.25, 0.375), 0.),
        (28., 0., Offset::new(0.125, 0.625), -0.375),
    ]
    .into_iter()
    .enumerate()
    {
        let half = side / 2.;
        let rect = Rect::from_origin_size(Offset::new(-half, -half), Size::new(side, side));
        let transform = Affine::translation(Offset::new(400., 300.) + shift)
            .then(Affine::rotation(degrees.to_radians()))
            .then(Affine::from_coefficients([1., 0., skew, 1., 0., 0.]));
        for aa in [true, false] {
            for sampling in [ImageSampling::Nearest, ImageSampling::Linear] {
                let mut canvas = Canvas::default();
                canvas.save_transform(transform);
                canvas.draw_image_rect(
                    blue.clone(),
                    source,
                    rect,
                    CanvasImagePaint {
                        sampling,
                        is_anti_alias: aa,
                        ..CanvasImagePaint::default()
                    },
                );
                canvas.restore();
                let scene =
                    RepaintBoundary::new(CustomPaint::new(Size::new(800., 600.), canvas.finish()));
                let mut tree = WidgetTree::new();
                let boundary = tree.mount(scene.into()).unwrap();
                let image = capture(&mut renderer, &mut tree, boundary);
                for (i, pixel) in image.as_chunks::<4>().0.iter().enumerate() {
                    let (x, y) = (i % 800, i / 800);
                    let a = if (368..432).contains(&x) && (268..332).contains(&y) {
                        CROPS[(index + if aa { 0 } else { 3 }) * 4096 + (y - 268) * 64 + (x - 368)]
                    } else {
                        0
                    };
                    let expected = [0, 0, if a == 0 { 0 } else { 255 }, a];
                    assert_eq!(
                        *pixel, expected,
                        "case {index}, aa={aa}, {sampling:?}, pixel ({x},{y})"
                    );
                }
            }
        }
    }
}

#[test]
fn rotated_image_selects_the_lower_source_texel_at_an_exact_midpoint() {
    use incular_core::{Offset, Rect, Transform as Affine};
    use incular_image::ImageHandle;
    use incular_rendering::{Canvas, CanvasImagePaint, ImageSampling};
    use incular_widgets::CustomPaint;

    let Some(mut renderer) = renderer() else {
        return;
    };
    let texels = ImageHandle::from_rgba8(2, 1, vec![255, 0, 0, 255, 0, 0, 255, 255]).unwrap();
    let src = Rect::from_origin_size(Offset::ZERO, Size::new(2., 1.));
    let dst = Rect::from_origin_size(Offset::new(-8., -4.), Size::new(16., 8.));
    let mut differences = Vec::new();
    for (angle, red, blue) in [
        (0_f32, 159, 96),
        (1., 159, 96),
        (17., 158, 97),
        (45., 150, 105),
        (-17., 158, 97),
    ] {
        let transform = Affine::translation(Offset::new(400.5, 300.5))
            .then(Affine::rotation(angle.to_radians()));
        for aa in [false, true] {
            for sampling in [ImageSampling::Nearest, ImageSampling::Linear] {
                let mut canvas = Canvas::default();
                canvas.save_transform(transform);
                canvas.draw_image_rect(
                    texels.clone(),
                    src,
                    dst,
                    CanvasImagePaint {
                        sampling,
                        is_anti_alias: aa,
                        ..CanvasImagePaint::default()
                    },
                );
                canvas.restore();
                let scene =
                    RepaintBoundary::new(CustomPaint::new(Size::new(800., 600.), canvas.finish()));
                let mut tree = WidgetTree::new();
                let boundary = tree.mount(scene.into()).unwrap();
                let image = capture(&mut renderer, &mut tree, boundary);
                let expected = if sampling == ImageSampling::Nearest {
                    [[255, 0, 0, 255], [255, 0, 0, 255], [0, 0, 255, 255]]
                } else {
                    [[red, 0, blue, 255], [128, 0, 128, 255], [blue, 0, red, 255]]
                };
                let got = [399, 400, 401].map(|x| {
                    let at = (300 * 800 + x) * 4;
                    <[u8; 4]>::try_from(&image[at..at + 4]).unwrap()
                });
                if got != expected {
                    differences.push((angle, aa, sampling, got, expected));
                }
            }
        }
    }
    assert!(differences.is_empty(), "{differences:?}");
}

#[test]
fn canvas_rect_matches_the_same_pinned_affine_coverage_as_a_solid_image() {
    const CROPS: &[u8; 6 * 64 * 64] = include_bytes!(
        "../../../audits/flutter-3.50.0-parity/reference-probes/fixtures/flutter_affine_image_quads_64x64.alpha8"
    );
    check_canvas_quads(Size::new(800., 600.), 1., 64, CROPS, true, false);
}

#[test]
fn canvas_rect_paths_and_images_share_the_2x_device_scan() {
    const CROPS: &[u8; 3 * 128 * 128] = include_bytes!(
        "../../../audits/flutter-3.50.0-parity/reference-probes/fixtures/flutter_affine_canvas_quads_2x_128x128.alpha8"
    );
    check_canvas_quads(Size::new(160., 160.), 2., 128, CROPS, true, false);
}

#[test]
fn hard_canvas_quads_match_pinned_rotated_and_sheared_edges() {
    const CROPS: &[u8; 5 * 120 * 120] = include_bytes!(
        "../../../audits/flutter-3.50.0-parity/reference-probes/fixtures/flutter_affine_hard_canvas_quads_120x120.alpha8"
    );
    check_canvas_quads(Size::new(160., 160.), 1., 120, CROPS, false, true);
}

#[test]
fn hard_canvas_quads_match_pinned_edges_at_double_device_scale() {
    const CROPS: &[u8; 3 * 128 * 128] = include_bytes!(
        "../../../audits/flutter-3.50.0-parity/reference-probes/fixtures/flutter_affine_hard_canvas_quads_2x_128x128.alpha8"
    );
    check_canvas_quads(Size::new(160., 160.), 2., 128, CROPS, false, false);
}

fn check_canvas_quads(
    logical: Size,
    scale: f32,
    crop_width: usize,
    crops: &[u8],
    antialias: bool,
    include_shallow: bool,
) {
    use incular_core::{Color, Offset, Rect, Transform as Affine};
    use incular_image::ImageHandle;
    use incular_rendering::{Canvas, CanvasImagePaint, FillRule, Paint, Path};
    use incular_widgets::CustomPaint;
    use std::sync::Arc;

    let Some(mut renderer) = renderer() else {
        return;
    };
    let paint = Paint::new()
        .color(Color::rgba(0, 0, 255, 255))
        .anti_alias(antialias);
    let blue = ImageHandle::from_rgba8(100, 100, [0, 0, 255, 255].repeat(10_000)).unwrap();
    let src = Rect::from_origin_size(Offset::ZERO, Size::new(100., 100.));
    let w = (logical.width * scale) as usize;
    let h = (logical.height * scale) as usize;
    let x0 = (w - crop_width) / 2;
    let y0 = (h - crop_width) / 2;
    let case_size = crop_width * crop_width;
    let mut differences = Vec::new();
    let cases = [
        (19., 45_f32, Offset::ZERO, 0.),
        (42., 17., Offset::new(0.25, 0.375), 0.),
        (28., 0., Offset::new(0.125, 0.625), -0.375),
        (100., 1., Offset::ZERO, 0.),
        (100., -1., Offset::ZERO, 0.),
    ];
    for (index, &(side, degrees, shift, skew)) in cases
        .iter()
        .take(if include_shallow { 5 } else { 3 })
        .enumerate()
    {
        let half = side / 2.;
        let rect = Rect::from_origin_size(Offset::new(-half, -half), Size::new(side, side));
        let center = Offset::new(logical.width * 0.5, logical.height * 0.5);
        let transform = Affine::translation(center + shift)
            .then(Affine::rotation(degrees.to_radians()))
            .then(Affine::from_coefficients([1., 0., skew, 1., 0., 0.]));
        for kind in ["rect", "path", "image"] {
            let mut canvas = Canvas::default();
            canvas.save_transform(transform);
            if kind == "path" {
                let mut path = Path::builder();
                path.move_to(rect.origin)
                    .line_to(Offset::new(half, -half))
                    .line_to(Offset::new(half, half))
                    .line_to(Offset::new(-half, half))
                    .close();
                canvas.draw_path(Arc::new(path.build()), &paint, FillRule::NonZero);
            } else if kind == "rect" {
                canvas.draw_rect(rect, &paint);
            } else {
                canvas.draw_image_rect(
                    blue.clone(),
                    src,
                    rect,
                    CanvasImagePaint {
                        is_anti_alias: antialias,
                        ..CanvasImagePaint::default()
                    },
                );
            }
            canvas.restore();
            let scene = RepaintBoundary::new(CustomPaint::new(logical, canvas.finish()));
            let mut tree = WidgetTree::new();
            let boundary = tree.mount(scene.into()).unwrap();
            let tessellations = renderer.counters().path_fill_tessellations;
            let image = capture_at_scale(&mut renderer, &mut tree, boundary, logical, scale);
            if !antialias && kind == "path" {
                assert_eq!(
                    renderer.counters().path_fill_tessellations,
                    tessellations,
                    "affine hard quad {index} should reuse the bounded scan"
                );
            }
            for (i, pixel) in image.as_chunks::<4>().0.iter().enumerate() {
                let (x, y) = (i % w, i / w);
                let alpha =
                    if (x0..x0 + crop_width).contains(&x) && (y0..y0 + crop_width).contains(&y) {
                        crops[index * case_size + (y - y0) * crop_width + (x - x0)]
                    } else {
                        0
                    };
                let expected = [0, 0, if alpha == 0 { 0 } else { 255 }, alpha];
                if *pixel != expected {
                    differences.push((index, kind, x, y, *pixel, expected));
                }
            }
        }
    }
    assert!(
        differences.is_empty(),
        "{} differences: {:?}",
        differences.len(),
        &differences[..differences.len().min(24)]
    );
}
