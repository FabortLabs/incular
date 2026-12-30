#![cfg(debug_assertions)]

use incular_config::{Clip, Constraints};
use incular_core::{Color, DiagnosticLevel, FlutterError, Offset, Rect, Size};
use incular_rendering::{Brush, DisplayList, PaintCommand, TileMode};
use incular_widgets::{Center, Column, SizedBox, UnconstrainedBox, Widget, internal::WidgetTree};
use std::{cell::RefCell, rc::Rc};

const VIEW: Size = Size {
    width: 800.,
    height: 600.,
};
const CHILD_COLOR: Color = Color::rgba(23, 42, 170, 255);

fn scene(flex: bool, height: Option<f32>, clip: Clip, colored: bool) -> Widget {
    let child = if colored {
        Widget::box_(Size::new(200., 200.), CHILD_COLOR)
    } else {
        SizedBox::square(200.).into()
    };
    let body: Widget = if flex {
        Column::new([child]).clip_behavior(clip).into()
    } else {
        UnconstrainedBox::new(child).clip_behavior(clip).into()
    };
    Center::new(if let Some(height) = height {
        Widget::from(SizedBox::new().height(height).child(body))
    } else {
        // Preserve the same wrapper and child identity across rebuilds.
        Widget::from(SizedBox::new().child(body))
    })
    .into()
}

struct Host {
    tree: WidgetTree,
}

impl Host {
    fn new(widget: Widget) -> Self {
        let mut tree = WidgetTree::new();
        tree.mount(widget).unwrap();
        Self { tree }
    }

    fn update(&mut self, widget: Widget) {
        self.tree.update(self.tree.root().unwrap(), widget).unwrap();
    }

    fn paint(&mut self) -> DisplayList {
        self.tree.layout(Constraints::tight(VIEW)).unwrap();
        self.tree
            .update_compositor(std::time::Instant::now())
            .unwrap();
        let display = self.tree.paint();
        self.tree.verify_invariants().unwrap();
        display
    }
}

fn marker(rect: Rect) -> (Offset, Size) {
    (rect.origin, rect.size)
}

fn markers(list: &DisplayList) -> Vec<(Offset, Size)> {
    list.expanded()
        .commands()
        .iter()
        .filter_map(|command| {
            if let PaintCommand::RRect {
                rrect,
                brush: Brush::LinearGradient(gradient),
            } = command
            {
                assert_eq!(gradient.start.x, gradient.start.y);
                let direction = gradient.end - gradient.start;
                assert!((direction.x - 10.).abs() < 0.0001);
                assert!((direction.y - 10.).abs() < 0.0001);
                assert_eq!(gradient.tile_mode, TileMode::Repeated);
                assert_eq!(
                    gradient
                        .stops
                        .as_slice()
                        .iter()
                        .filter(|stop| stop.offset == 0.25)
                        .count(),
                    2
                );
                assert_eq!(
                    gradient
                        .stops
                        .as_slice()
                        .iter()
                        .filter(|stop| stop.offset == 0.75)
                        .count(),
                    2
                );
                assert!(
                    gradient
                        .stops
                        .as_slice()
                        .iter()
                        .all(|stop| stop.color.alpha == 191)
                );
                Some(marker(rrect.rect))
            } else {
                None
            }
        })
        .collect()
}

#[test]
fn a_fitting_constraints_transform_paints_no_indicator_or_diagnostic() {
    let mut host = Host::new(scene(false, None, Clip::None, false));
    assert!(markers(&host.paint()).is_empty());
    assert!(host.tree.take_constraint_overflow_diagnostics().is_empty());
}

#[test]
fn constraint_overflow_paints_both_edges_but_reports_only_once() {
    let view = || scene(false, Some(100.), Clip::None, false);
    let mut host = Host::new(view());
    let expected = [
        (Offset::ZERO, Size::new(200., 10.)),
        (Offset::new(0., 90.), Size::new(200., 10.)),
    ];
    assert_eq!(markers(&host.paint()), expected);
    let reports = host.tree.take_constraint_overflow_diagnostics();
    assert_eq!(reports.len(), 1);
    assert_eq!(reports[0].level(), incular_core::DiagnosticLevel::Summary);
    assert_eq!(
        reports[0].to_string(),
        "A RenderConstraintsTransformBox overflowed by 50 pixels on the top and 50 pixels on the bottom."
    );

    host.update(view());
    assert_eq!(markers(&host.paint()), expected);
    assert!(host.tree.take_constraint_overflow_diagnostics().is_empty());
}

/// Flutter's `_reportOverflow`: every first overflow also goes through
/// `FlutterError.reportError`, which prints it.
#[test]
fn overflows_are_reported_as_framework_errors_once() {
    for (flex, widget, amount) in [
        (true, "Column", "overflowed by 100 pixels on the bottom."),
        (
            false,
            "UnconstrainedBox",
            "overflowed by 50 pixels on the top and 50 pixels on the bottom.",
        ),
    ] {
        let reports = Rc::new(RefCell::new(Vec::new()));
        let sink = reports.clone();
        FlutterError::with_error_handler(
            move |details| {
                sink.borrow_mut().push((
                    details.summary().to_string(),
                    details
                        .to_diagnostics_node()
                        .to_string_deep(DiagnosticLevel::Info),
                ));
            },
            || {
                let view = || scene(flex, Some(100.), Clip::None, false);
                let mut host = Host::new(view());
                host.paint();
                host.update(view());
                host.paint();
            },
        );
        let reports = reports.borrow();
        assert_eq!(reports.len(), 1, "{reports:?}");
        let summary = &reports[0].0;
        assert!(
            summary.starts_with(&format!("{widget} at {}:", file!())),
            "{summary}"
        );
        assert!(summary.ends_with(amount), "{summary}");
        assert!(reports[0].1.contains("during layout"), "{}", reports[0].1);
        assert!(reports[0].1.contains("fix: "), "{}", reports[0].1);
    }
}

#[test]
fn zero_sized_overflow_paints_no_indicator_or_report() {
    let mut host = Host::new(scene(false, Some(0.), Clip::None, false));
    assert!(markers(&host.paint()).is_empty());
    assert!(host.tree.take_constraint_overflow_diagnostics().is_empty());
}

#[test]
fn flex_indicators_appear_only_for_nonzero_overflowing_boxes() {
    let view = |height| scene(true, height, Clip::None, false);
    let mut host = Host::new(view(None));
    assert!(markers(&host.paint()).is_empty());
    assert!(host.tree.take_flex_overflow_diagnostics().is_empty());

    host.update(view(Some(100.)));
    assert_eq!(
        markers(&host.paint()),
        [(Offset::new(0., 90.), Size::new(200., 10.))]
    );
    let reports = host.tree.take_flex_overflow_diagnostics();
    assert_eq!(reports.len(), 1);
    assert_eq!(
        reports[0].to_string(),
        "A RenderFlex overflowed by 100 pixels on the bottom."
    );

    host.update(view(Some(0.)));
    assert!(markers(&host.paint()).is_empty());
    assert!(host.tree.take_flex_overflow_diagnostics().is_empty());
}

#[test]
fn constraint_indicators_are_above_children_and_disappear_when_clipped() {
    let mut host = Host::new(scene(false, Some(100.), Clip::None, true));
    let list = host.paint().expanded();
    let commands = list.commands();
    let child = commands
        .iter()
        .position(|op| matches!(op, PaintCommand::Rect { color, .. } if *color == CHILD_COLOR))
        .unwrap();
    let stripe = commands
        .iter()
        .position(|op| {
            matches!(
                op,
                PaintCommand::RRect {
                    brush: Brush::LinearGradient(_),
                    ..
                }
            )
        })
        .unwrap();
    assert!(child < stripe);
    assert!(
        commands[stripe..]
            .iter()
            .any(|op| matches!(op, PaintCommand::GlyphRun { .. }))
    );
    host.update(scene(false, Some(100.), Clip::HardEdge, true));
    assert!(markers(&host.paint()).is_empty());
}

#[test]
fn an_existing_indicator_clears_after_only_the_child_shrinks() {
    let view = |height| {
        Center::new(SizedBox::new().height(100.).child(UnconstrainedBox::new(
            SizedBox::new().width(200.).height(height),
        )))
        .into()
    };
    let mut host = Host::new(view(200.));
    assert_eq!(markers(&host.paint()).len(), 2);
    assert_eq!(host.tree.take_constraint_overflow_diagnostics().len(), 1);
    host.update(view(80.));
    assert!(markers(&host.paint()).is_empty());
    host.update(view(200.));
    assert_eq!(markers(&host.paint()).len(), 2);
    assert!(host.tree.take_constraint_overflow_diagnostics().is_empty());
}

#[test]
fn unconstrained_square_warns_only_for_the_default_and_explicit_none() {
    for setting in [
        None,
        Some(Clip::None),
        Some(Clip::HardEdge),
        Some(Clip::AntiAlias),
        Some(Clip::AntiAliasWithSaveLayer),
    ] {
        let proxy = UnconstrainedBox::new(SizedBox::square(400.));
        let mut host = Host::new(
            Center::new(SizedBox::square(200.).child(match setting {
                None => proxy,
                Some(clip) => proxy.clip_behavior(clip),
            }))
            .into(),
        );
        host.paint();
        let reports = host.tree.take_constraint_overflow_diagnostics();
        if matches!(setting, None | Some(Clip::None)) {
            assert_eq!(reports.len(), 1, "setting {setting:?}");
            let [report] = reports.as_slice() else {
                unreachable!()
            };
            assert_eq!(report.level(), incular_core::DiagnosticLevel::Summary);
            assert!(
                report
                    .to_string()
                    .starts_with("A RenderConstraintsTransformBox overflowed")
            );
            assert_eq!(
                [report.left, report.top, report.right, report.bottom],
                [100.; 4]
            );
        } else {
            assert!(reports.is_empty(), "setting {setting:?}");
        }
    }
}

#[test]
fn flex_reports_and_paints_exact_overflow_for_every_clip_mode() {
    use incular_rendering::ClipCoverage;

    let bounds = Rect::from_origin_size(Offset::ZERO, Size::new(100., 100.));
    for (mode, expected_clip) in [
        (None, None),
        (Some(Clip::None), None),
        (Some(Clip::HardEdge), Some((ClipCoverage::HardEdge, false))),
        (
            Some(Clip::AntiAlias),
            Some((ClipCoverage::AntiAlias, false)),
        ),
        (
            Some(Clip::AntiAliasWithSaveLayer),
            Some((ClipCoverage::AntiAliasWithSaveLayer, true)),
        ),
    ] {
        let child = Widget::box_(Size::new(200., 200.), CHILD_COLOR);
        let flex = Column::new([child]);
        let mut tree = WidgetTree::new();
        let root = tree
            .mount(if let Some(mode) = mode {
                flex.clip_behavior(mode).into()
            } else {
                flex.into()
            })
            .unwrap();
        tree.layout(Constraints::at_most(100., 100.)).unwrap();
        let list = tree.try_paint().unwrap().expanded();

        assert_eq!(tree.element_bounds(root), Some(bounds));
        assert_eq!(
            markers(&list),
            [(Offset::new(0., 90.), Size::new(100., 10.))]
        );
        let reports = tree.take_flex_overflow_diagnostics();
        let [report] = reports.as_slice() else {
            panic!("one report even when clipped: {mode:?}")
        };
        assert_eq!(report.render, tree.render_id(root).unwrap());
        assert_eq!(
            report.to_string(),
            "A RenderFlex overflowed by 100 pixels on the bottom."
        );
        assert!(tree.take_flex_overflow_diagnostics().is_empty());

        let ops = list.commands();
        let child = ops
            .iter()
            .position(|op| {
                matches!(
                    op, PaintCommand::Rect {color, ..} if *color == CHILD_COLOR
                )
            })
            .unwrap();
        let stripe = ops
            .iter()
            .position(|op| {
                matches!(
                    op,
                    PaintCommand::RRect {
                        brush: Brush::LinearGradient(_),
                        ..
                    }
                )
            })
            .unwrap();
        assert!(child < stripe);
        assert!(
            ops[stripe..]
                .iter()
                .any(|op| matches!(op, PaintCommand::GlyphRun { .. }))
        );
        let clips: Vec<_> = ops
            .iter()
            .enumerate()
            .filter_map(|(index, op)| match op {
                PaintCommand::PushClip { rect } => {
                    Some((index, *rect, (ClipCoverage::HardEdge, false)))
                }
                PaintCommand::PushClipRRect {
                    rrect,
                    coverage,
                    isolation,
                } => Some((index, rrect.rect, (*coverage, isolation.is_some()))),
                _ => None,
            })
            .collect();
        if let Some(expected) = expected_clip {
            let [(before, clip_rect, coverage)] = clips.as_slice() else {
                panic!("one child clip")
            };
            let after = ops
                .iter()
                .position(|op| matches!(op, PaintCommand::PopClip))
                .unwrap();
            assert_eq!((*clip_rect, *coverage), (bounds, expected));
            assert!(*before < child && child < after && after < stripe);
        } else {
            assert!(clips.is_empty());
        }
    }
}

#[test]
fn constraints_transform_reports_max_finite_overflow_only_without_a_clip() {
    use incular_rendering::ClipCoverage;
    use incular_widgets::ConstraintsTransformBox;

    let view = Constraints::at_most(800., 600.);
    for (mode, coverage) in [
        (None, None),
        (Some(Clip::None), None),
        (Some(Clip::HardEdge), Some(ClipCoverage::HardEdge)),
        (Some(Clip::AntiAlias), Some(ClipCoverage::AntiAlias)),
        (
            Some(Clip::AntiAliasWithSaveLayer),
            Some(ClipCoverage::AntiAliasWithSaveLayer),
        ),
    ] {
        // Use the largest finite value the native layout accepts, as the
        // Flutter fixture does in its own coordinate precision.
        let child = Widget::box_(Size::new(f32::MAX, f32::MAX), CHILD_COLOR);
        let proxy =
            ConstraintsTransformBox::new(ConstraintsTransformBox::width_unconstrained, child);
        let mut tree = WidgetTree::new();
        let root = tree
            .mount(match mode {
                Some(mode) => proxy.clip_behavior(mode).into(),
                None => proxy.into(),
            })
            .unwrap();
        tree.layout(view).unwrap();
        let [child] = tree.children(root).unwrap() else {
            panic!("constraint child must remain mounted")
        };
        let child = tree.element_bounds(*child).unwrap();
        assert_eq!(child.origin, Offset::new(-f32::MAX / 2., 0.));
        assert_eq!(child.size, Size::new(f32::MAX, 600.));
        let bounds = tree.element_bounds(root).unwrap();
        assert_eq!(
            bounds,
            Rect::from_origin_size(Offset::ZERO, Size::new(800., 600.))
        );

        let painted = tree.try_paint().unwrap();
        let actual_clips: Vec<_> = painted
            .expanded()
            .commands()
            .iter()
            .filter_map(|op| match op {
                PaintCommand::PushClip { rect } => Some((*rect, ClipCoverage::HardEdge)),
                PaintCommand::PushClipRRect {
                    rrect, coverage, ..
                } => Some((rrect.rect, *coverage)),
                _ => None,
            })
            .collect();
        assert_eq!(
            actual_clips,
            coverage
                .map(|coverage| (bounds, coverage))
                .into_iter()
                .collect::<Vec<_>>()
        );
        let reports = tree.take_constraint_overflow_diagnostics();
        if coverage.is_none() {
            let [report] = reports.as_slice() else {
                panic!("unclipped maximum should report {mode:?}")
            };
            assert_eq!(report.left, f64::from(f32::MAX) / 2.);
            assert_eq!(report.right, f64::from(f32::MAX) / 2.);
            assert_eq!([report.top, report.bottom], [0., 0.]);
            assert_eq!(markers(&painted).len(), 2);
        } else {
            assert!(reports.is_empty());
            assert!(markers(&painted).is_empty());
        }
    }
}

#[test]
fn every_label_rotates_around_its_own_marker_anchor() {
    let mut host = Host::new(
        Center::new(SizedBox::square(200.).child(UnconstrainedBox::new(SizedBox::square(400.))))
            .into(),
    );
    let scene = host.paint();
    let transforms: Vec<_> = scene
        .expanded()
        .commands()
        .windows(3)
        .filter_map(|ops| match ops {
            [
                PaintCommand::RRect {
                    brush: Brush::LinearGradient(_),
                    ..
                },
                PaintCommand::PushTransform { transform },
                PaintCommand::Rect {
                    rect,
                    color: Color::WHITE,
                },
            ] => Some((*transform, *rect)),
            _ => None,
        })
        .collect();
    let anchors = [
        (Offset::new(8.5, 100.), Offset::new(-1., 0.)),
        (Offset::new(191.5, 100.), Offset::new(1., 0.)),
        (Offset::new(100., 1.), Offset::new(0., 1.)),
        (Offset::new(100., 191.5), Offset::new(0., 1.)),
    ];
    assert_eq!(transforms.len(), anchors.len());
    for ((transform, rect), (anchor, local_down)) in transforms.into_iter().zip(anchors) {
        assert!(rect.size.width > 0.);
        let top_center = Offset::new(rect.size.width * 0.5, 0.);
        let transformed = transform.transform_point(top_center);
        assert!((transformed.x - anchor.x).abs() < 0.0001, "{transformed:?}");
        assert!((transformed.y - anchor.y).abs() < 0.0001, "{transformed:?}");
        let down = transform.transform_point(top_center + Offset::new(0., 1.)) - transformed;
        assert!((down.x - local_down.x).abs() < 0.0001);
        assert!((down.y - local_down.y).abs() < 0.0001);
    }
}

#[test]
fn rejecting_a_missing_direction_cannot_leave_a_stale_overflow_indicator() {
    let mut host = Host::new(
        incular_widgets::Row::new([Widget::box_(Size::new(925., 50.), CHILD_COLOR)])
            .text_direction(incular_config::TextDirection::Ltr)
            .into(),
    );
    let original = host.tree.root().unwrap();
    let render = host.tree.render_id(original).unwrap();
    let painted = host.paint();
    assert_eq!(
        markers(&painted),
        [(Offset::new(720., 0.), Size::new(80., 600.))]
    );
    let warnings = host.tree.take_flex_overflow_diagnostics();
    assert_eq!(warnings.len(), 1);
    assert_eq!(
        warnings[0].to_string(),
        "A RenderFlex overflowed by 125 pixels on the right."
    );

    let no_direction = incular_widgets::Row::new(std::iter::empty::<Widget>()).into();
    assert!(matches!(
        host.tree.update(original, no_direction),
        Err(incular_widgets::internal::TreeError::MissingDirectionality { widget: "Flex", .. })
    ));
    // A rejected descriptor must not partially remove the old child,
    // clear its retained placement, or fabricate a second error.
    assert_eq!(host.tree.render_id(original), Some(render));
    assert_eq!(markers(&host.paint()), markers(&painted));
    assert!(host.tree.take_flex_overflow_diagnostics().is_empty());

    host.update(
        incular_widgets::Row::new(std::iter::empty::<Widget>())
            .text_direction(incular_config::TextDirection::Ltr)
            .into(),
    );
    for _ in 0..2 {
        let display = host.paint();
        assert!(markers(&display).is_empty());
        assert!(display.commands().iter().all(|command| !matches!(
            command,
            PaintCommand::Rect { color, .. } if *color == CHILD_COLOR
        )));
        assert!(host.tree.take_flex_overflow_diagnostics().is_empty());
        assert_eq!(host.tree.render_id(original), Some(render));
    }
}

/// Flutter's `RenderFlex` overflow message picks its precision from the
/// size of the overflow (`debug_overflow_indicator.dart`).
#[test]
fn overflow_summary_uses_flutter_precision_thresholds() {
    for (pixels, expected) in [
        (125., "125"),
        (12.5, "13"),
        (10., "10.0"),
        (1.125, "1.1"),
        (1., "1.00"),
        (0.5, "0.500"),
        (0.3125, "0.313"),
    ] {
        // A render object reports only its first overflow.
        let mut host = Host::new(scene(true, Some(200. - pixels), Clip::None, false));
        host.paint();
        let reports = host.tree.take_flex_overflow_diagnostics();
        assert_eq!(
            reports.iter().map(ToString::to_string).collect::<Vec<_>>(),
            [format!(
                "A RenderFlex overflowed by {expected} pixels on the bottom."
            )],
            "{pixels} px"
        );
    }
}
