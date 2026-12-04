use std::{cell::RefCell, rc::Rc};

use incular_config::Constraints;
use incular_core::{Color, Offset, Rect, Size, time::Instant};
use incular_rendering::{DisplayList, LayerKind, PaintCommand};
use incular_widgets::{
    CustomPaint, CustomPainter, CustomSingleChildLayout, Opacity, Semantics,
    SingleChildLayoutDelegate, SizedBox, Widget, internal::WidgetTree,
};

type Visits = Rc<RefCell<Vec<&'static str>>>;

struct Layout(&'static str, Visits);

impl SingleChildLayoutDelegate for Layout {
    fn get_size(&self, constraints: Constraints) -> Size {
        constraints.biggest()
    }

    fn get_constraints_for_child(&self, constraints: Constraints) -> Constraints {
        self.1.borrow_mut().push(self.0);
        constraints
    }

    fn should_relayout(&self, _: &Self) -> bool {
        false
    }
}

struct Paint(&'static str, Visits, Color);

impl CustomPainter for Paint {
    fn paint(&self, size: Size) -> DisplayList {
        self.1.borrow_mut().push(self.0);
        let mut list = DisplayList::new();
        list.push(PaintCommand::Rect {
            rect: Rect::from_origin_size(Offset::ZERO, size),
            color: self.2,
        });
        list
    }

    fn should_repaint(&self, _: &Self) -> bool {
        false
    }
}

#[test]
fn mounted_layout_paint_and_semantic_parentage_keep_pipeline_order() {
    const RED: Color = Color::rgba(255, 0, 0, 255);
    const BLUE: Color = Color::rgba(0, 0, 255, 255);
    let log = Visits::default();
    let stage = |layout, paint, label, color, child: Widget| -> Widget {
        let picture =
            CustomPaint::from_painter(Size::ZERO, Paint(paint, log.clone(), color)).child(child);
        CustomSingleChildLayout::new(
            Layout(layout, log.clone()),
            Semantics::new(picture)
                .label(label)
                .container(true)
                .explicit_child_nodes(true),
        )
        .into()
    };
    let child = stage(
        "layout child",
        "paint child",
        "child",
        BLUE,
        SizedBox::expand().into(),
    );
    let parent = stage(
        "layout parent",
        "paint parent",
        "parent",
        RED,
        Opacity::new(0.5, child).into(),
    );
    let mut tree = WidgetTree::new();
    tree.set_semantics_enabled(true);
    tree.mount(parent).unwrap();
    assert!(log.borrow().is_empty());
    tree.layout(Constraints::tight(Size::new(80., 60.)))
        .unwrap();
    assert_eq!(&*log.borrow(), &["layout parent", "layout child"]);
    tree.update_compositor(Instant::now()).unwrap();
    let scene = tree.compositor_layers();
    let root = scene.root().unwrap();
    assert!(scene.depth_first_children(root).into_iter().any(|id| {
        scene.layer(id).is_some_and(|(kind, children)| {
            matches!(kind, LayerKind::Opacity { alpha } if *alpha == 128. / 255.)
                && !children.is_empty()
        })
    }));

    tree.try_update_semantics().unwrap();
    let semantics = tree.semantics();
    let [first] = semantics.roots() else {
        panic!("expected one semantic root")
    };
    let parent = semantics.node(*first).unwrap();
    assert_eq!(parent.label.as_deref(), Some("parent"));
    let [child] = parent.children.as_slice() else {
        panic!("expected one ordered child")
    };
    assert_eq!(
        semantics.node(*child).unwrap().label.as_deref(),
        Some("child")
    );
    let traversal = tree.semantics_debug_dump();
    let parent_at = traversal
        .find("label=Some(\"parent\")")
        .expect("parent published");
    let child_at = traversal
        .find("label=Some(\"child\")")
        .expect("child published");
    assert!(parent_at < child_at);
    assert_eq!(&*log.borrow(), &["layout parent", "layout child"]);

    let display = tree.paint();
    assert_eq!(
        &*log.borrow(),
        &[
            "layout parent",
            "layout child",
            "paint parent",
            "paint child"
        ]
    );
    let paint_order: Vec<_> = display
        .expanded()
        .commands()
        .iter()
        .filter_map(|command| match command {
            PaintCommand::Rect {
                color: color @ (RED | BLUE),
                ..
            } => Some(*color),
            _ => None,
        })
        .collect();
    assert_eq!(paint_order, [RED, BLUE]);
}
