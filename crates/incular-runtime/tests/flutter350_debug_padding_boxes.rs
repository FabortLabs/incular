#![cfg(debug_assertions)]

use incular_config::{Constraints, EdgeInsets};
use incular_core::{Color, Offset, Rect, Size};
use incular_rendering::{Brush, DisplayList, FillRule, PaintCommand};
use incular_runtime::Runtime;
use incular_widgets::{ColoredBox, Padding, SizedBox, Widget};

const BOUNDS_INK: Color = Color::rgba(0, 255, 255, 255);
const SPACING_INK: Color = Color::rgba(0x90, 0x90, 0x90, 0x90);
const FILL_INK: Color = Color::rgba(0, 0x90, 0xff, 0x90);
const OUTLINE_INK: Color = Color::rgba(0, 0x90, 0xff, 0xff);

fn overlay_colors(list: &DisplayList) -> Vec<Color> {
    list.expanded()
        .commands()
        .iter()
        .filter_map(|command| match command {
            PaintCommand::StrokePath {
                brush: Brush::Solid(color),
                ..
            }
            | PaintCommand::FillPath {
                brush: Brush::Solid(color),
                ..
            }
            | PaintCommand::Rect { color, .. }
                if [BOUNDS_INK, SPACING_INK, FILL_INK, OUTLINE_INK].contains(color) =>
            {
                Some(*color)
            }
            _ => None,
        })
        .collect()
}

/// The strokes in each sliver's solid blur, and the blur's sigma.
fn blurred_guides(list: &DisplayList) -> Vec<(usize, f32)> {
    let guide = Color::rgba(0x33, 0xcc, 0x33, 0xff);
    let mut guides = Vec::new();
    let mut blurred = false;
    for command in list.expanded().commands() {
        match command {
            PaintCommand::PushDropShadow { shadow, .. } => {
                assert_eq!((shadow.color, shadow.offset), (guide, Offset::ZERO));
                assert!(!shadow.shadow_only);
                guides.push((0, shadow.sigma_x));
                blurred = true;
            }
            PaintCommand::PopEffect => blurred = false,
            PaintCommand::StrokePath {
                brush: Brush::Solid(color),
                stroke,
                ..
            } if *color == guide => {
                assert!(blurred);
                let last = guides.last_mut().unwrap();
                assert_eq!(stroke.width, last.1);
                last.0 += 1;
            }
            _ => {}
        }
    }
    guides
}

#[test]
fn mounted_padding_debug_paint_distinguishes_an_empty_box_from_an_occupied_one() {
    let padding = EdgeInsets::from_ltrb(10., 12., 20., 13.);
    let mut runtime = Runtime::new(Padding::empty(padding).into()).unwrap();
    let outer_constraints = Constraints::at_most(100., 100.);
    let (normal, _) = runtime.run_frame(outer_constraints).unwrap();
    assert!(overlay_colors(&normal).is_empty());
    let root = runtime.tree().root().unwrap();
    assert_eq!(
        runtime.tree().element_layout_size(root),
        Some(Size::new(30., 25.))
    );
    let layouts = runtime.tree().diagnostics().layouts;

    runtime.set_debug_paint_padding(true);
    assert!(runtime.frame_requested());
    let (empty, _) = runtime.run_frame(outer_constraints).unwrap();
    assert_eq!(runtime.tree().diagnostics().layouts, layouts);
    assert_eq!(overlay_colors(&empty), [BOUNDS_INK, SPACING_INK]);
    assert!(
        empty
            .expanded()
            .commands()
            .iter()
            .any(|command| matches!(command,
                PaintCommand::Rect { rect, color } if *color == SPACING_INK
                    && *rect == Rect::from_origin_size(Offset::ZERO, Size::new(30., 25.))
            ))
    );
    assert!(!runtime.frame_requested());
    runtime.set_debug_paint_padding(true);
    assert!(!runtime.frame_requested());

    let child = ColoredBox::new(Color::BLACK, SizedBox::from_size(Size::new(30., 22.)));
    let child = Widget::from(child).with_key("child");
    runtime
        .schedule_update(root, Padding::empty(padding).child(child).into())
        .unwrap();
    let (occupied, _) = runtime.run_frame(outer_constraints).unwrap();
    assert_eq!(runtime.tree().root(), Some(root));
    assert_eq!(
        runtime.tree().element_layout_size(root),
        Some(Size::new(60., 47.))
    );
    let child = runtime.tree().element_with_key(&"child".into()).unwrap();
    assert_eq!(
        runtime.tree().element_bounds(child),
        Some(Rect::from_origin_size(
            Offset::new(10., 12.),
            Size::new(30., 22.)
        ))
    );
    assert_eq!(
        overlay_colors(&occupied),
        [BOUNDS_INK, FILL_INK, OUTLINE_INK]
    );
    for command in occupied.expanded().commands() {
        if let PaintCommand::FillPath {
            path,
            brush: Brush::Solid(color),
            fill_rule,
        } = command
            && [FILL_INK, OUTLINE_INK].contains(color)
        {
            assert_eq!(*fill_rule, FillRule::EvenOdd);
            assert!(!path.contains(Offset::new(25., 23.), *fill_rule));
            assert!(path.contains(Offset::new(9., 23.), *fill_rule));
        }
    }

    runtime.set_debug_paint_padding(false);
    let (disabled, _) = runtime.run_frame(outer_constraints).unwrap();
    assert!(overlay_colors(&disabled).is_empty());
    assert!(
        disabled
            .expanded()
            .commands()
            .iter()
            .any(|command| matches!(command,
                PaintCommand::Rect { color, .. } if *color == Color::BLACK
            ))
    );

    runtime
        .schedule_update(root, Padding::builder().padding(padding).build().into())
        .unwrap();
    runtime.run_frame(outer_constraints).unwrap();
    assert!(!runtime.tree().element_exists(child));
    assert_eq!(
        runtime.tree().element_layout_size(root),
        Some(Size::new(30., 25.))
    );
}

#[test]
fn reversed_padding_slivers_paint_their_physical_debug_ring_without_a_normal_border() {
    use incular_config::{Axis, TextDirection};
    use incular_widgets::{
        CustomScrollView, Directionality, Sliver, SliverPadding, SliverToBoxAdapter,
    };

    let frame = Constraints::tight(Size::new(800., 600.));
    for (axis, in_padding, in_child, outside) in [
        (
            Axis::Vertical,
            Offset::new(3., 540.),
            Offset::new(22., 540.),
            Offset::new(3., 510.),
        ),
        (
            Axis::Horizontal,
            Offset::new(738., 3.),
            Offset::new(745., 20.),
            Offset::new(710., 20.),
        ),
    ] {
        let body = SliverToBoxAdapter::new(ColoredBox::new(Color::BLACK, SizedBox::square(40.)));
        let padding = SliverPadding::new(EdgeInsets::from_ltrb(12., 10., 24., 30.), body);
        let view = CustomScrollView::new([Box::new(padding) as Box<dyn Sliver>])
            .scroll_direction(axis)
            .reverse(true);
        let mut runtime =
            Runtime::new(Directionality::new(TextDirection::Ltr, view).into()).unwrap();
        let (normal, _) = runtime.run_frame(frame).unwrap();
        assert!(overlay_colors(&normal).is_empty());
        let before = runtime.tree().diagnostics().layouts;

        runtime.set_debug_paint_padding(true);
        let (diagnostic, _) = runtime.run_frame(frame).unwrap();
        assert_eq!(runtime.tree().diagnostics().layouts, before);
        assert_eq!(overlay_colors(&diagnostic), [FILL_INK, OUTLINE_INK]);
        let diagnostic = diagnostic.expanded();
        let fills: Vec<_> = diagnostic
            .commands()
            .iter()
            .filter_map(|command| match command {
                PaintCommand::FillPath {
                    path,
                    brush: Brush::Solid(FILL_INK),
                    fill_rule,
                } => Some((path, *fill_rule)),
                _ => None,
            })
            .collect();
        let [(ring, rule)] = fills.as_slice() else {
            panic!("one laid out sliver ring expected")
        };
        assert_eq!(*rule, FillRule::EvenOdd);
        assert!(ring.contains(in_padding, *rule));
        assert!(!ring.contains(in_child, *rule));
        assert!(!ring.contains(outside, *rule));

        runtime.set_debug_paint_padding(false);
        let (normal, _) = runtime.run_frame(frame).unwrap();
        assert!(overlay_colors(&normal).is_empty());
        assert_eq!(runtime.tree().diagnostics().layouts, before);
    }
}

#[test]
fn sliver_padding_ring_follows_a_partial_scroll_and_never_leaks_into_normal_paint() {
    use incular_config::TextDirection;
    use incular_widgets::{
        CustomScrollView, Directionality, ScrollController, Sliver, SliverPadding,
        SliverToBoxAdapter,
    };

    let controller = ScrollController::new();
    let body =
        SliverToBoxAdapter::new(ColoredBox::new(Color::BLACK, SizedBox::new().height(1000.)));
    let padding = SliverPadding::new(EdgeInsets::from_ltrb(12., 10., 24., 30.), body);
    let view = CustomScrollView::new([Box::new(padding) as Box<dyn Sliver>])
        .controller(controller.clone());
    let mut runtime = Runtime::new(Directionality::new(TextDirection::Ltr, view).into()).unwrap();
    let frame = Constraints::tight(Size::new(800., 600.));
    runtime.run_frame(frame).unwrap();
    assert!(controller.jump_to(6.));
    let (normal, _) = runtime.run_frame(frame).unwrap();
    assert!(overlay_colors(&normal).is_empty());

    let in_fill = |picture: &DisplayList, point| {
        picture.expanded().commands().iter().any(|command| {
            matches!(command,
            PaintCommand::FillPath { path, brush: Brush::Solid(FILL_INK), fill_rule }
                if path.contains(point, *fill_rule))
        })
    };
    runtime.set_debug_paint_padding(true);
    let (partly_visible, _) = runtime.run_frame(frame).unwrap();
    assert!(in_fill(&partly_visible, Offset::new(40., 2.)));
    assert!(!in_fill(&partly_visible, Offset::new(40., 6.)));
    assert!(in_fill(&partly_visible, Offset::new(4., 40.)));

    assert!(controller.jump_to(11.));
    let (past_the_top_padding, _) = runtime.run_frame(frame).unwrap();
    assert!(!in_fill(&past_the_top_padding, Offset::new(40., 2.)));
    assert!(in_fill(&past_the_top_padding, Offset::new(4., 40.)));

    runtime.set_debug_paint_padding(false);
    let (normal, _) = runtime.run_frame(frame).unwrap();
    assert!(overlay_colors(&normal).is_empty());
}

#[test]
fn a_reversed_sliver_debug_ring_tracks_child_resize_inside_the_same_viewport() {
    use incular_config::TextDirection;
    use incular_widgets::{
        CustomScrollView, Directionality, ScrollController, Sliver, SliverPadding,
        SliverToBoxAdapter,
    };
    let controller = ScrollController::new();
    let scene = |height| {
        let body = SliverToBoxAdapter::new(ColoredBox::new(
            Color::BLACK,
            SizedBox::new().height(height),
        ));
        let padding = SliverPadding::new(EdgeInsets::from_ltrb(12., 10., 24., 30.), body);
        let view = CustomScrollView::new([Box::new(padding) as Box<dyn Sliver>])
            .controller(controller.clone())
            .reverse(true);
        Directionality::new(TextDirection::Ltr, view).into()
    };
    let frame = Constraints::tight(Size::new(800., 600.));
    let mut runtime = Runtime::new(scene(40.)).unwrap();
    runtime.set_debug_paint_padding(true);
    let (before, _) = runtime.run_frame(frame).unwrap();
    let root = runtime.tree().root().unwrap();
    let lease = controller.attachment_id();
    let point = Offset::new(3., 510.);
    let covered = |picture: &DisplayList| {
        picture.expanded().commands().iter().any(|command| {
            matches!(command,
            PaintCommand::FillPath { path, brush: Brush::Solid(FILL_INK), fill_rule }
                if path.contains(point, *fill_rule))
        })
    };
    assert!(!covered(&before));
    runtime.schedule_update(root, scene(60.)).unwrap();
    let (after, _) = runtime.run_frame(frame).unwrap();
    assert_eq!(controller.attachment_id(), lease);
    assert_eq!(controller.offset(), 0.);
    assert!(covered(&after));
}

#[test]
fn a_childless_padding_sliver_paints_only_its_gray_debug_extent() {
    use incular_widgets::{CustomScrollView, Sliver, SliverPadding};

    let padding = SliverPadding::empty(EdgeInsets::all(10.));
    let scene = CustomScrollView::new([Box::new(padding) as Box<dyn Sliver>]);
    let mut runtime = Runtime::new(scene.into()).unwrap();
    let frame = Constraints::tight(Size::new(800., 600.));
    let (normal, _) = runtime.run_frame(frame).unwrap();
    assert!(overlay_colors(&normal).is_empty());
    runtime.set_debug_paint_padding(true);
    let (diagnostic, _) = runtime.run_frame(frame).unwrap();
    assert_eq!(overlay_colors(&diagnostic), [SPACING_INK]);
    assert!(
        diagnostic
            .expanded()
            .commands()
            .iter()
            .any(|command| matches!(command,
        PaintCommand::Rect { rect, color } if *color == SPACING_INK
            && *rect == Rect::from_origin_size(Offset::ZERO, Size::new(800., 20.))))
    );
}

#[test]
fn occupied_outer_padding_and_childless_sliver_keep_separate_debug_shapes() {
    use incular_config::TextDirection;
    use incular_core::Transform;
    use incular_widgets::{Directionality, Sliver, SliverPadding, Viewport};
    let padding = EdgeInsets::all(10.);
    let sliver = Box::new(SliverPadding::empty(padding)) as Box<dyn Sliver>;
    let root = Directionality::new(
        TextDirection::Ltr,
        Padding::new(padding, Viewport::new([sliver])),
    );
    let mut runtime = Runtime::new(root.into()).unwrap();
    let frame = Constraints::tight(Size::new(800., 600.));
    let (normal, _) = runtime.run_frame(frame).unwrap();
    assert!(overlay_colors(&normal).is_empty());
    let layouts = runtime.tree().diagnostics().layouts;

    runtime.set_debug_paint_size(true);
    let (picture, _) = runtime.run_frame(frame).unwrap();
    assert_eq!(runtime.tree().diagnostics().layouts, layouts);

    let mut transforms = vec![Transform::IDENTITY];
    let mut gray = Vec::new();
    let mut outer_box = Vec::new();
    let mut cyan_outlines = 0;
    for command in picture.expanded().commands() {
        let transform = *transforms.last().unwrap();
        match command {
            PaintCommand::PushTransform { transform: next } => {
                transforms.push(next.then(transform));
            }
            PaintCommand::PopTransform => {
                transforms.pop();
            }
            PaintCommand::Rect { rect, color } if *color == SPACING_INK => {
                gray.push(transform.transform_rect_bbox(*rect));
            }
            PaintCommand::StrokePath {
                brush: Brush::Solid(color),
                stroke,
                ..
            } if *color == BOUNDS_INK => {
                assert_eq!(stroke.width, 1.);
                cyan_outlines += 1;
            }
            PaintCommand::FillPath {
                path,
                brush: Brush::Solid(color),
                fill_rule,
            } if [FILL_INK, OUTLINE_INK].contains(color) => {
                assert_eq!(*fill_rule, FillRule::EvenOdd);
                let local = |point| transform.inverse_transform_point(point).unwrap();
                assert!(path.contains(local(Offset::new(9.5, 40.)), *fill_rule));
                assert!(!path.contains(local(Offset::new(25., 40.)), *fill_rule));
                outer_box.push(*color);
            }
            _ => {}
        }
    }
    assert_eq!(transforms, [Transform::IDENTITY]);
    assert!(cyan_outlines >= 1);
    // An empty sliver also shows its extent: 20 pixels, so 2/3 wide strokes.
    assert_eq!(blurred_guides(&picture), [(4, 20. / 30.)]);
    assert_eq!(outer_box, [FILL_INK, OUTLINE_INK]);
    assert_eq!(
        gray,
        [Rect::from_origin_size(
            Offset::new(10., 10.),
            Size::new(780., 20.)
        )]
    );

    runtime.set_debug_paint_size(false);
    let (normal, _) = runtime.run_frame(frame).unwrap();
    assert!(overlay_colors(&normal).is_empty());
    assert_eq!(runtime.tree().diagnostics().layouts, layouts);
}

#[test]
fn occupied_padding_sliver_records_its_ring_separately_from_the_empty_box_it_wraps() {
    use incular_config::TextDirection;
    use incular_core::Transform;
    use incular_widgets::{Directionality, Sliver, SliverPadding, SliverToBoxAdapter, Viewport};

    let padding = EdgeInsets::all(10.);
    let box_child = Widget::from(Padding::empty(padding)).with_key("empty inner box");
    let sliver = SliverPadding::new(padding, SliverToBoxAdapter::new(box_child));
    let root = Directionality::new(
        TextDirection::Ltr,
        Viewport::new([Box::new(sliver) as Box<dyn Sliver>]),
    );
    let mut runtime = Runtime::new(root.into()).unwrap();
    let frame = Constraints::tight(Size::new(800., 600.));
    let (normal, _) = runtime.run_frame(frame).unwrap();
    assert!(overlay_colors(&normal).is_empty());
    let child = runtime
        .tree()
        .element_with_key(&"empty inner box".into())
        .unwrap();
    let child_bounds = Rect::from_origin_size(Offset::new(10., 10.), Size::new(780., 20.));
    assert_eq!(runtime.tree().element_bounds(child), Some(child_bounds));
    let layout_count = runtime.tree().diagnostics().layouts;

    runtime.set_debug_paint_size(true);
    let (enabled, _) = runtime.run_frame(frame).unwrap();
    assert_eq!(runtime.tree().diagnostics().layouts, layout_count);
    let mut transforms = vec![Transform::IDENTITY];
    let mut gray = Vec::new();
    let mut blue = Vec::new();
    for command in enabled.expanded().commands() {
        let transform = *transforms.last().unwrap();
        match command {
            PaintCommand::PushTransform { transform: next } => {
                transforms.push(next.then(transform));
            }
            PaintCommand::PopTransform => {
                transforms.pop();
            }
            PaintCommand::Rect { rect, color } if *color == SPACING_INK => {
                gray.push(transform.transform_rect_bbox(*rect));
            }
            PaintCommand::FillPath {
                path,
                brush: Brush::Solid(color),
                fill_rule,
            } if [FILL_INK, OUTLINE_INK].contains(color) => {
                let covered = |point| {
                    path.contains(
                        transform.inverse_transform_point(point).unwrap(),
                        *fill_rule,
                    )
                };
                assert_eq!(*fill_rule, FillRule::EvenOdd);
                assert!(covered(Offset::new(200., 9.)));
                assert!(!covered(Offset::new(200., 15.)));
                assert!(!covered(Offset::new(200., 41.)));
                assert_eq!(covered(Offset::new(200., 3.)), *color == FILL_INK);
                blue.push(*color);
            }
            _ => {}
        }
    }
    assert_eq!(gray, [child_bounds]);
    assert_eq!(blue, [FILL_INK, OUTLINE_INK]);
    assert_eq!(transforms, [Transform::IDENTITY]);

    // A dot, the leading edge and two arrows, over their own blur, and all
    // below the padding ring.
    assert_eq!(blurred_guides(&enabled), [(4, 40. / 30.)]);
    let commands = enabled.expanded();
    let position = |wanted: fn(&PaintCommand) -> bool| commands.commands().iter().position(wanted);
    assert!(
        position(|command| matches!(command, PaintCommand::PushDropShadow { .. }))
            < position(|command| matches!(command,
                PaintCommand::FillPath { brush: Brush::Solid(color), .. } if *color == FILL_INK))
    );

    runtime.set_debug_paint_size(false);
    let (normal_again, _) = runtime.run_frame(frame).unwrap();
    assert!(overlay_colors(&normal_again).is_empty());
    assert_eq!(runtime.tree().diagnostics().layouts, layout_count);
}
