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
    list.commands().iter().any(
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
        canvas.finish()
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
    let painted = tree.paint();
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
    let frame = tree.paint();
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
    let frame = tree.paint();
    assert!(has_color(&frame, CHILD_COLOR));
    assert!(frame.commands().windows(3).any(|commands| matches!(
        commands,
        [
            PaintCommand::PushClip { .. },
            PaintCommand::LinearGradientVertices {
                vertices, color_blend: BlendMode::Src, opacity: 128, ..
            },
            PaintCommand::PopClip,
        ] if *vertices == geometry
    )));
}
