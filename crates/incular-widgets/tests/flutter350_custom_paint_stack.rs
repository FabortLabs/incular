//! Real CustomPaint recording boundaries, not a fake canvas save counter.
use std::{cell::RefCell, rc::Rc};

use incular_config::Constraints;
use incular_core::{Color, FlutterError, Offset, Rect, Size, Transform};
use incular_rendering::{Canvas, DisplayList, PaintCommand};
use incular_widgets::{CustomPaint, CustomPainter, Widget, internal::WidgetTree};

const VIEW: Size = Size {
    width: 70.,
    height: 40.,
};
const BAD_COLOR: Color = Color::rgba(196, 56, 40, 255);
const CHILD_COLOR: Color = Color::rgba(29, 186, 70, 255);
const RECOVERED_COLOR: Color = Color::rgba(82, 99, 232, 255);

#[derive(Clone, Copy)]
struct Broken(i32);

impl CustomPainter for Broken {
    fn paint(&self, _: Size) -> DisplayList {
        let mut list = DisplayList::new();
        for _ in 0..self.0.unsigned_abs() {
            list.push(if self.0 > 0 {
                PaintCommand::PushTransform {
                    transform: Transform::translation(Offset::new(30., 0.)),
                }
            } else {
                PaintCommand::PopTransform
            });
        }
        list.push(PaintCommand::Rect {
            rect: Rect::from_origin_size(Offset::ZERO, Size::new(11., 9.)),
            color: BAD_COLOR,
        });
        list
    }

    fn should_repaint(&self, old: &Self) -> bool {
        self.0 != old.0
    }
}

fn has_color(list: &DisplayList, color: Color) -> bool {
    list.expanded().commands().iter().any(
        |command| matches!(command, PaintCommand::Rect { color: actual, .. } if *actual == color),
    )
}

#[test]
fn recording_reports_extra_saves_and_restores_without_poisoning_its_child() {
    let reports = Rc::new(RefCell::new(Vec::new()));
    FlutterError::with_error_handler(
        {
            let reports = reports.clone();
            move |details| reports.borrow_mut().push(details.to_string())
        },
        || {
            for delta in [1_i32, -1, 2, -2] {
                let painter = CustomPaint::from_painter(VIEW, Broken(delta))
                    .child(Widget::box_(VIEW, CHILD_COLOR));
                let mut tree = WidgetTree::new();
                tree.mount(painter.into()).unwrap();
                tree.layout(Constraints::tight(VIEW)).unwrap();
                let list = tree.paint();
                let reports = reports.take();
                assert_eq!(reports.len(), 1, "delta {delta}");
                let report = &reports[0];
                assert!(report.contains("during paint()"), "{report}");
                assert!(report.contains("Broken"), "{report}");
                assert!(
                    report.contains(if delta.abs() == 1 {
                        "1 more time"
                    } else {
                        "2 more times"
                    }),
                    "{report}"
                );
                assert!(
                    report.contains(if delta > 0 {
                        "pair each call to save"
                    } else {
                        "only call restore()"
                    }),
                    "{report}"
                );
                assert!(has_color(&list, CHILD_COLOR));
                assert!(!has_color(&list, BAD_COLOR));
            }
        },
    );
}

struct PanicsWhileFinishing;

impl CustomPainter for PanicsWhileFinishing {
    fn paint(&self, _: Size) -> DisplayList {
        let mut canvas = Canvas::default();
        canvas.save_clip(Rect::from_origin_size(Offset::ZERO, Size::new(1., 1.)));
        canvas.try_finish().expect("balanced display list")
    }

    fn should_repaint(&self, _: &Self) -> bool {
        true
    }
}

#[test]
fn a_real_canvas_failure_discards_only_the_foreground_and_next_frame_recovers() {
    let reports = Rc::new(RefCell::new(Vec::new()));
    let child = || Widget::box_(VIEW, CHILD_COLOR);
    let mut tree = WidgetTree::new();
    let root = tree
        .mount(
            CustomPaint::new(VIEW, DisplayList::new())
                .foreground_painter(PanicsWhileFinishing)
                .child(child())
                .into(),
        )
        .unwrap();
    tree.layout(Constraints::tight(VIEW)).unwrap();
    let first = FlutterError::with_error_handler(
        {
            let reports = reports.clone();
            move |details| {
                reports
                    .borrow_mut()
                    .push(details.summary().as_str().to_owned())
            }
        },
        || tree.paint(),
    );
    assert!(has_color(&first, CHILD_COLOR));
    assert!(
        reports
            .borrow()
            .iter()
            .any(|report| report.contains("balanced display list"))
    );

    let mut good = Canvas::default();
    good.rect(
        Rect::from_origin_size(Offset::ZERO, Size::new(20., 40.)),
        RECOVERED_COLOR,
    );
    tree.update(
        root,
        CustomPaint::new(VIEW, good.finish()).child(child()).into(),
    )
    .unwrap();
    tree.layout(Constraints::tight(VIEW)).unwrap();
    assert!(has_color(&tree.paint(), RECOVERED_COLOR));
}

#[test]
fn difference_clip_validates_balance_without_discarding_a_valid_painter() {
    use incular_rendering::ClipOp;

    let hole = Rect::from_origin_size(Offset::new(3., 3.), Size::new(4., 4.));
    let mut canvas = Canvas::default();
    canvas.save_clip_rect(hole, ClipOp::Difference, true);
    canvas.rect(Rect::from_origin_size(Offset::ZERO, VIEW), RECOVERED_COLOR);
    canvas.restore();

    let mut tree = WidgetTree::new();
    tree.mount(
        CustomPaint::new(VIEW, canvas.finish())
            .child(Widget::box_(VIEW, CHILD_COLOR))
            .into(),
    )
    .unwrap();
    tree.layout(Constraints::tight(VIEW)).unwrap();
    let painted = tree.paint().expanded();
    assert!(has_color(&painted, CHILD_COLOR));
    assert!(
        painted.commands().windows(3).any(|commands| matches!(
            commands,
            [
                PaintCommand::PushClipRectDifference { rect, is_anti_alias: true },
                PaintCommand::Rect { color, .. },
                PaintCommand::PopClip
            ] if *rect == hole && *color == RECOVERED_COLOR
        )),
        "balanced hole, paint, and restore must survive mounted CustomPaint"
    );
}

#[test]
fn a_balanced_opacity_layer_survives_mounted_custom_paint() {
    let mut canvas = Canvas::default();
    canvas.save_opacity_layer(None, 0.5);
    canvas.rect(Rect::from_origin_size(Offset::ZERO, VIEW), RECOVERED_COLOR);
    canvas.restore();
    assert_eq!(canvas.save_depth(), 0);
    let painter = CustomPaint::new(VIEW, canvas.finish()).child(Widget::box_(VIEW, CHILD_COLOR));
    let mut tree = WidgetTree::new();
    tree.mount(painter.into()).unwrap();
    tree.layout(Constraints::tight(VIEW)).unwrap();
    let frame = tree.paint().expanded();
    assert!(has_color(&frame, CHILD_COLOR));
    assert!(frame.commands().windows(3).any(|commands| matches!(
        commands,
        [
            PaintCommand::PushCanvasLayer { bounds: None, paint },
            PaintCommand::Rect { color, .. },
            PaintCommand::PopEffect,
        ] if paint.opacity == 128. / 255. && *color == RECOVERED_COLOR
    )));
}

/// The painter's box is left of the clip, but what it draws is inside.
#[test]
fn a_shape_outside_the_painters_box_is_kept_with_any_blend_mode() {
    use incular_rendering::{BlendMode, Paint};
    use incular_widgets::ClipRect;

    for mode in [BlendMode::SrcOver, BlendMode::Plus, BlendMode::Multiply] {
        let mut canvas = Canvas::default();
        canvas.draw_circle(
            Offset::new(130., 20.),
            10.,
            &Paint::new().color(RECOVERED_COLOR).blend_mode(mode),
        );
        let painter: Widget = CustomPaint::new(VIEW, canvas.finish()).into();
        let shifted = incular_widgets::Transform::new(
            Transform::translation(Offset::new(-100., 0.)),
            painter,
        );
        let mut tree = WidgetTree::new();
        tree.mount(ClipRect::new(shifted).into()).unwrap();
        tree.layout(Constraints::tight(VIEW)).unwrap();
        let frame = tree.paint().expanded();
        assert!(
            frame.commands().iter().any(|command| matches!(
                command,
                PaintCommand::FillPath { .. } | PaintCommand::FilteredPath { .. }
            )),
            "{mode:?} shape was culled with its painter's box"
        );
    }
}

#[test]
fn a_linear_triangle_mesh_is_retained_by_mounted_custom_paint() {
    use incular_rendering::{BlendMode, GradientStops, LinearGradient, VertexMode, Vertices};

    let positions = [Offset::ZERO, Offset::new(30., 0.), Offset::new(0., 20.)];
    let geometry = Vertices::new(VertexMode::Triangles, &positions, None).unwrap();
    let shader = LinearGradient::new(
        Offset::ZERO,
        Offset::new(30., 0.),
        GradientStops::even(&[Color::BLACK, Color::WHITE]),
    );
    let mut canvas = Canvas::default();
    canvas.save_clip(Rect::from_origin_size(Offset::ZERO, VIEW));
    canvas.draw_linear_gradient_vertices(&geometry, shader, BlendMode::Src, 0.5);
    canvas.restore();
    let mut tree = WidgetTree::new();
    tree.mount(
        CustomPaint::new(VIEW, canvas.finish())
            .child(Widget::box_(VIEW, CHILD_COLOR))
            .into(),
    )
    .unwrap();
    tree.layout(Constraints::tight(VIEW)).unwrap();
    let frame = tree.paint().expanded();
    assert!(has_color(&frame, CHILD_COLOR));
    assert!(frame.commands().windows(3).any(|commands| matches!(
        commands,
        [
            PaintCommand::PushClip { .. },
            PaintCommand::GradientVertices {
                vertices, color_blend: BlendMode::Src, opacity: 128, ..
            },
            PaintCommand::PopClip,
        ] if *vertices == geometry
    )));
}

#[derive(Clone, Copy)]
struct FinishedPainter(i32);

impl CustomPainter for FinishedPainter {
    fn paint(&self, _: Size) -> DisplayList {
        let mut canvas = Canvas::default();
        for _ in 0..self.0.unsigned_abs() {
            if self.0 > 0 {
                canvas.save_opacity_layer(None, 0.5);
            } else {
                canvas.restore();
            }
        }
        let color = if self.0 == 0 {
            RECOVERED_COLOR
        } else {
            BAD_COLOR
        };
        canvas.rect(Rect::from_origin_size(Offset::ZERO, VIEW), color);
        canvas.finish()
    }

    fn should_repaint(&self, old: &Self) -> bool {
        self.0 != old.0
    }
}

#[test]
fn auto_balanced_canvas_painter_is_diagnosed_while_its_retained_child_recovers() {
    use incular_widgets::{Focus, FocusNode};

    let key = "painted child".into();
    let node = FocusNode::new();
    let render = |delta| {
        Widget::from(
            CustomPaint::new(VIEW, DisplayList::new())
                .foreground_painter(FinishedPainter(delta))
                .child(
                    Widget::from(Focus::new(Widget::box_(VIEW, CHILD_COLOR)).node(node.clone()))
                        .with_key("painted child"),
                ),
        )
    };
    let mut tree = WidgetTree::new();
    tree.enable_hosted_focus();
    let root = tree.mount(render(0)).unwrap();
    tree.layout(Constraints::tight(VIEW)).unwrap();
    let child = tree.element_with_key(&key).unwrap();
    let child_render = tree.render_id(child).unwrap();
    tree.sync_hosted_focus_chain(Some(child));
    assert!(node.has_primary_focus());
    assert!(has_color(&tree.paint(), RECOVERED_COLOR));
    let notes = Rc::new(RefCell::new(Vec::new()));
    FlutterError::with_error_handler(
        {
            let notes = notes.clone();
            move |details| {
                notes
                    .borrow_mut()
                    .push(details.summary().as_str().to_owned())
            }
        },
        || {
            for delta in [1, -1, 2, -2, 0] {
                tree.update(root, render(delta)).unwrap();
                tree.layout(Constraints::tight(VIEW)).unwrap();
                let painted = tree.try_paint().unwrap();
                assert_eq!(tree.element_with_key(&key), Some(child));
                assert_eq!(tree.render_id(child), Some(child_render));
                assert!(node.has_primary_focus());
                assert!(has_color(&painted, CHILD_COLOR));
                assert!(!has_color(&painted, BAD_COLOR));
                assert_eq!(has_color(&painted, RECOVERED_COLOR), delta == 0);
                let captured = notes.take();
                assert_eq!(captured.len(), usize::from(delta != 0));
                if let [message] = captured.as_slice() {
                    let expectation = if delta < 0 {
                        "called canvas.restore()"
                    } else {
                        "called canvas.save()"
                    };
                    assert!(message.contains(expectation), "{message}");
                    assert!(
                        message.contains(&format!("{} more time", delta.unsigned_abs())),
                        "{message}"
                    );
                }
                let quiet = tree.try_paint().unwrap();
                assert!(notes.borrow().is_empty(), "idle frame repeats the error");
                assert_eq!(has_color(&quiet, RECOVERED_COLOR), delta == 0);
            }
        },
    );
}
