//! Image layout, painting, and replacement contracts.
//!
//! `Image` retains only a decoded handle plus sizing policy; layout sizes
//! from the intrinsic ratio, fit/alignment resolution happens in
//! `image_fit_rects` at paint time, and decoding/caching stay in
//! incular-image. Assertions use neutral render geometry.

use incular_config::Constraints;
use incular_core::{Color, Offset, Rect, Size};
use incular_image::ImageHandle;
use incular_rendering::{DisplayList, PaintCommand};
use incular_widgets::{
    FilterQuality, Image, Transform, Widget,
    internal::{ImageFit, ImageRepeat, WidgetTree},
};

fn handle(width: u32, height: u32) -> ImageHandle {
    let pixels = vec![255u8; (width * height * 4) as usize];
    ImageHandle::from_rgba8(width, height, pixels).expect("handle")
}

fn opaque(red: u8, green: u8, blue: u8) -> (u8, u8, u8, u8) {
    (red, green, blue, 255)
}

fn rgba_handle(
    width: u32,
    height: u32,
    (red, green, blue, alpha): (u8, u8, u8, u8),
) -> ImageHandle {
    let pixels: Vec<u8> = (0..width * height)
        .flat_map(|_| [red, green, blue, alpha])
        .collect();
    ImageHandle::from_rgba8(width, height, pixels).expect("handle")
}

fn layout(
    build: impl FnOnce() -> Widget,
    constraints: Constraints,
) -> (WidgetTree, incular_widgets::internal::ElementId) {
    let mut tree = WidgetTree::new();
    let root = tree.mount(build()).expect("mount");
    tree.layout(constraints).expect("layout");
    (tree, root)
}

fn bounds(tree: &WidgetTree, id: incular_widgets::internal::ElementId) -> (f32, f32, f32, f32) {
    let b = tree.element_bounds(id).expect("bounds");
    (b.origin.x, b.origin.y, b.size.width, b.size.height)
}

fn image_commands(list: &DisplayList) -> Vec<(Rect, Rect)> {
    list.expanded()
        .commands()
        .iter()
        .filter_map(|command| match command {
            PaintCommand::Image {
                source,
                destination,
                ..
            } => Some((*source, *destination)),
            _ => None,
        })
        .collect()
}

#[test]
fn image_sizes_from_intrinsic_ratio() {
    // 40x20 source measured under loose constraints keeps its ratio.
    let (tree, root) = layout(
        || Image::new(handle(40, 20)).into(),
        Constraints::loose(Size::new(100., 100.)),
    );
    assert_eq!(bounds(&tree, root), (0., 0., 40., 20.));

    // Width-only derives the height from the ratio.
    let (tree, root) = layout(
        || Image::new(handle(40, 20)).width(80.).into(),
        Constraints::loose(Size::new(200., 200.)),
    );
    assert_eq!(bounds(&tree, root), (0., 0., 80., 40.));

    // Height-only derives the width.
    let (tree, root) = layout(
        || Image::new(handle(40, 20)).height(40.).into(),
        Constraints::loose(Size::new(200., 200.)),
    );
    assert_eq!(bounds(&tree, root), (0., 0., 80., 40.));

    // Bounded constraints clamp the natural size.
    let (tree, root) = layout(
        || Image::new(handle(40, 20)).into(),
        Constraints::tight(Size::new(30., 30.)),
    );
    assert_eq!(bounds(&tree, root), (0., 0., 30., 30.));
}

#[test]
fn image_negative_dimensions_floor_to_zero() {
    // Negative dimensions floor at the descriptor like RawImage; they
    // must not panic later in layout.
    let (tree, root) = layout(
        || Image::new(handle(40, 20)).width(-5.).height(-9.).into(),
        Constraints::loose(Size::new(100., 100.)),
    );
    // A zero width with a zero height measures as the empty box.
    assert_eq!(bounds(&tree, root), (0., 0., 0., 0.));
}

#[test]
fn fit_modes_project_source_and_destination() {
    // 40x20 source in a 100x100 box per fit mode.
    let cases: &[(ImageFit, (u32, u32), Rect, Rect)] = &[
        // Fill stretches to the full box.
        (
            ImageFit::Fill,
            (40, 20),
            Rect::from_origin_size(Offset::ZERO, Size::new(40., 20.)),
            Rect::from_origin_size(Offset::ZERO, Size::new(100., 100.)),
        ),
        // Contain: scale 2.5 -> 100x50, centered vertically.
        (
            ImageFit::Contain,
            (40, 20),
            Rect::from_origin_size(Offset::ZERO, Size::new(40., 20.)),
            Rect::from_origin_size(Offset::new(0., 25.), Size::new(100., 50.)),
        ),
        // Cover: scale 5 -> 200x100; crop 20x20 centered in the 40-wide
        // source, so x = (40 - 20) / 2 = 10.
        (
            ImageFit::Cover,
            (40, 20),
            Rect::from_origin_size(Offset::new(10., 0.), Size::new(20., 20.)),
            Rect::from_origin_size(Offset::ZERO, Size::new(100., 100.)),
        ),
        // FitWidth: scale 2.5 -> 100x50.
        (
            ImageFit::FitWidth,
            (40, 20),
            Rect::from_origin_size(Offset::ZERO, Size::new(40., 20.)),
            Rect::from_origin_size(Offset::new(0., 25.), Size::new(100., 50.)),
        ),
        // FitHeight: scale 5, cropping the centered 20x20 source.
        (
            ImageFit::FitHeight,
            (40, 20),
            Rect::from_origin_size(Offset::new(10., 0.), Size::new(20., 20.)),
            Rect::from_origin_size(Offset::ZERO, Size::new(100., 100.)),
        ),
        // None: 1:1 source, centered.
        (
            ImageFit::None,
            (40, 20),
            Rect::from_origin_size(Offset::ZERO, Size::new(40., 20.)),
            Rect::from_origin_size(Offset::new(30., 40.), Size::new(40., 20.)),
        ),
        // Oversized None: crop and center at 1:1 instead of overflowing.
        (
            ImageFit::None,
            (140, 20),
            Rect::from_origin_size(Offset::new(20., 0.), Size::new(100., 20.)),
            Rect::from_origin_size(Offset::new(0., 40.), Size::new(100., 20.)),
        ),
        // ScaleDown never upscales: a small source stays 1:1 and centers.
        (
            ImageFit::ScaleDown,
            (40, 20),
            Rect::from_origin_size(Offset::ZERO, Size::new(40., 20.)),
            Rect::from_origin_size(Offset::new(30., 40.), Size::new(40., 20.)),
        ),
        // ScaleDown shrinks a large source as contain would.
        (
            ImageFit::ScaleDown,
            (400, 200),
            Rect::from_origin_size(Offset::ZERO, Size::new(400., 200.)),
            Rect::from_origin_size(Offset::new(0., 25.), Size::new(100., 50.)),
        ),
    ];
    for (fit, (sw, sh), source, destination) in cases {
        let (mut tree, _) = layout(
            || {
                Image::new(handle(*sw, *sh))
                    .width(100.)
                    .height(100.)
                    .fit(*fit)
                    .into()
            },
            Constraints::loose(Size::new(100., 100.)),
        );
        let commands = image_commands(&tree.paint());
        assert_eq!(commands.len(), 1, "{fit:?}");
        assert_eq!(commands[0], (*source, *destination), "{fit:?}");
    }
}

#[test]
fn alignment_moves_fitted_image_after_cached_paint() {
    // Contain leaves 50px of vertical slack; alignment moves the image.
    let build = |alignment| {
        Image::new(handle(40, 20))
            .width(100.)
            .height(100.)
            .fit(ImageFit::Contain)
            .alignment(alignment)
    };
    let mut tree = WidgetTree::new();
    let root = tree
        .mount(Widget::from(build(incular_config::Alignment::CENTER)))
        .expect("mount");
    tree.layout(Constraints::loose(Size::new(100., 100.)))
        .expect("layout");
    let centered = image_commands(&tree.paint())[0].1;

    tree.update(
        root,
        Widget::from(build(incular_config::Alignment::TOP_LEFT)),
    )
    .expect("realign after paint");
    tree.layout(Constraints::loose(Size::new(100., 100.)))
        .expect("layout");
    let top_left = image_commands(&tree.paint())[0].1;
    assert_eq!(centered.origin, Offset::new(0., 25.));
    assert_eq!(top_left.origin, Offset::ZERO);
    // A paint-only change must not re-run layout.
    let layouts = tree.diagnostics().layouts;
    tree.update(
        root,
        Widget::from(build(incular_config::Alignment::BOTTOM_RIGHT)),
    )
    .expect("realign again");
    tree.layout(Constraints::loose(Size::new(100., 100.)))
        .expect("layout");
    let bottom_right = image_commands(&tree.paint())[0].1;
    assert_eq!(bottom_right.origin, Offset::new(0., 50.));
    assert_eq!(tree.diagnostics().layouts, layouts);
}

#[test]
fn image_replacement_changes_intrinsic_size() {
    let mut tree = WidgetTree::new();
    let root = tree
        .mount(Image::new(handle(40, 20)).into())
        .expect("mount");
    tree.layout(Constraints::loose(Size::new(200., 200.)))
        .expect("layout");
    assert_eq!(bounds(&tree, root), (0., 0., 40., 20.));

    // Replacing with a differently shaped handle re-measures.
    tree.update(root, Image::new(handle(10, 50)).into())
        .expect("replace image");
    tree.layout(Constraints::loose(Size::new(200., 200.)))
        .expect("layout");
    assert_eq!(bounds(&tree, root), (0., 0., 10., 50.));
    assert_eq!(
        tree.element_bounds(root).expect("bounds").size,
        Size::new(10., 50.)
    );
}

#[test]
fn same_image_reapplication_bails_out() {
    let image = Image::new(handle(40, 20));
    let build = || Widget::from(image.clone());
    let mut tree = WidgetTree::new();
    let root = tree.mount(build()).expect("mount");
    tree.layout(Constraints::loose(Size::new(100., 100.)))
        .expect("layout");
    let _ = tree.paint();
    let before = tree.diagnostics();
    tree.update(root, build()).expect("reapply");
    tree.layout(Constraints::loose(Size::new(100., 100.)))
        .expect("layout");
    let _ = tree.paint();
    let after = tree.diagnostics();
    assert!(after.identical_child_bailouts > before.identical_child_bailouts);
    assert_eq!(after.layouts, before.layouts);
    assert_eq!(after.paints, before.paints);
    assert_eq!(after.composites, before.composites);
}

#[test]
fn raw_image_lowering_matches_direct_image() {
    use incular_widgets::RawImage;
    // RawImage lowers to the same retained Image as the direct descriptor
    // for the options it forwards (fit, repeat, width, height).
    let shared = handle(40, 20);
    let built = RawImage::new()
        .image(shared.clone())
        .width(80.)
        .height(40.)
        .fit(ImageFit::Cover)
        .repeat(ImageRepeat::RepeatX);
    let direct = Image::new(shared)
        .width(80.)
        .height(40.)
        .fit(ImageFit::Cover)
        .repeat(ImageRepeat::RepeatX);
    assert_eq!(Widget::from(built), Widget::from(direct));

    // A retained image without pixels still measures from explicit dimensions.
    let empty = Widget::from(RawImage::new().width(12.).height(9.));
    let (tree, root) = layout(|| empty, Constraints::loose(Size::new(100., 100.)));
    assert_eq!(bounds(&tree, root), (0., 0., 12., 9.));
}

#[test]
fn scale_maps_source_pixels_to_intrinsic_size() {
    // A 40x20 source at scale 2 reports 20x10 logical intrinsic size while
    // the handle (and therefore image identity) is unchanged.
    let shared = handle(40, 20);
    let (tree, root) = layout(
        || Image::new(shared.clone()).scale(2.).into(),
        Constraints::loose(Size::new(100., 100.)),
    );
    assert_eq!(bounds(&tree, root), (0., 0., 20., 10.));
    assert_eq!(root, tree.root().expect("root"));

    // Explicit width still wins over scale; height derives from ratio.
    let (tree, root) = layout(
        || Image::new(shared.clone()).scale(2.).width(80.).into(),
        Constraints::loose(Size::new(200., 200.)),
    );
    assert_eq!(bounds(&tree, root), (0., 0., 80., 40.));

    // Invalid scale (zero, negative, non-finite) falls back to 1.
    for bad in [0., -3., f32::NAN, f32::INFINITY] {
        let (tree, root) = layout(
            || Image::new(shared.clone()).scale(bad).into(),
            Constraints::loose(Size::new(200., 200.)),
        );
        assert_eq!(bounds(&tree, root), (0., 0., 40., 20.), "scale {bad}");
    }
}

#[test]
fn raw_image_scale_lowers_without_rebuilding_source() {
    use incular_widgets::RawImage;
    let shared = handle(40, 20);
    let built = RawImage::new().image(shared.clone()).scale(4.);
    let direct = Image::new(shared.clone()).scale(4.);
    assert_eq!(Widget::from(built), Widget::from(direct));

    // Changing scale is layout-only: no new decoded image, the paint
    // command keeps the same handle.
    let mut tree = WidgetTree::new();
    let root = tree
        .mount(Image::new(shared.clone()).scale(1.).into())
        .expect("mount");
    tree.layout(Constraints::loose(Size::new(200., 200.)))
        .expect("layout");
    let before = image_commands(&tree.paint())[0].1;
    assert_eq!(before.size, Size::new(40., 20.));

    let layouts = tree.diagnostics().layouts;
    tree.update(root, Image::new(shared.clone()).scale(2.).into())
        .expect("rescale");
    tree.layout(Constraints::loose(Size::new(200., 200.)))
        .expect("layout");
    assert_eq!(image_commands(&tree.paint())[0].1.size, Size::new(20., 10.));
    assert_eq!(tree.diagnostics().layouts, layouts + 1);
}

#[test]
fn raw_image_tint_uses_a_color_matrix_layer() {
    use incular_rendering::PaintCommand;
    use incular_widgets::RawImage;

    let mut tree = WidgetTree::new();
    tree.mount(
        RawImage::new()
            .image(handle(8, 8))
            .width(16.)
            .height(16.)
            .color(Color::rgba(255, 0, 0, 255))
            .into(),
    )
    .expect("mount");
    tree.layout(Constraints::loose(Size::new(16., 16.)))
        .expect("layout");
    // The tint is a retained color-filter layer, not a paint property, so
    // it is visible in the compositor tree and the image command is intact.
    assert!(
        tree.compositor_debug_tree().contains("ColorFilter"),
        "tint attaches a color-filter layer"
    );
    assert!(
        tree.paint()
            .expanded()
            .commands()
            .iter()
            .any(|command| matches!(command, PaintCommand::PushImageColorFilter { .. }))
    );

    // The attached filter is exactly the constant-color tint, not a
    // modulation: dark and colored sources flatten to the same filter.
    for source in [opaque(255, 255, 255), opaque(0, 0, 0), opaque(0, 255, 0)] {
        let mut tree = WidgetTree::new();
        tree.mount(
            RawImage::new()
                .image(rgba_handle(2, 2, source))
                .width(16.)
                .height(16.)
                .color(Color::rgba(255, 0, 0, 255))
                .into(),
        )
        .expect("mount");
        tree.layout(Constraints::loose(Size::new(16., 16.)))
            .expect("layout");
        let filter = tree
            .paint()
            .expanded()
            .commands()
            .iter()
            .find_map(|command| match command {
                PaintCommand::PushImageColorFilter { filter } => Some(**filter),
                _ => None,
            })
            .expect("tint filter for every source");
        assert_eq!(
            filter,
            incular_rendering::ColorFilter::tint(Color::rgba(255, 0, 0, 255)),
            "source {source:?} flattens through the same tint"
        );
    }

    // Transparent and partially transparent sources keep the layer: the
    // matrix gates coverage through alpha, so no special-casing applies.
    for alpha in [0, 128] {
        let mut tree = WidgetTree::new();
        tree.mount(
            RawImage::new()
                .image(rgba_handle(2, 2, (255, 255, 255, alpha)))
                .width(16.)
                .height(16.)
                .color(Color::rgba(255, 0, 0, 255))
                .into(),
        )
        .expect("mount");
        tree.layout(Constraints::loose(Size::new(16., 16.)))
            .expect("layout");
        assert!(
            tree.paint()
                .expanded()
                .commands()
                .iter()
                .any(|command| matches!(command, PaintCommand::PushImageColorFilter { .. })),
            "tint layer persists at alpha {alpha}"
        );
    }

    // No tint: no color-filter layer.
    let mut plain = WidgetTree::new();
    plain
        .mount(
            RawImage::new()
                .image(handle(8, 8))
                .width(16.)
                .height(16.)
                .into(),
        )
        .expect("mount");
    plain
        .layout(Constraints::loose(Size::new(16., 16.)))
        .expect("layout");
    assert!(
        !plain
            .paint()
            .expanded()
            .commands()
            .iter()
            .any(|command| matches!(command, PaintCommand::PushImageColorFilter { .. }))
    );
}

#[test]
fn image_icon_tint_and_scale_default() {
    use incular_rendering::PaintCommand;
    use incular_widgets::ImageIcon;
    let shared = handle(24, 24);
    // ImageIcon with tint wraps the square image in the color matrix.
    let mut tree = WidgetTree::new();
    tree.mount(
        ImageIcon::new(shared.clone())
            .size(32.)
            .color(Color::rgba(0, 128, 255, 255))
            .into(),
    )
    .expect("mount");
    tree.layout(Constraints::loose(Size::new(32., 32.)))
        .expect("layout");
    assert!(
        tree.paint()
            .expanded()
            .commands()
            .iter()
            .any(|command| matches!(command, PaintCommand::PushImageColorFilter { .. }))
    );
    // Explicitly original-colored ImageIcon stays a plain image.
    let mut plain = WidgetTree::new();
    plain
        .mount(
            ImageIcon::new(shared)
                .size(32.)
                .use_original_colors(true)
                .into(),
        )
        .expect("mount");
    plain
        .layout(Constraints::loose(Size::new(32., 32.)))
        .expect("layout");
    assert!(
        !plain
            .paint()
            .expanded()
            .commands()
            .iter()
            .any(|command| matches!(command, PaintCommand::PushImageColorFilter { .. }))
    );
}

#[test]
fn tint_replacement_updates_the_retained_filter() {
    use incular_rendering::PaintCommand;
    use incular_widgets::RawImage;
    let shared = handle(8, 8);
    let build = |color| {
        Widget::from(
            RawImage::new()
                .image(shared.clone())
                .width(16.)
                .height(16.)
                .color(color),
        )
    };
    let mut tree = WidgetTree::new();
    let root = tree
        .mount(build(Color::rgba(255, 0, 0, 255)))
        .expect("mount");
    tree.layout(Constraints::loose(Size::new(16., 16.)))
        .expect("layout");
    let _ = tree.paint();
    // Replacing the tint is compositor-only: the filter updates in place
    // and the image command survives.
    tree.update(root, build(Color::rgba(0, 0, 255, 255)))
        .expect("replace tint");
    tree.layout(Constraints::loose(Size::new(16., 16.)))
        .expect("layout");
    let changed = tree
        .update_compositor(std::time::Instant::now())
        .expect("compositor");
    assert!(changed.0);
    assert!(
        tree.paint()
            .expanded()
            .commands()
            .iter()
            .any(|command| matches!(command, PaintCommand::PushImageColorFilter { .. }))
    );
}

#[test]
fn repeat_tiles_within_bounds() {
    // A 20x20 image in a 50x50 box repeats on both axes.
    let mut tree = WidgetTree::new();
    tree.mount(
        Image::new(handle(20, 20))
            .width(50.)
            .height(50.)
            .fit(ImageFit::None)
            .repeat(ImageRepeat::Repeat)
            .into(),
    )
    .expect("mount");
    tree.layout(Constraints::loose(Size::new(50., 50.)))
        .expect("layout");
    let commands = image_commands(&tree.paint());
    assert!(commands.len() > 1, "repeat paints multiple tiles");
    for (_, destination) in &commands {
        assert!(destination.origin.x >= -20. && destination.origin.x <= 50.);
    }

    // NoRepeat paints exactly one destination.
    let mut tree = WidgetTree::new();
    tree.mount(
        Image::new(handle(20, 20))
            .width(50.)
            .height(50.)
            .fit(ImageFit::None)
            .repeat(ImageRepeat::NoRepeat)
            .into(),
    )
    .expect("mount");
    tree.layout(Constraints::loose(Size::new(50., 50.)))
        .expect("layout");
    assert_eq!(image_commands(&tree.paint()).len(), 1);
}

#[test]
fn transformed_image_geometry_follows_layout() {
    let mut tree = WidgetTree::new();
    let root = tree
        .mount(Transform::translation(Offset::new(10., 5.), Image::new(handle(40, 20))).into())
        .expect("mount");
    tree.layout(Constraints::loose(Size::new(200., 200.)))
        .expect("layout");
    // The image command carries the untransformed local rect; the world
    // transform is applied by the compositor. Element bounds already
    // include the translation, proving layout placed it at (10, 5).
    let command = image_commands(&tree.paint())[0];
    assert_eq!(command.1.size, Size::new(40., 20.));
    let child = tree.children(root).expect("child")[0];
    assert_eq!(bounds(&tree, child).0, 10.);
    assert_eq!(bounds(&tree, child).1, 5.);

    // Hit testing reaches the image under the translation.
    let hit = tree.hit_test(Offset::new(12., 7.)).expect("hit");
    assert!(tree.element_for_render(hit).is_some());
}

#[test]
fn filter_quality_selects_sampling() {
    for (quality, nearest) in [
        (FilterQuality::None, true),
        (FilterQuality::Low, false),
        (FilterQuality::Medium, false),
        (FilterQuality::High, false),
    ] {
        let mut tree = WidgetTree::new();
        tree.mount(
            Image::new(handle(8, 8))
                .width(16.)
                .height(16.)
                .filter_quality(quality)
                .into(),
        )
        .expect("mount");
        tree.layout(Constraints::loose(Size::new(16., 16.)))
            .expect("layout");
        let is_nearest = tree.paint().expanded().commands().iter().any(|command| {
            matches!(
                command,
                PaintCommand::Image {
                    sampling: incular_rendering::ImageSampling::Nearest,
                    ..
                }
            )
        });
        assert_eq!(is_nearest, nearest, "{quality:?}");
    }
    let _ = (Color::WHITE, ImageRepeat::NoRepeat);
}

#[test]
fn omitted_fit_scales_small_sources_down_and_centers_them() {
    // Flutter leaves `Image.fit` null; `paintImage` resolves it to
    // `BoxFit.scaleDown` without a center slice (decoration_image.dart:561),
    // so a 40x20 source in a 100x100 box keeps its intrinsic size.
    let (mut tree, root) = layout(
        || Image::new(handle(40, 20)).width(100.).height(100.).into(),
        Constraints::loose(Size::new(100., 100.)),
    );
    assert_eq!(bounds(&tree, root), (0., 0., 100., 100.));
    let painted = image_commands(&tree.paint());
    assert_eq!(painted.len(), 1);
    assert_eq!(
        painted[0].1,
        Rect::from_origin_size(Offset::new(30., 40.), Size::new(40., 20.))
    );

    // A larger source still scales down to fit, never up.
    let (mut tree, _) = layout(
        || Image::new(handle(400, 200)).width(100.).height(100.).into(),
        Constraints::loose(Size::new(100., 100.)),
    );
    let painted = image_commands(&tree.paint());
    assert_eq!(
        painted[0].1,
        Rect::from_origin_size(Offset::new(0., 25.), Size::new(100., 50.))
    );
}

#[test]
fn raw_image_invert_uses_flutter_bias_units_and_opacity_reaches_each_sample() {
    use incular_rendering::PaintCommand;
    use incular_widgets::RawImage;

    // Flutter's invertColors matrix is `ColorFilter.matrix` with 255 biases
    // (painting.dart): white becomes black, so the normalized bias is 1.
    let mut tree = WidgetTree::new();
    tree.mount(
        RawImage::new()
            .image(handle(8, 8))
            .width(16.)
            .height(16.)
            .invert_colors(true)
            .into(),
    )
    .expect("mount");
    tree.layout(Constraints::loose(Size::new(16., 16.)))
        .expect("layout");
    let filters: Vec<[f32; 20]> = tree
        .paint()
        .expanded()
        .commands()
        .iter()
        .filter_map(|command| match command {
            PaintCommand::PushImageColorFilter { filter } => Some(filter.to_matrix()),
            _ => None,
        })
        .collect();
    assert_eq!(filters.len(), 1, "one invert stage");
    let matrix = filters[0];
    for row in 0..3 {
        assert_eq!(matrix[row * 5 + row], -1.);
        assert!((matrix[row * 5 + 4] - 1.).abs() < 1e-6, "255 / 255");
    }

    // Paint alpha is applied to each source sample, not a group fade.
    let mut tree = WidgetTree::new();
    tree.mount(
        RawImage::new()
            .image(handle(8, 8))
            .width(16.)
            .height(16.)
            .opacity(0.5)
            .into(),
    )
    .expect("mount");
    tree.layout(Constraints::loose(Size::new(16., 16.)))
        .expect("layout");
    assert!(
        tree.compositor_debug_tree().contains("Opacity"),
        "retained paint opacity owns its own stage"
    );
    assert!(
        tree.paint()
            .expanded()
            .commands()
            .iter()
            .any(|command| matches!(
                command, PaintCommand::PushImageOpacity { alpha } if *alpha == 0.5
            ))
    );
    assert!(
        tree.paint()
            .expanded()
            .commands()
            .iter()
            .any(|command| matches!(command, PaintCommand::Image { .. })),
        "the image command is still emitted"
    );
}

#[test]
fn raw_image_alignment_positions_the_fitted_image() {
    use incular_widgets::RawImage;

    // Contain leaves 50 px of vertical slack in a 100 x 100 box; BOTTOM_RIGHT
    // places the 100 x 50 image at the bottom.
    let mut tree = WidgetTree::new();
    tree.mount(
        RawImage::new()
            .image(handle(40, 20))
            .width(100.)
            .height(100.)
            .fit(ImageFit::Contain)
            .alignment(incular_config::Alignment::BOTTOM_RIGHT)
            .into(),
    )
    .expect("mount");
    tree.layout(Constraints::loose(Size::new(100., 100.)))
        .expect("layout");
    assert_eq!(
        image_commands(&tree.paint())[0].1.origin,
        Offset::new(0., 50.)
    );
}

#[test]
fn scaled_pixels_are_fitted_in_logical_units_even_with_explicit_bounds() {
    // At scale 2, a 40x20-pixel image occupies 20x10 logical units. Test
    // all pixels are used in a large box and the right pixel crop in a
    // smaller box independent of widget size and fit.
    let source = handle(40, 20);
    for (fit, bounds, crop, local) in [
        (
            None,
            Size::new(100., 100.),
            Rect::from_origin_size(Offset::ZERO, Size::new(40., 20.)),
            Rect::from_origin_size(Offset::new(40., 45.), Size::new(20., 10.)),
        ),
        (
            Some(ImageFit::None),
            Size::new(10., 20.),
            Rect::from_origin_size(Offset::new(10., 0.), Size::new(20., 20.)),
            Rect::from_origin_size(Offset::new(0., 5.), Size::new(10., 10.)),
        ),
    ] {
        let (mut tree, _) = layout(
            || {
                let mut image = Image::new(source.clone())
                    .scale(2.)
                    .width(bounds.width)
                    .height(bounds.height);
                if let Some(fit) = fit {
                    image = image.fit(fit);
                }
                image.into()
            },
            Constraints::tight(bounds),
        );
        assert_eq!(image_commands(&tree.paint()), [(crop, local)], "{fit:?}");
    }
}

#[test]
fn repeating_image_clips_partial_tiles_and_elides_an_unneeded_clip() {
    let source = handle(20, 20);
    for (size, repeat, x, y) in [
        (
            50.,
            ImageRepeat::Repeat,
            &[-5., 15., 35.][..],
            &[-5., 15., 35.][..],
        ),
        (50., ImageRepeat::RepeatX, &[-5., 15., 35.][..], &[15.][..]),
        (50., ImageRepeat::RepeatY, &[15.][..], &[-5., 15., 35.][..]),
        (20., ImageRepeat::Repeat, &[0.][..], &[0.][..]),
    ] {
        let bounds = Size::new(size, size);
        let (mut tree, _) = layout(
            || {
                Image::new(source.clone())
                    .width(size)
                    .height(size)
                    .fit(ImageFit::None)
                    .repeat(repeat)
                    .into()
            },
            Constraints::tight(bounds),
        );
        let canvas = tree.paint();
        let mut clip_depth = 0;
        let mut clips = 0;
        let mut offsets = Vec::new();
        for command in canvas.expanded().commands() {
            match command {
                PaintCommand::PushClipRRect {
                    rrect, coverage, ..
                } => {
                    assert_eq!(rrect.rect, Rect::from_origin_size(Offset::ZERO, bounds));
                    assert_eq!(rrect.radii, incular_rendering::CornerRadii::ZERO);
                    assert_eq!(*coverage, incular_rendering::ClipCoverage::AntiAlias);
                    clips += 1;
                    clip_depth += 1;
                }
                PaintCommand::PopClip => clip_depth -= 1,
                PaintCommand::Image { destination, .. } => {
                    assert_eq!(clip_depth, i32::from(size != 20.), "{repeat:?}");
                    assert_eq!(destination.size, Size::new(20., 20.));
                    offsets.push(destination.origin);
                }
                _ => {}
            }
        }
        assert_eq!(clip_depth, 0);
        assert_eq!(clips, usize::from(size != 20.));
        assert_eq!(offsets.len(), x.len() * y.len());
        for &x in x {
            for &y in y {
                assert!(
                    offsets.contains(&Offset::new(x, y)),
                    "{repeat:?}, ({x}, {y})"
                );
            }
        }
    }
}

fn frame_raw_image(tree: &mut WidgetTree) -> DisplayList {
    tree.layout(Constraints::tight(Size::new(10., 10.)))
        .expect("layout");
    tree.update_compositor(incular_core::time::Instant::now())
        .expect("composite");
    tree.paint()
}

// Pinned rendering/image_test.dart:229 and :246. Flutter counts its two
// native handle wrappers; Rust's weak handle observes actual image lifetime.
#[test]
fn raw_image_same_asset_preserves_retention_and_clear_releases_its_handle() {
    use incular_widgets::RawImage;

    let image = handle(10, 10);
    let weak = image.downgrade();
    let mut tree = WidgetTree::new();
    let id = tree
        .mount(RawImage::new().image(image.clone()).into())
        .expect("mount");
    let render = tree.render_id(id).expect("image render");
    let initial = frame_raw_image(&mut tree);
    assert_eq!(image_commands(&initial).len(), 1);
    let before = tree.diagnostics();

    // A fresh declarative clone of the same decoded resource, then the very
    // same configuration object offered twice.
    let equal: Widget = RawImage::new().image(image.clone()).into();
    for reused in [equal.clone(), equal] {
        tree.update(id, reused).expect("reapply image");
        assert!(initial.shares_buffer(&frame_raw_image(&mut tree)));
        assert_eq!(tree.render_id(id), Some(render));
        assert_eq!(tree.diagnostics().layouts, before.layouts);
        assert_eq!(tree.diagnostics().paints, before.paints);
    }
    drop(initial);
    tree.update(id, RawImage::new().into())
        .expect("clear image");
    assert_eq!(tree.render_id(id), Some(render));
    assert!(image_commands(&frame_raw_image(&mut tree)).is_empty());
    assert!(matches!(
        tree.render_object_kind(render),
        Some(incular_widgets::internal::RenderKind::Image { image: None, .. })
    ));
    assert!(!weak.is_dropped(), "caller still owns an image handle");
    drop(image);
    assert!(
        weak.is_dropped(),
        "neither the tree nor its cached picture may hold the cleared image"
    );
}

// Pinned rendering/image_test.dart:264. A caller's independent display list
// would own its own strong handle; this is solely the tree's lifetime.
#[test]
fn raw_image_tree_disposal_releases_retained_pixels() {
    use incular_widgets::{RawImage, SizedBox};

    for remove_while_mounted in [false, true] {
        let image = handle(10, 10);
        let weak = image.downgrade();
        let mut tree = WidgetTree::new();
        let element = tree
            .mount(RawImage::new().image(image.clone()).into())
            .expect("mount");
        let render = tree.render_id(element).unwrap();
        let snapshot = frame_raw_image(&mut tree);
        assert_eq!(image_commands(&snapshot).len(), 1);
        drop(image);
        assert!(!weak.is_dropped());

        if remove_while_mounted {
            tree.mount(SizedBox::shrink().into()).unwrap();
            assert!(tree.render_object_kind(render).is_none());
            assert!(image_commands(&frame_raw_image(&mut tree)).is_empty());
            assert!(
                !weak.is_dropped(),
                "the published snapshot still owns its source"
            );
            drop(snapshot);
            assert!(
                weak.is_dropped(),
                "the live tree no longer owns the removed image"
            );
        } else {
            drop(snapshot);
            assert!(
                !weak.is_dropped(),
                "the mounted render still owns its image"
            );
            drop(tree);
            assert!(weak.is_dropped());
        }
    }
}

#[test]
fn raw_image_no_handle_tightens_only_the_specified_axes() {
    use incular_widgets::RawImage;
    for (width, height, limit, expected) in [
        (None, None, 100., Size::new(25., 25.)),
        (Some(50.), None, 100., Size::new(50., 25.)),
        (None, Some(50.), 100., Size::new(25., 50.)),
        (Some(100.), Some(100.), 75., Size::new(75., 75.)),
    ] {
        let mut image = RawImage::new();
        if let Some(width) = width {
            image = image.width(width);
        }
        if let Some(height) = height {
            image = image.height(height);
        }
        let (mut tree, id) = layout(|| image.into(), Constraints::new(25., limit, 25., limit));
        let render = tree.render_id(id).expect("render image");
        assert_eq!(tree.render_size(render), Some(expected));
        assert!(image_commands(&tree.paint()).is_empty());
    }
}

#[test]
fn raw_image_keeps_aspect_ratio_until_parent_limits_conflict() {
    use incular_widgets::RawImage;
    for ((width, height), limits, expected) in [
        ((10, 10), [25., 100., 25., 100.], (25., 25.)),
        ((20, 10), [5., 100., 30., 100.], (60., 30.)),
        ((10, 20), [50., 75., 5., 75.], (50., 75.)),
        ((20, 10), [5., 100., 5., 100.], (20., 10.)),
        ((20, 10), [5., 16., 5., 16.], (16., 8.)),
        ((10, 20), [5., 16., 5., 16.], (8., 16.)),
        ((10, 10), [4., 8., 4., 8.], (8., 8.)),
        ((20, 10), [20., 30., 20., 30.], (30., 20.)),
        ((10, 20), [20., 30., 20., 30.], (20., 30.)),
    ] {
        let [min_width, max_width, min_height, max_height] = limits;
        let constraints = Constraints::new(min_width, max_width, min_height, max_height);
        let image = handle(width, height);
        let (mut tree, id) = layout(|| RawImage::new().image(image.clone()).into(), constraints);
        let render = tree.render_id(id).expect("render image");
        assert_eq!(
            tree.render_size(render),
            Some(Size::new(expected.0, expected.1))
        );
        if expected == (25., 25.) {
            use incular_rendering::ImageSampling;
            use incular_widgets::{Alignment, internal::RenderKind};
            assert!(matches!(
                tree.render_object_kind(render),
                Some(RenderKind::Image {
                    alignment: Alignment::CENTER,
                    sampling: ImageSampling::LinearMipmap,
                    ..
                })
            ));
            assert_eq!(tree.render_needs_paint(render), Some(true));
            let paint = tree.paint();
            assert_eq!(
                image_commands(&paint),
                [(
                    Rect::from_origin_size(Offset::ZERO, Size::new(10., 10.)),
                    Rect::from_origin_size(Offset::new(7.5, 7.5), Size::new(10., 10.)),
                )]
            );
            assert!(paint.expanded().commands().iter().any(|op| matches!(op,
                PaintCommand::Image { image: drawn, .. } if drawn == &image)));
            assert!(!paint.expanded().commands().iter().any(|op| matches!(
                op,
                PaintCommand::PushColorFilter { .. } | PaintCommand::PushImageColorFilter { .. }
            )));
        }
    }
}

#[test]
fn raw_image_only_remeasures_source_replacements_that_can_change_size() {
    use incular_widgets::RawImage;
    let a = handle(10, 10);
    let same = handle(10, 10);
    let different = handle(20, 10);
    let mut tree = WidgetTree::new();
    let root = tree
        .mount(RawImage::new().image(a.clone()).into())
        .expect("mount");
    let id = tree.render_id(root).expect("raw image render");
    let constraints = Constraints::loose(Size::new(100., 100.));
    let commit_frame = |tree: &mut WidgetTree, expected: Option<&ImageHandle>, size, remeasure| {
        let before = tree.diagnostics();
        tree.layout(constraints).expect("layout");
        tree.update_compositor(incular_core::time::Instant::now())
            .expect("composite");
        let display = tree.paint();
        let painted: Vec<_> = display
            .expanded()
            .commands()
            .iter()
            .filter_map(|command| match command {
                PaintCommand::Image { image, .. } => Some(image.id()),
                _ => None,
            })
            .collect();
        assert_eq!(
            painted,
            expected
                .map(ImageHandle::id)
                .into_iter()
                .collect::<Vec<_>>()
        );
        assert_eq!(tree.render_id(root), Some(id));
        assert_eq!(tree.render_size(id), Some(size));
        assert_eq!(tree.diagnostics().layouts - before.layouts, remeasure);
        assert_eq!(tree.diagnostics().paints - before.paints, 1);
    };
    commit_frame(&mut tree, Some(&a), Size::new(10., 10.), 1);

    tree.update(root, RawImage::new().image(same.clone()).into())
        .expect("same-size update");
    commit_frame(&mut tree, Some(&same), Size::new(10., 10.), 0);

    tree.update(root, RawImage::new().image(different.clone()).into())
        .expect("different-sized update");
    commit_frame(&mut tree, Some(&different), Size::new(20., 10.), 1);

    let fixed = || RawImage::new().width(24.).height(18.);
    tree.update(root, fixed().image(a.clone()).into())
        .expect("explicit size");
    commit_frame(&mut tree, Some(&a), Size::new(24., 18.), 1);

    tree.update(root, fixed().image(different.clone()).into())
        .expect("fixed-size image update");
    commit_frame(&mut tree, Some(&different), Size::new(24., 18.), 0);
    tree.update(root, fixed().into())
        .expect("clear fixed-size image");
    commit_frame(&mut tree, None, Size::new(24., 18.), 0);
    tree.update(root, fixed().image(a.clone()).into())
        .expect("restore fixed-size image");
    commit_frame(&mut tree, Some(&a), Size::new(24., 18.), 0);
}

#[test]
fn raw_image_hits_the_half_open_layout_box_even_when_it_has_no_pixels() {
    use incular_widgets::RawImage;
    for image in [None, Some(handle(4, 4))] {
        let raw = |width| {
            let raw = RawImage::new().width(width).height(10.);
            if let Some(image) = &image {
                raw.image(image.clone())
            } else {
                raw
            }
        };
        let (mut tree, root) = layout(
            || raw(20.).into(),
            Constraints::loose(Size::new(100., 100.)),
        );
        let id = tree.render_id(root).expect("raw image render");
        assert_eq!(tree.hit_test(Offset::ZERO), Some(id));
        assert_eq!(tree.hit_test(Offset::new(19.999, 9.999)), Some(id));
        assert_eq!(tree.hit_test(Offset::new(20., 5.)), None);
        assert_eq!(tree.hit_test(Offset::new(5., 10.)), None);
        assert_eq!(tree.hit_test(Offset::new(-0.001, 5.)), None);
        tree.update(root, raw(0.).into()).expect("zero width");
        tree.layout(Constraints::loose(Size::new(100., 100.)))
            .expect("layout zero width");
        assert_eq!(tree.hit_test(Offset::new(0., 5.)), None);
    }
}

#[test]
fn image_info_scale_remeasures_the_original_render_without_replacing_the_pixels() {
    use incular_image::ImageInfo;
    use incular_widgets::RawImage;

    let original = handle(20, 10);
    let make = |scale, label| {
        RawImage::from_image_info(
            ImageInfo::new(original.clone())
                .with_scale(scale)
                .with_debug_label(label),
        )
        .into()
    };
    let constraints = Constraints::loose(Size::new(100., 100.));
    let (mut tree, root) = layout(|| make(1., "original"), constraints);
    let render = tree.render_id(root).unwrap();
    let full = Rect::from_origin_size(Offset::ZERO, Size::new(20., 10.));

    for (scale, label, size) in [
        (1., "native pixels", Size::new(20., 10.)),
        (2., "2x image", Size::new(10., 5.)),
        (2., "different debug label", Size::new(10., 5.)),
        (1., "restored", Size::new(20., 10.)),
    ] {
        tree.update(root, make(scale, label)).unwrap();
        tree.layout(constraints).unwrap();
        assert_eq!(tree.render_id(root), Some(render));
        assert_eq!(tree.render_size(render), Some(size));
        let Some(incular_widgets::internal::RenderKind::Image {
            debug_image_label, ..
        }) = tree.render_object_kind(render)
        else {
            panic!("retained raw image");
        };
        assert_eq!(debug_image_label.as_deref(), Some(label));
        let painted = tree.paint();
        assert_eq!(
            image_commands(&painted),
            [(full, Rect::from_origin_size(Offset::ZERO, size))]
        );
        assert!(painted.expanded().commands().iter().any(|command| {
            matches!(command, PaintCommand::Image { image, .. } if image.id() == original.id())
        }));
    }
}

#[test]
fn raw_image_keeps_the_configured_color_blend_mode_without_an_image_or_tint() {
    use incular_rendering::{BlendMode, ColorFilter};
    use incular_widgets::{RawImage, internal::RenderKind};

    let initial = RawImage::new();
    assert_eq!(initial.get_color_blend_mode(), None);
    let bounds = Constraints::tight(Size::new(10., 10.));
    let (mut tree, root) = layout(|| initial.into(), bounds);
    let render = tree.render_id(root).unwrap();
    let configured = |tree: &WidgetTree| {
        let Some(RenderKind::Image { source_effects, .. }) = tree.render_object_kind(render) else {
            panic!("RawImage must retain its render, including before it has pixels");
        };
        source_effects.color_blend_mode()
    };
    assert_eq!(configured(&tree), None);

    let explicit = RawImage::new().color_blend_mode(BlendMode::Color);
    assert_eq!(explicit.get_color_blend_mode(), Some(BlendMode::Color));
    tree.update(root, explicit.clone().into()).unwrap();
    tree.layout(bounds).unwrap();
    assert_eq!(tree.render_id(root), Some(render));
    assert_eq!(configured(&tree), Some(BlendMode::Color));
    assert!(image_commands(&tree.paint()).is_empty());

    // Loading a tint and image uses the explicit mode rather than the
    // default tint mode or an unrelated destination blend.
    let color = Color::rgba(40, 80, 120, 255);
    tree.update(root, explicit.image(handle(10, 10)).color(color).into())
        .unwrap();
    tree.layout(bounds).unwrap();
    assert!(tree.paint().expanded().commands().iter().any(|command| {
        matches!(command, PaintCommand::PushImageColorFilter { filter }
            if **filter == ColorFilter::blend(color, BlendMode::Color))
    }));
    assert_eq!(configured(&tree), Some(BlendMode::Color));

    tree.update(root, RawImage::new().into()).unwrap();
    tree.layout(bounds).unwrap();
    assert_eq!(tree.render_id(root), Some(render));
    assert_eq!(configured(&tree), None);
}
