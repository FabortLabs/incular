//! FittedBox clips only actual visual overflow.
use incular_config::{Clip, Constraints};
use incular_core::{Color, Offset, Rect, Size};
use incular_rendering::{ClipCoverage, PaintCommand};
use incular_widgets::{
    BoxFit, FittedBox, Widget,
    internal::{RenderKind, WidgetTree},
};

fn scene(fit: BoxFit, clip: Option<Clip>, child: Size) -> Widget {
    let fitted = FittedBox::new(Widget::box_(child, Color::WHITE)).fit(fit);
    match clip {
        Some(clip) => fitted.clip_behavior(clip).into(),
        None => fitted.into(),
    }
}

fn clips(tree: &mut WidgetTree) -> Vec<(Rect, ClipCoverage)> {
    tree.paint()
        .commands()
        .iter()
        .filter_map(|command| match command {
            PaintCommand::PushClip { rect } => Some((*rect, ClipCoverage::HardEdge)),
            PaintCommand::PushClipRRect {
                rrect, coverage, ..
            } => Some((rrect.rect, *coverage)),
            _ => None,
        })
        .collect()
}

/// widgets/fitted_box_test.dart:423, plus actual coverage and identity checks.
#[test]
fn a_retained_fitted_box_updates_clipping_without_relayout() {
    let mut tree = WidgetTree::new();
    let child = Size::new(100., 40.);
    let size = Size::new(40., 40.);
    let root = tree.mount(scene(BoxFit::None, None, child)).unwrap();
    let render = tree.render_id(root).unwrap();
    tree.layout(Constraints::tight(size)).unwrap();
    let layout_count = tree.diagnostics().layouts;
    for (setting, expected) in [
        (None, None),
        (Some(Clip::AntiAlias), Some(ClipCoverage::AntiAlias)),
        (
            Some(Clip::AntiAliasWithSaveLayer),
            Some(ClipCoverage::AntiAliasWithSaveLayer),
        ),
        (Some(Clip::HardEdge), Some(ClipCoverage::HardEdge)),
        (Some(Clip::None), None),
    ] {
        tree.update(root, scene(BoxFit::None, setting, child))
            .unwrap();
        tree.layout(Constraints::tight(size)).unwrap();
        assert_eq!(tree.render_id(root), Some(render));
        assert_eq!(tree.diagnostics().layouts, layout_count);
        assert!(matches!(tree.render_object_kind(render),
            Some(RenderKind::FittedBox { clip_behavior, .. })
                if *clip_behavior == setting.unwrap_or(Clip::None)
        ));
        assert_eq!(
            clips(&mut tree),
            expected
                .map(|c| (Rect::from_origin_size(Offset::ZERO, size), c))
                .into_iter()
                .collect::<Vec<_>>()
        );
    }
}

#[test]
fn only_cropped_fits_emit_a_clip() {
    let mut tree = WidgetTree::new();
    let root = tree
        .mount(scene(
            BoxFit::None,
            Some(Clip::HardEdge),
            Size::new(10., 10.),
        ))
        .unwrap();
    for w in [10., 50., 100.] {
        for h in [10., 50., 100.] {
            for cw in [10., 50., 100.] {
                for ch in [10., 50., 100.] {
                    let bounds = Size::new(w, h);
                    tree.update(
                        root,
                        scene(BoxFit::None, Some(Clip::HardEdge), Size::new(cw, ch)),
                    )
                    .unwrap();
                    tree.layout(Constraints::tight(bounds)).unwrap();
                    assert_eq!(clips(&mut tree).len(), usize::from(cw > w || ch > h));
                }
            }
        }
    }
    for (fit, expected) in [
        (BoxFit::Contain, false),
        (BoxFit::Cover, true),
        (BoxFit::Fill, false),
        (BoxFit::ScaleDown, false),
        (BoxFit::FitWidth, false),
        (BoxFit::FitHeight, true),
    ] {
        tree.update(root, scene(fit, Some(Clip::HardEdge), Size::new(100., 50.)))
            .unwrap();
        tree.layout(Constraints::tight(Size::new(40., 40.)))
            .unwrap();
        assert_eq!(clips(&mut tree).len(), usize::from(expected), "{fit:?}");
    }
    for source in [Size::new(100., 50.), Size::new(50., 100.)] {
        for (fit, expected) in [(BoxFit::Cover, 1), (BoxFit::Contain, 0)] {
            tree.update(root, scene(fit, Some(Clip::HardEdge), source))
                .unwrap();
            tree.layout(Constraints::tight(Size::new(40., 40.)))
                .unwrap();
            assert_eq!(clips(&mut tree).len(), expected, "{fit:?} with {source:?}");
        }
    }
}

fn received_fitted_pointer_downs(
    fit: BoxFit,
    clip: Clip,
    child_size: Size,
    translate: bool,
    xs: &[f32],
) -> Vec<(&'static str, Offset)> {
    use std::{cell::RefCell, rc::Rc, time::Instant};

    use incular_config::{Alignment, TextDirection};
    use incular_core::{PointerDeviceKind, PointerPhase, Transform as Affine};
    use incular_widgets::{
        HitTestBehavior, Listener, Positioned, RawPointerEvent, Stack, Transform,
    };

    let events = Rc::new(RefCell::new(Vec::new()));
    let listener = |name, size| {
        Listener::new(Widget::box_(size, Color::WHITE))
            .behavior(HitTestBehavior::Opaque)
            .on_pointer_down({
                let events = events.clone();
                move |event| events.borrow_mut().push((name, event.local_position))
            })
    };
    let child = Widget::from(listener("fit", child_size));
    let child = if translate {
        Transform::new(Affine::translation(Offset::new(-8., 0.)), child).into()
    } else {
        child
    };
    let host = Size::new(120., 80.);
    let stack = Stack::new([
        Widget::from(listener("behind", host)),
        Positioned::new(FittedBox::new(child).fit(fit).clip_behavior(clip))
            .left(40.)
            .top(20.)
            .width(40.)
            .height(40.)
            .into(),
    ])
    .alignment(Alignment::TOP_LEFT)
    .text_direction(TextDirection::Ltr);
    let mut tree = WidgetTree::new();
    tree.mount(stack.into()).unwrap();
    tree.layout(Constraints::tight(host)).unwrap();
    let _ = tree.paint();
    for (index, x) in xs.iter().enumerate() {
        let point = Offset::new(*x, 40.);
        let hit = tree.pointer_hit_test(point);
        assert_eq!(hit.target(), tree.hit_test(point));
        for (phase, buttons) in [(PointerPhase::Down, 1), (PointerPhase::Up, 0)] {
            tree.dispatch_raw_pointer_with_hit(
                0,
                RawPointerEvent::new(
                    index as u64 + 1,
                    1,
                    PointerDeviceKind::Touch,
                    buttons,
                    point,
                    phase,
                    Instant::now(),
                ),
                &hit,
            );
        }
    }
    events.take()
}

#[test]
fn fitting_paint_can_overflow_but_the_fitted_hit_box_cannot() {
    for clip in [Clip::None, Clip::HardEdge] {
        let actual = received_fitted_pointer_downs(
            BoxFit::Cover,
            clip,
            Size::new(80., 40.),
            false,
            &[25., 40., 55., 80., 95.],
        );
        assert_eq!(
            actual,
            [
                ("behind", Offset::new(25., 40.)),
                ("fit", Offset::new(20., 20.)),
                ("fit", Offset::new(35., 20.)),
                ("behind", Offset::new(80., 40.)),
                ("behind", Offset::new(95., 40.)),
            ],
            "{clip:?}"
        );
    }
}

#[test]
fn a_fitted_box_does_not_screen_out_translated_content_in_its_own_bounds() {
    let actual = received_fitted_pointer_downs(
        BoxFit::Contain,
        Clip::None,
        Size::new(20., 40.),
        true,
        &[41., 42., 45., 55., 62.],
    );
    assert_eq!(
        actual,
        [
            ("behind", Offset::new(41., 40.)),
            ("fit", Offset::new(0., 20.)),
            ("fit", Offset::new(3., 20.)),
            ("fit", Offset::new(13., 20.)),
            ("behind", Offset::new(62., 40.)),
        ]
    );
}
