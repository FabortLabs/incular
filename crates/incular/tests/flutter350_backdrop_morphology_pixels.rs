#![cfg(all(feature = "vulkan", any(target_os = "linux", target_os = "windows")))]

use incular_config::{Constraints, TextDirection};
use incular_core::{Color, Offset, Rect, Size, time::Instant};
use incular_rendering::ImageFilter;
use incular_wgpu::WgpuRenderer;
use incular_widgets::{
    BackdropFilter, ClipRect, ColoredBox, Directionality, Positioned, RepaintBoundary, SizedBox,
    Stack, StackFit, Widget, internal::WidgetTree,
};

#[test]
fn backdrop_gaussian_follows_scale_and_quarter_turns_on_both_lowerings() {
    use incular_config::Alignment;
    use incular_rendering::{BlendMode, GaussianBlur, TileMode};
    use incular_widgets::Transform;

    let io = tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap();
    let mut renderer = io.block_on(WgpuRenderer::new_headless()).unwrap();
    let extent = Size::new(64., 64.);
    let mut tree = WidgetTree::new();
    let mut root = None;
    let mut profile = |scale, sigma, configured, vertical, quarter: i8| {
        let (scale_x, scale_y) = if vertical { (1., scale) } else { (scale, 1.) };
        let (sigma_x, sigma_y) = if vertical != (quarter != 0) {
            (0., sigma)
        } else {
            (sigma, 0.)
        };
        let empty = SizedBox::expand();
        let filter = if configured {
            BackdropFilter::image_filter(
                ImageFilter::blur_with_tile_mode(sigma_x, sigma_y, TileMode::Decal),
                empty,
            )
            .unwrap()
        } else {
            BackdropFilter::new(GaussianBlur::new(sigma_x, sigma_y), empty)
        }
        .blend_mode(BlendMode::Src);
        let transformed = if quarter == 0 {
            Transform::scale_non_uniform(scale_x, scale_y, filter).alignment(Alignment::TOP_LEFT)
        } else {
            Transform::rotation(f32::from(quarter) * std::f32::consts::FRAC_PI_2, filter)
        };
        let red = Positioned::new(Widget::box_(extent, Color::from_argb32(0xffff0000)))
            .left(0.)
            .top(0.);
        let red = if vertical {
            red.right(0.).height(32.)
        } else {
            red.bottom(0.).width(32.)
        };
        let scene = Stack::new([
            Widget::box_(extent, Color::from_argb32(0xff0000ff)),
            red.into(),
            ClipRect::new(transformed).into(),
        ])
        .fit(StackFit::Expand);
        let scene = RepaintBoundary::new(scene).into();
        let boundary = if let Some(boundary) = root {
            tree.update(boundary, scene).unwrap();
            boundary
        } else {
            let boundary = tree.mount(scene).unwrap();
            root = Some(boundary);
            boundary
        };
        tree.layout(Constraints::tight(extent)).unwrap();
        tree.update_compositor(Instant::now()).unwrap();
        let _ = tree.paint();
        let snapshot = tree
            .record_repaint_boundary_for_image(boundary, 1.)
            .unwrap();
        let frame = renderer.capture_layer_image(&snapshot).unwrap();
        (22..42)
            .map(|i| {
                let (x, y) = if vertical { (20, i) } else { (i, 20) };
                frame.rgba8[(y * 64 + x) * 4]
            })
            .collect::<Vec<_>>()
    };
    for configured in [false, true] {
        for vertical in [false, true] {
            let base = profile(1., 2., configured, vertical, 0);
            let explicit = profile(1., 4., configured, vertical, 0);
            assert_ne!(base, explicit, "the control blur widths must differ");
            let scaled = profile(2., 2., configured, vertical, 0);
            assert_eq!(
                scaled, explicit,
                "configured={configured}, vertical={vertical}"
            );
            for quarter in [1, -1] {
                let rotated = profile(1., 4., configured, vertical, quarter);
                assert_eq!(
                    rotated, explicit,
                    "configured={configured}, vertical={vertical}, quarter={quarter}"
                );
            }
        }
    }
}

#[test]
fn diagonal_backdrop_blur_follows_the_filter_axis() {
    check_diagonal_backdrop_placement(false);
}

#[test]
fn bounded_diagonal_backdrop_blur_uses_both_target_axes() {
    check_diagonal_backdrop_placement(true);
}

fn check_diagonal_backdrop_placement(bounded: bool) {
    use incular_config::Alignment;
    use incular_core::Transform as Affine;
    use incular_rendering::{BlendMode, GaussianBlur, TileMode};
    use incular_widgets::Transform;

    let io = tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap();
    let mut renderer = io.block_on(WgpuRenderer::new_headless()).unwrap();
    let extent = Size::new(48., 48.);
    let mut tree = WidgetTree::new();
    let mut retained = None;
    let mut capture = |angle, sigma_x, sigma_y, configured, clipped, shear| {
        let filter = if bounded {
            BackdropFilter::image_filter(
                ImageFilter::bounded_blur(
                    sigma_x,
                    sigma_y,
                    Rect::from_origin_size(Offset::new(21., 21.), Size::new(6., 6.)),
                ),
                SizedBox::expand(),
            )
            .unwrap()
        } else if configured {
            BackdropFilter::image_filter(
                ImageFilter::blur_with_tile_mode(sigma_x, sigma_y, TileMode::Decal),
                SizedBox::expand(),
            )
            .unwrap()
        } else {
            BackdropFilter::new(GaussianBlur::new(sigma_x, sigma_y), SizedBox::expand())
        }
        .blend_mode(BlendMode::Src);
        let placement = if shear == 0. {
            Transform::rotation(angle, filter)
        } else {
            Transform::new(
                Affine::from_coefficients([1., 0., shear, 1., 0., 0.]),
                filter,
            )
            .alignment(Alignment::CENTER)
        };
        let effect = ClipRect::new(placement);
        let effect = if clipped {
            Positioned::new(effect)
                .left(26.)
                .top(26.)
                .width(8.)
                .height(8.)
                .into()
        } else {
            effect.into()
        };
        let scene = RepaintBoundary::new(
            Stack::new([
                Widget::box_(extent, Color::BLACK),
                Positioned::new(Widget::box_(
                    Size::new(4., 4.),
                    Color::from_argb32(0xffff0000),
                ))
                .left(22.)
                .top(22.)
                .width(4.)
                .height(4.)
                .into(),
                effect,
            ])
            .fit(StackFit::Expand),
        )
        .into();
        let root = if let Some(root) = retained {
            tree.update(root, scene).unwrap();
            root
        } else {
            let root = tree.mount(scene).unwrap();
            retained = Some(root);
            root
        };
        tree.layout(Constraints::tight(extent)).unwrap();
        tree.update_compositor(Instant::now()).unwrap();
        let _ = tree.paint();
        let snapshot = tree.record_repaint_boundary_for_image(root, 1.).unwrap();
        let frame = renderer.capture_layer_image(&snapshot).unwrap();
        [
            (23, 23),
            (19, 19),
            (28, 28),
            (19, 28),
            (28, 19),
            (19, 23),
            (28, 23),
            (21, 26),
            (27, 28),
            (20, 19),
            (20, 28),
            (27, 19),
            (33, 33),
            (14, 14),
            (33, 14),
            (14, 33),
        ]
        .map(|(x, y)| frame.rgba8[(y * 48 + x) * 4])
    };
    let angle = std::f32::consts::FRAC_PI_4;
    if bounded {
        assert_eq!(&capture(0., 4., 0., true, false, 0.)[1..5], &[0; 4]);
        let diagonal = capture(angle, 4., 0., true, false, 0.);
        assert!(diagonal[1..5].iter().all(|&red| red > 0), "{diagonal:?}");
        assert_eq!(capture(-angle, 4., 0., true, false, 0.), diagonal);
        assert_eq!(&capture(angle, 4., 4., true, false, 0.)[1..5], &[0; 4]);
        return;
    }
    for configured in [false, true] {
        let flat = capture(0., 4., 0., configured, false, 0.);
        assert_eq!(&flat[1..5], &[0, 0, 0, 0]);
        let diagonal = capture(angle, 4., 0., configured, false, 0.);
        assert!(diagonal[1] >= 25 && diagonal[2] >= 25, "{diagonal:?}");
        assert_eq!(&diagonal[3..5], &[0, 0]);
        let reversed = capture(-angle, 4., 0., configured, false, 0.);
        let local_y = capture(angle, 0., 4., configured, false, 0.);
        assert_eq!(reversed, local_y);
        assert_eq!(reversed[1], 0);
        assert!(reversed[3] >= 25, "{reversed:?}");
        let dual = capture(angle, 4., 2., configured, false, 0.);
        assert!(dual[7] > diagonal[7] && dual[1] > 15, "{dual:?}");
        let clipped = capture(angle, 4., 0., configured, true, 0.);
        assert_eq!(clipped[0], 255);
        assert!(
            clipped[2] >= 25 && clipped[2].abs_diff(diagonal[2]) <= 12,
            "{clipped:?}"
        );
        let sheared = capture(0., 0., 4., configured, false, 0.75);
        assert!(sheared[8] > 20 && sheared[9] > 20, "{sheared:?}");
        assert_eq!(&sheared[3..5], &[0, 0]);
        let dual_shear = capture(0., 2., 4., configured, false, 0.75);
        assert!(
            u16::from(dual_shear[8]) > u16::from(dual_shear[10]) + 10,
            "{dual_shear:?}"
        );
        assert!(
            u16::from(dual_shear[9]) > u16::from(dual_shear[11]) + 10,
            "{dual_shear:?}"
        );
        let wide = capture(angle, 18., 0., configured, false, 0.);
        assert!(wide[12] > 5 && wide[13] > 5, "{wide:?}");
        assert_eq!(&wide[14..16], &[0, 0]);
        let wide_dual = capture(angle, 18., 12., configured, false, 0.);
        assert!(wide_dual[14] > 0 && wide_dual[15] > 0, "{wide_dual:?}");
        let wide_clipped = capture(angle, 18., 0., configured, true, 0.);
        assert_eq!(wide_clipped[0], 255);
        assert!(wide_clipped[2] > 5, "{wide_clipped:?}");
    }
}

#[test]
fn omitted_backdrop_blur_mirrors_at_the_target_edge() {
    use incular_rendering::{BlendMode, GaussianBlur, ImageFilterConfig, TileMode};

    let io = tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap();
    let mut renderer = io.block_on(WgpuRenderer::new_headless()).unwrap();
    let extent = Size::new(24., 16.);
    let mut tree = WidgetTree::new();
    let mut root = None;
    let mut capture = |tile_mode, configured| {
        let child = SizedBox::expand();
        let filter = match (tile_mode, configured) {
            (Some(mode), _) => {
                BackdropFilter::image_filter(ImageFilter::blur_with_tile_mode(4., 0., mode), child)
                    .unwrap()
            }
            (None, true) => BackdropFilter::filter_config(
                ImageFilterConfig::new(ImageFilter::blur(4., 0.)),
                child,
            )
            .unwrap(),
            (None, false) => BackdropFilter::new(GaussianBlur::new(4., 0.), child),
        }
        .blend_mode(BlendMode::Src);
        let scene = RepaintBoundary::new(
            Stack::new([
                Widget::box_(extent, Color::from_argb32(0xff0000ff)),
                Positioned::new(Widget::box_(extent, Color::from_argb32(0xffff0000)))
                    .left(0.)
                    .top(0.)
                    .bottom(0.)
                    .width(3.)
                    .into(),
                ClipRect::new(filter).into(),
            ])
            .fit(StackFit::Expand),
        )
        .into();
        let boundary = if let Some(existing) = root {
            tree.update(existing, scene).unwrap();
            existing
        } else {
            let fresh = tree.mount(scene).unwrap();
            root = Some(fresh);
            fresh
        };
        tree.layout(Constraints::tight(extent)).unwrap();
        tree.update_compositor(Instant::now()).unwrap();
        let _ = tree.paint();
        let snapshot = tree
            .record_repaint_boundary_for_image(boundary, 1.)
            .unwrap();
        renderer.capture_layer_image(&snapshot).unwrap().rgba8
    };
    let mirror = capture(Some(TileMode::Mirror), true);
    let decal = capture(Some(TileMode::Decal), true);
    let clamp = capture(Some(TileMode::Clamp), true);
    let edge = 8 * 24 * 4;
    assert_eq!(mirror[edge + 3], 255);
    assert!(decal[edge + 3] < 255);
    assert_ne!(&mirror[edge..edge + 4], &clamp[edge..edge + 4]);
    for configured in [false, true] {
        let omitted = capture(None, configured);
        assert_eq!(
            &omitted[edge..edge + 4],
            &mirror[edge..edge + 4],
            "configured={configured}"
        );
        assert!(
            omitted == mirror,
            "outside the first edge pixel for configured={configured}"
        );
    }
}

#[test]
fn backdrop_morphology_samples_the_backdrop_then_clips_the_new_result() {
    let io = tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap();
    let mut renderer = io.block_on(WgpuRenderer::new_headless()).unwrap();
    let extent = Size::new(16., 14.);
    for dilate in [true, false] {
        let filter = if dilate {
            ImageFilter::dilate(2., 1.)
        } else {
            ImageFilter::erode(2., 1.)
        };
        let filter = BackdropFilter::image_filter(filter, SizedBox::new()).unwrap();
        let root = Stack::new([
            Widget::box_(extent, Color::BLACK),
            Positioned::new(Widget::box_(
                Size::new(8., 6.),
                Color::from_argb32(0xffff0000),
            ))
            .left(4.)
            .top(4.)
            .width(8.)
            .height(6.)
            .into(),
            Positioned::new(ClipRect::new(filter))
                .left(8.)
                .top(2.)
                .width(7.)
                .height(10.)
                .into(),
        ])
        .fit(StackFit::Expand);
        let mut tree = WidgetTree::new();
        let boundary = tree
            .mount(RepaintBoundary::new(Directionality::new(TextDirection::Ltr, root)).into())
            .unwrap();
        tree.layout(Constraints::tight(extent)).unwrap();
        tree.update_compositor(Instant::now()).unwrap();
        let _ = tree.paint();
        let capture = tree
            .record_repaint_boundary_for_image(boundary, 1.)
            .unwrap();
        let frame = renderer.capture_layer_image(&capture).unwrap();
        assert_eq!((frame.width, frame.height), (16, 14));
        for y in 0..14 {
            for x in 0..16 {
                let apply_filter = (8..15).contains(&x) && (2..12).contains(&y);
                let reach = if apply_filter {
                    if dilate { 1 } else { -1 }
                } else {
                    0
                };
                let expected = if (4 - 2 * reach..12 + 2 * reach).contains(&x)
                    && (4 - reach..10 + reach).contains(&y)
                {
                    [255, 0, 0, 255]
                } else {
                    [0, 0, 0, 255]
                };
                let i = ((y * 16 + x) * 4) as usize;
                assert_eq!(frame.rgba8[i..i + 4], expected, "({x},{y}) dilate={dilate}");
            }
        }
    }
}

#[test]
fn rotated_backdrop_dilation_keeps_the_filter_axes() {
    use incular_core::{Offset, Transform as Affine};
    use incular_widgets::Transform;

    let io = tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap();
    let mut renderer = io.block_on(WgpuRenderer::new_headless()).unwrap();
    let extent = Size::new(40., 40.);
    let rotation = Affine::rotation(std::f32::consts::FRAC_PI_4);
    let rotate_about = |x, y| {
        Affine::translation(Offset::new(x, y))
            .then(rotation)
            .then(Affine::translation(Offset::new(-x, -y)))
    };
    for enabled in [false, true] {
        let filter = BackdropFilter::image_filter(ImageFilter::dilate(5., 0.24), SizedBox::new())
            .unwrap()
            .enabled(enabled);
        let root = Stack::new([
            Widget::box_(extent, Color::BLACK),
            Positioned::new(Transform::new(
                rotate_about(5., 3.),
                Widget::box_(Size::new(10., 6.), Color::from_argb32(0xffff0000)),
            ))
            .left(15.)
            .top(17.)
            .width(10.)
            .height(6.)
            .into(),
            Transform::new(rotate_about(20., 20.), filter).into(),
        ])
        .fit(StackFit::Expand);
        let mut tree = WidgetTree::new();
        let boundary = tree
            .mount(RepaintBoundary::new(Directionality::new(TextDirection::Ltr, root)).into())
            .unwrap();
        tree.layout(Constraints::tight(extent)).unwrap();
        tree.update_compositor(Instant::now()).unwrap();
        let _ = tree.paint();
        let capture = tree
            .record_repaint_boundary_for_image(boundary, 1.)
            .unwrap();
        let frame = renderer.capture_layer_image(&capture).unwrap();
        assert_eq!((frame.width, frame.height), (40, 40));
        let samples = [
            (20, 20),
            (25, 25),
            (26, 26),
            (27, 27),
            (25, 15),
            (20, 26),
            (26, 20),
            (13, 13),
        ]
        .map(|(x, y)| frame.rgba8[(y * 40 + x) * 4]);
        let expected = if enabled {
            [255_u8, 255, 234, 41, 0, 16, 13, 234]
        } else {
            [255, 0, 0, 0, 0, 0, 0, 0]
        };
        for (sample, (actual, expected)) in samples.into_iter().zip(expected).enumerate() {
            let tolerance = if expected == 0 || expected == 255 {
                0
            } else {
                10
            };
            assert!(
                actual.abs_diff(expected) <= tolerance,
                "enabled={enabled} sample {sample}: Flutter red={expected}, native={actual}",
            );
        }
    }
}

#[derive(Clone, Copy, Debug)]
enum SourceChild {
    Marker,
    Empty,
    Filter,
    Singular,
}

fn source_backdrop_frame(
    mode: incular_rendering::BlendMode,
    soft: bool,
    child: SourceChild,
) -> Result<(Vec<u8>, usize), String> {
    source_backdrop_frame_with_opacity(mode, soft, child, false, false)
}

fn source_backdrop_frame_with_opacity(
    mode: incular_rendering::BlendMode,
    soft: bool,
    child: SourceChild,
    with_opacity: bool,
    overlap: bool,
) -> Result<(Vec<u8>, usize), String> {
    use incular_core::{Offset, Rect};
    use incular_widgets::{ClipShape, CustomClipper};

    struct HalfPixelEdge;
    impl CustomClipper for HalfPixelEdge {
        fn get_clip(&self, size: Size) -> ClipShape {
            ClipShape::Rect(Rect::from_origin_size(
                Offset::new(0.5, 0.),
                Size::new(size.width - 0.5, size.height),
            ))
        }
    }

    use incular_rendering::ColorFilter;

    let io = tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap();
    let mut renderer = io.block_on(WgpuRenderer::new_headless()).unwrap();
    let colored = |argb| ColoredBox::empty(Color::from_argb32(argb));
    let filter = ColorFilter::mode(
        Color::from_argb32(0x80ff0000),
        incular_rendering::BlendMode::Src,
    )
    .unwrap();
    let filter_child: Widget = match child {
        SourceChild::Empty => SizedBox::expand().into(),
        SourceChild::Marker | SourceChild::Filter | SourceChild::Singular => {
            let child: Widget = if matches!(child, SourceChild::Filter) {
                let nested = ColorFilter::mode(
                    Color::from_argb32(0x8000ff00),
                    incular_rendering::BlendMode::SrcIn,
                )
                .unwrap();
                ClipRect::new(
                    BackdropFilter::image_filter(ImageFilter::color(nested), SizedBox::expand())
                        .unwrap(),
                )
                .into()
            } else {
                colored(0xff00ff00).into()
            };
            Stack::new([Positioned::new(child)
                .left(if soft { 0. } else { 4. })
                .top(3.)
                .width(3.)
                .height(4.)])
            .into()
        }
    };
    let image_filter = if matches!(child, SourceChild::Singular) {
        ImageFilter::matrix(incular_core::Transform::scale(0.))
    } else {
        ImageFilter::color(filter)
    };
    let effect = BackdropFilter::image_filter(image_filter, filter_child)
        .unwrap()
        .blend_mode(mode);
    let panel = ClipRect::new(effect);
    let panel = if soft {
        panel
            .clip_behavior(incular_config::Clip::AntiAlias)
            .custom_clipper(HalfPixelEdge)
    } else {
        panel
    };
    let panel: Widget = if with_opacity {
        let children: Widget = if overlap {
            Stack::new([
                Widget::from(panel),
                Positioned::new(colored(0xffffff00))
                    .left(4.)
                    .top(3.)
                    .width(3.)
                    .height(4.)
                    .into(),
            ])
            .fit(StackFit::Expand)
            .into()
        } else {
            panel.into()
        };
        incular_widgets::Opacity::new(0.5, children).into()
    } else {
        panel.into()
    };
    let root = Stack::new([
        Widget::from(colored(0xff0000ff)),
        Positioned::new(panel)
            .left(3.)
            .top(3.)
            .width(10.)
            .height(10.)
            .into(),
    ])
    .fit(StackFit::Expand);
    let mut tree = WidgetTree::new();
    let boundary = tree
        .mount(RepaintBoundary::new(Directionality::new(TextDirection::Ltr, root)).into())
        .unwrap();
    tree.layout(Constraints::tight(Size::new(16., 16.)))
        .unwrap();
    tree.update_compositor(Instant::now()).unwrap();
    let _ = tree.paint();
    let view = tree
        .record_repaint_boundary_for_image(boundary, 1.)
        .unwrap();
    let frame = renderer.capture_layer_image(&view)?;
    Ok((frame.rgba8, renderer.counters().offscreen_peak_cached_bytes))
}

const SOURCE_BACKDROP_REFERENCE: &[u8] = include_bytes!(
    "../../../audits/flutter-3.50.0-parity/reference-probes/fixtures/backdrop-source-layer/layers.rgba"
);

#[test]
fn backdrop_source_over_composites_parent_alpha_once() {
    let (image, _) = source_backdrop_frame(
        incular_rendering::BlendMode::SrcOver,
        false,
        SourceChild::Marker,
    )
    .unwrap();
    assert_eq!(image, SOURCE_BACKDROP_REFERENCE[..1024]);
}

#[test]
fn backdrop_source_replaces_the_whole_filtered_group() {
    let mut peaks = [0; 5];
    for (scene, (soft, child)) in [
        (false, SourceChild::Marker),
        (true, SourceChild::Marker),
        (false, SourceChild::Empty),
        (false, SourceChild::Filter),
        (false, SourceChild::Singular),
    ]
    .into_iter()
    .enumerate()
    {
        let (image, bytes) =
            source_backdrop_frame(incular_rendering::BlendMode::Src, soft, child).unwrap();
        peaks[scene] = bytes;
        let start = 1024 * (scene + 1);
        let pinned = &SOURCE_BACKDROP_REFERENCE[start..start + 1024];
        let difference = image
            .as_chunks::<4>()
            .0
            .iter()
            .zip(pinned.as_chunks::<4>().0.iter())
            .position(|(a, b)| a != b);
        assert_eq!(
            difference, None,
            "Source backdrop, soft clip: {soft}, child: {child:?}"
        );
    }
    assert_eq!(
        peaks[0].checked_sub(peaks[2]),
        Some(10 * 10 * 4),
        "the marked scene adds only one clip-sized group over the empty scene: {peaks:?}"
    );
}

#[test]
fn isolated_backdrop_multiply_and_screen_blend_the_complete_group() {
    use incular_rendering::BlendMode;
    for (index, (mode, soft)) in [
        (BlendMode::Multiply, false),
        (BlendMode::Multiply, true),
        (BlendMode::Screen, false),
        (BlendMode::Screen, true),
    ]
    .into_iter()
    .enumerate()
    {
        let (actual, _) = source_backdrop_frame(mode, soft, SourceChild::Marker).unwrap();
        let start = (6 + index) * 1024;
        let reference = &SOURCE_BACKDROP_REFERENCE[start..start + 1024];
        let difference = actual
            .as_chunks::<4>()
            .0
            .iter()
            .zip(reference.as_chunks::<4>().0.iter())
            .enumerate()
            .find(|(_, (a, b))| a != b);
        assert_eq!(
            difference, None,
            "backdrop blend {mode:?}, soft clip: {soft}"
        );
    }
}

#[test]
fn backdrop_restore_inside_parent_opacity_matches_flutter() {
    use incular_rendering::BlendMode;
    assert_backdrop_parent_opacity(BlendMode::Src, false, 0);
    assert_backdrop_parent_opacity(BlendMode::Multiply, false, 1);
}

#[test]
fn backdrop_restore_inside_parent_opacity_with_overlapping_sibling_matches_flutter() {
    use incular_rendering::BlendMode;
    assert_backdrop_parent_opacity(BlendMode::Src, true, 2);
    assert_backdrop_parent_opacity(BlendMode::Multiply, true, 3);
}

fn assert_backdrop_parent_opacity(mode: incular_rendering::BlendMode, overlap: bool, index: usize) {
    let expected = include_bytes!(
        "../../../audits/flutter-3.50.0-parity/reference-probes/fixtures/backdrop-source-layer/parent-opacity.rgba"
    );
    let (actual, _) =
        source_backdrop_frame_with_opacity(mode, false, SourceChild::Marker, true, overlap)
            .unwrap();
    let reference = &expected[index * 1024..(index + 1) * 1024];
    assert_eq!(actual.len(), reference.len());
    let difference = actual
        .as_chunks::<4>()
        .0
        .iter()
        .zip(reference.as_chunks::<4>().0.iter())
        .enumerate()
        .find(|(_, (actual, expected))| actual != expected);
    assert_eq!(
        difference, None,
        "backdrop {mode:?} under Opacity, overlap: {overlap}"
    );
}
