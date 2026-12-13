use std::{cell::RefCell, rc::Rc};

use incular_config::{Constraints, TextDirection};
use incular_core::{Offset, Size};
use incular_rendering::{DisplayList, PaintCommand};
use incular_widgets::{
    Center, CustomPaint, CustomPainter, Directionality, LayoutBuilder, SizedBox, Text, Transform,
    Widget,
    internal::{Key, RenderKind, WidgetTree},
};

type PaintTrace = Rc<RefCell<Vec<Offset>>>;
const TARGET: Key = Key::Value(813);

struct PaintSpy {
    fraction: f64,
    trace: PaintTrace,
}

impl CustomPainter for PaintSpy {
    fn paint(&self, size: Size) -> DisplayList {
        self.trace.borrow_mut().push(Offset::new(
            (f64::from(size.width) * self.fraction) as f32,
            (f64::from(size.height) * self.fraction) as f32,
        ));
        DisplayList::new()
    }

    fn should_repaint(&self, old: &Self) -> bool {
        self.fraction != old.fraction
    }
}

#[test]
fn equal_build_key_keeps_the_child_while_its_paint_offset_changes() {
    let builds = Rc::new(RefCell::new(Vec::new()));
    let paints = PaintTrace::default();
    let scene = |text: &'static str, fraction: f64| {
        let log = builds.clone();
        let layout = LayoutBuilder::new(move |_, bounds| {
            assert_eq!(bounds, Constraints::tight(Size::new(100., 100.)));
            log.borrow_mut().push(text);
            Widget::from(Text::new(text)).with_key(TARGET)
        })
        .rebuild_key(Key::Value(if text == "aaa" { 1 } else { 2 }));
        let offset = (100. * fraction) as f32;
        let move_by = Offset::new(offset, offset);
        let painted = CustomPaint::from_painter(
            Size::new(100., 100.),
            PaintSpy {
                fraction,
                trace: paints.clone(),
            },
        )
        .child(Transform::translation(move_by, layout));
        Widget::from(Directionality::new(
            TextDirection::Ltr,
            Center::new(SizedBox::square(100.).child(painted)),
        ))
    };
    let mut tree = WidgetTree::new();
    let root = tree.mount(scene("aaa", 0.2)).unwrap();
    let view = Constraints::tight(Size::new(800., 600.));
    let mut previous = None;
    for (frame, (text, fraction, offset, expected_builds)) in [
        ("aaa", 0.2, 20., 1),
        ("aaa", 0.4, 40., 1),
        ("bbb", 0.6, 60., 2),
    ]
    .into_iter()
    .enumerate()
    {
        if frame != 0 {
            tree.update(root, scene(text, fraction)).unwrap();
        }
        tree.layout(view).unwrap();
        let display = tree.paint();
        assert!(
            display
                .expanded()
                .commands()
                .iter()
                .any(|command| matches!(command, PaintCommand::GlyphRun { .. }))
        );
        let target = tree.element_with_key(&TARGET).unwrap();
        let render = tree.render_id(target).unwrap();
        assert_eq!(*previous.get_or_insert((target, render)), (target, render));
        let Some(RenderKind::Text { text: painted, .. }) = tree.render_object_kind(render) else {
            panic!("expected the actual painted text");
        };
        assert_eq!(painted.as_str(), text);
        let bounds = tree.element_bounds(target).unwrap();
        assert_eq!(bounds.origin, Offset::new(350. + offset, 250. + offset));
        assert_eq!(builds.borrow().len(), expected_builds);
        assert_eq!(paints.borrow().len(), frame + 1);
        assert_eq!(paints.borrow()[frame], Offset::new(offset, offset));
    }
    assert_eq!(*builds.borrow(), ["aaa", "bbb"]);
}

#[test]
fn the_latest_closure_runs_when_constraints_or_dependencies_change_at_an_equal_key() {
    let calls = Rc::new(RefCell::new(Vec::new()));
    let scene = |version, direction| {
        let calls = calls.clone();
        let builder = LayoutBuilder::new(move |context, bounds| {
            calls
                .borrow_mut()
                .push((version, context.text_direction(), bounds.biggest()));
            SizedBox::square(10.).into()
        })
        .rebuild_key(Key::Value(0));
        Widget::from(Directionality::new(direction, builder))
    };
    let mut tree = WidgetTree::new();
    let root = tree.mount(scene(1, TextDirection::Ltr)).unwrap();
    let first = Size::new(100., 100.);
    let second = Size::new(120., 100.);
    tree.layout(Constraints::tight(first)).unwrap();
    tree.update(root, scene(2, TextDirection::Ltr)).unwrap();
    tree.layout(Constraints::tight(first)).unwrap();
    assert_eq!(*calls.borrow(), [(1, Some(TextDirection::Ltr), first)]);
    tree.layout(Constraints::tight(second)).unwrap();
    tree.update(root, scene(3, TextDirection::Rtl)).unwrap();
    tree.layout(Constraints::tight(second)).unwrap();
    assert_eq!(
        *calls.borrow(),
        [
            (1, Some(TextDirection::Ltr), first),
            (2, Some(TextDirection::Ltr), second),
            (3, Some(TextDirection::Rtl), second),
        ]
    );
}
