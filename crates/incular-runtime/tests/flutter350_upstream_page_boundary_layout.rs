//! PageView clip settings, fractional end padding, and a large-index precision smoke.
use incular_config::{Clip, Constraints};
use incular_core::{Color, Rect, Size};
use incular_rendering::{ClipCoverage, CornerRadii, PaintCommand};
use incular_runtime::Runtime;
use incular_widgets::{
    Center, Container, Directionality, PageController, PageView, SizedBox, SliverFillViewport,
    Text, TextDirection, Widget,
    internal::{ElementId, Key, RenderKind},
};

const VIEW: Key = Key::Value(80);
const PAGE: Key = Key::Value(81);
fn dir(w: impl Into<Widget>) -> Widget {
    Directionality::new(TextDirection::Ltr, w).into()
}
fn frame(r: &mut Runtime) -> incular_rendering::DisplayList {
    r.run_frame(Constraints::tight(Size::new(800., 600.)))
        .unwrap()
        .0
}
fn update(r: &mut Runtime, w: Widget) {
    let root = r.tree().root().unwrap();
    r.schedule_update(root, w).unwrap();
}
// The public PageView is a stateful wrapper; locate the actual viewport
// render object, including when there are zero pages.
fn actual_viewport(r: &Runtime) -> ElementId {
    let tree = r.tree();
    let mut pending = vec![tree.element_with_key(&VIEW).unwrap()];
    loop {
        let node = pending
            .pop()
            .expect("retained PageView descendant viewport");
        if let Some(render) = tree.render_id(node)
            && matches!(
                tree.render_object_kind(render),
                Some(RenderKind::SliverViewport { .. })
            )
        {
            return node;
        }
        pending.extend(
            tree.children(node)
                .unwrap_or_default()
                .iter()
                .rev()
                .copied(),
        );
    }
}

#[test]
fn page_view_forwards_the_retained_clip_mode_to_actual_paint_coverage() {
    let build = |setting: Option<Clip>| {
        let v = PageView::new([Container::new().height(2000.).color(Color::WHITE)]);
        let v = if let Some(clip) = setting {
            v.clip_behavior(clip)
        } else {
            v
        };
        dir(Widget::from(v).with_key(VIEW))
    };
    let mut r = Runtime::new(build(None)).unwrap();
    let mut same_render = None;
    for setting in [
        None,
        Some(Clip::AntiAlias),
        Some(Clip::AntiAliasWithSaveLayer),
        Some(Clip::None),
    ] {
        if setting.is_some() {
            update(&mut r, build(setting));
        }
        let list = frame(&mut r);
        let tree = r.tree();
        let render = r.tree().render_id(actual_viewport(&r)).unwrap();
        assert_eq!(*same_render.get_or_insert(render), render);
        let RenderKind::SliverViewport { config } = tree.render_object_kind(render).unwrap() else {
            unreachable!("actual viewport lookup only returns retained viewports");
        };
        let mode = setting.unwrap_or(Clip::HardEdge);
        assert_eq!(config.clip_behavior(), mode);

        let expected = Rect::from_origin_size(incular_core::Offset::ZERO, Size::new(800., 600.));
        let coverage: Vec<_> = list
            .expanded()
            .commands()
            .iter()
            .filter_map(|command| match command {
                PaintCommand::PushClip { rect } if *rect == expected => {
                    Some(ClipCoverage::HardEdge)
                }
                PaintCommand::PushClipRRect {
                    rrect,
                    coverage,
                    isolation,
                } if rrect.rect == expected => {
                    assert_eq!(rrect.radii, CornerRadii::ZERO);
                    assert_eq!(isolation.is_some(), mode == Clip::AntiAliasWithSaveLayer);
                    Some(*coverage)
                }
                _ => None,
            })
            .collect();
        let expected_coverage = match mode {
            Clip::None => None,
            Clip::HardEdge => Some(ClipCoverage::HardEdge),
            Clip::AntiAlias => Some(ClipCoverage::AntiAlias),
            Clip::AntiAliasWithSaveLayer => Some(ClipCoverage::AntiAliasWithSaveLayer),
        };
        assert_eq!(
            coverage,
            expected_coverage.as_slice(),
            "recording at {mode:?}"
        );
    }
}
#[test]
fn page_view_propagates_default_and_disabled_fractional_end_padding() {
    let build = |pad| {
        let v = PageView::new([Widget::from(Text::new("0")).with_key(PAGE)]).viewport_fraction(0.5);
        let v = if pad { v } else { v.pad_ends(false) };
        dir(v)
    };
    let mut r = Runtime::new(build(true)).unwrap();
    let x = |r: &Runtime| {
        let t = r.tree();
        t.element_bounds(t.element_with_key(&PAGE).unwrap())
            .unwrap()
            .origin
            .x
    };
    let _ = frame(&mut r);
    let initial = x(&r);
    update(&mut r, build(false));
    let _ = frame(&mut r);
    assert_eq!([initial, x(&r)], [200., 0.]);
}
#[test]
fn pad_ends_default_and_override_reach_the_inner_sliver_even_with_no_pages() {
    let build = |pad_ends: Option<bool>| {
        let v = PageView::new(std::iter::empty::<Widget>());
        let v = if let Some(pad) = pad_ends {
            v.pad_ends(pad)
        } else {
            v
        };
        assert_eq!(v.pads_ends(), pad_ends.unwrap_or(true));
        dir(Widget::from(v).with_key(VIEW))
    };
    assert!(SliverFillViewport::new(std::iter::empty::<Widget>()).pads_ends());
    assert!(
        !SliverFillViewport::new(std::iter::empty::<Widget>())
            .pad_ends(false)
            .pads_ends()
    );

    let mut r = Runtime::new(build(None)).unwrap();
    let mut original = None;
    for pad in [true, false] {
        if !pad {
            update(&mut r, build(Some(false)));
        }
        let _ = frame(&mut r);
        let render = r.tree().render_id(actual_viewport(&r)).unwrap();
        assert_eq!(*original.get_or_insert(render), render);
        let Some(RenderKind::SliverViewport { config }) = r.tree().render_object_kind(render)
        else {
            unreachable!("actual viewport lookup only returns retained viewports");
        };
        assert_eq!(config.sliver_pads_ends(0), Some(pad));
        assert_eq!(config.sliver_pads_ends(1), None);
    }
}

#[test]
fn an_empty_viewport_or_short_page_does_not_get_a_conservative_clip() {
    for (count, fraction, pad_ends, expected_clip) in [
        (0, 1., true, false),
        (1, 0.5, false, false),
        (1, 1., true, true),
    ] {
        let view = PageView::builder(count, |_| Widget::box_(Size::new(100., 100.), Color::WHITE))
            .viewport_fraction(fraction)
            .pad_ends(pad_ends);
        let mut r = Runtime::new(dir(view)).unwrap();
        let list = frame(&mut r);
        assert_eq!(
            list.expanded()
                .commands()
                .iter()
                .any(|command| matches!(command, PaintCommand::PushClip { .. })),
            expected_clip,
            "pages {count}, fraction {fraction}, padding {pad_ends}",
        );
    }
}

#[test]
fn fractional_width_jump_to_last_of_366_pages_does_not_throw() {
    let nearest = 392.72727272727275f64 as f32;
    for width in [nearest.next_down(), nearest, nearest.next_up()] {
        let c = PageController::new().with_initial_page(152);
        let view = PageView::builder(366, |index| {
            Widget::from(SizedBox::new()).with_key(Key::Value(index as u64))
        })
        .controller(c.clone());
        let scene = Center::new(SizedBox::new().width(width).child(dir(view)));
        let mut r = Runtime::new(scene.into()).unwrap();
        let _ = frame(&mut r);
        assert!(r.tree().element_with_key(&Key::Value(152)).is_some());
        assert!(
            (c.page().unwrap() - 152.).abs() <= 0.0001,
            "initial width {width}"
        );

        assert!(c.jump_to_page(365));
        let _ = frame(&mut r);
        let tree = r.tree();
        let last = tree
            .element_with_key(&Key::Value(365))
            .expect("last page mounted");
        assert_eq!(tree.element_bounds(last).unwrap().size.width, width);
        assert!(
            (c.page().unwrap() - 365.).abs() <= 0.0001,
            "final width {width}"
        );
    }
}

/// Compare the painted geometry behind Flutter's fractional-width golden.
#[test]
fn animated_last_page_keeps_its_natural_paint_at_pixel_six_width() {
    use incular_animation::Curve;
    use incular_config::TargetPlatform;
    use incular_core::{Offset, time::Instant};
    use incular_scroll::ScrollPhysics;
    use incular_text::{FontWeight, TextDecoration, TextDecorationStyle, TextStyle};
    use incular_widgets::{DefaultTextStyle, ScrollBehavior, ScrollConfiguration};
    use std::time::Duration;

    const WIDTH: f32 = 411.428_571_428_571_44_f64 as f32;
    const TEXT: Key = Key::Value(83);
    const RED: Color = Color::rgba(255, 0, 0, 208);
    const YELLOW: Color = Color::rgba(255, 255, 0, 255);

    for width in [WIDTH.next_down(), WIDTH, WIDTH.next_up()] {
        let controller = PageController::new();
        let style = TextStyle::new()
            .font_family("monospace")
            .font_size(48.)
            .font_weight(FontWeight::W900)
            .color(RED)
            .decoration(TextDecoration::UNDERLINE)
            .decoration_color(YELLOW)
            .decoration_style(TextDecorationStyle::Double);
        let third = Widget::from(Text::new("Third Page")).with_key(TEXT);
        let pages = PageView::new([
            Widget::from(Center::new(Text::new("First Page"))),
            Widget::from(Center::new(Text::new("Second Page"))),
            Widget::from(Center::new(third)).with_key(PAGE),
        ])
        .controller(controller.clone())
        .physics(ScrollPhysics::CLAMPING);
        let child = Center::new(
            SizedBox::new()
                .width(width)
                .child(Widget::from(pages).with_key(VIEW)),
        );
        let behavior = ScrollBehavior::new()
            .platform(TargetPlatform::Android)
            .overscroll(false);
        let root = dir(DefaultTextStyle::new(
            style,
            ScrollConfiguration::new(child).behavior(behavior),
        ));
        let mut runtime = Runtime::new(root).unwrap();
        let constraints = Constraints::tight(Size::new(800., 600.));
        let start = Instant::now();
        runtime.run_frame_at(constraints, start).unwrap();
        assert!(controller.animate_to_page(2, Duration::from_millis(300), Curve::Ease));
        let mut list = None;
        for i in 1..=40 {
            let (commands, _) = runtime
                .run_frame_at(constraints, start + Duration::from_millis(i * 16))
                .unwrap();
            list = Some(commands);
        }
        assert_eq!(controller.page(), Some(2.));
        let tree = runtime.tree();
        let bounds = |key| {
            tree.element_bounds(tree.element_with_key(&key).unwrap())
                .unwrap()
        };
        let view = bounds(VIEW);
        let page = bounds(PAGE);
        let text = bounds(TEXT);
        let close = |value: f32, expected: f32| {
            assert!(
                (value - expected).abs() < 0.000_15,
                "width {width}: {value} vs {expected}"
            );
        };
        assert_eq!(view.size, Size::new(width, 600.));
        assert_eq!(page.size, view.size);
        close(page.origin.x, view.origin.x);
        close(
            page.origin.x + page.size.width,
            view.origin.x + view.size.width,
        );
        close(text.origin.x + text.size.width * 0.5, 400.);
        close(text.origin.y + text.size.height * 0.5, 300.);
        let (text_transform, _) = tree
            .element_geometry(tree.element_with_key(&TEXT).unwrap())
            .unwrap();
        assert_eq!(
            text_transform.transform_vector(Offset::new(1., 0.)),
            Offset::new(1., 0.)
        );
        assert_eq!(
            text_transform.transform_vector(Offset::new(0., 1.)),
            Offset::new(0., 1.)
        );

        let list = list.unwrap();
        let list = list.expanded();
        let commands = list.commands();
        assert!(
            commands
                .iter()
                .any(|draw| matches!(draw, PaintCommand::GlyphRun { color: RED, .. }))
        );
        assert_eq!(
            commands
                .iter()
                .filter(|draw| matches!(draw, PaintCommand::Rect { color: YELLOW, .. }))
                .count(),
            2,
        );
        assert!(commands.iter().all(|draw| match draw {
            PaintCommand::PushTransform { transform } => transform.is_translation(),
            _ => true,
        }));
    }
}
