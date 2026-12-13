use incular_config::{Constraints, EdgeInsets};
use incular_core::{Color, Offset, Size, time::Instant};
use incular_rendering::{LayerKind, PaintCommand};
use incular_widgets::{
    GlobalKey, Opacity, Padding, RepaintBoundary, SizedBox, Stack, Widget, internal::WidgetTree,
};

fn frame(tree: &mut WidgetTree) -> incular_rendering::DisplayList {
    tree.layout(Constraints::tight(Size::new(800., 600.)))
        .unwrap();
    tree.update_compositor(Instant::now()).unwrap();
    let result = tree.try_paint().unwrap();
    tree.update_semantics();
    result
}

fn own_layer(child: impl Into<Widget>) -> Option<LayerKind> {
    let mut tree = WidgetTree::new();
    let key = GlobalKey::new();
    let child = child.into().with_key(key);
    tree.mount(Opacity::new(1., child).into()).unwrap();
    let _ = frame(&mut tree);
    let child = tree.element_with_key(&key.into()).unwrap();
    tree.render_compositing_layer(child).map(|id| {
        let (kind, _) = tree.compositor_layers().layer(id).unwrap();
        kind.clone()
    })
}

#[test]
fn framework_allocates_a_translation_layer_for_an_empty_repaint_boundary() {
    let layer = own_layer(RepaintBoundary::new(SizedBox::shrink())).unwrap();
    assert!(
        matches!(layer, LayerKind::Transform { transform, sampling: None } if transform.is_translation())
    );
}

#[test]
fn a_plain_box_does_not_own_a_compositing_layer_under_an_opacity_widget() {
    assert!(own_layer(SizedBox::shrink()).is_none());
}

#[test]
fn an_opacity_node_owns_its_effect_layer_without_a_repaint_boundary() {
    let layer = own_layer(Opacity::new(50. / 255., SizedBox::shrink())).unwrap();
    assert!(matches!(layer, LayerKind::Opacity { alpha } if alpha == 50. / 255.));
}

#[test]
fn nested_repaint_boundaries_survive_consecutive_opacity_updates() {
    for visible in [false, true] {
        let outer = GlobalKey::new();
        let inner = GlobalKey::new();
        let scene = |[a, b, c]: [f32; 3]| {
            let leaf = if visible {
                Widget::box_(Size::new(800., 600.), Color::WHITE)
            } else {
                SizedBox::shrink().into()
            };
            let inner_boundary =
                Widget::from(RepaintBoundary::new(Opacity::new(c, leaf))).with_key(inner);
            let outer_boundary =
                Widget::from(RepaintBoundary::new(Opacity::new(b, inner_boundary))).with_key(outer);
            Widget::from(Opacity::new(a, outer_boundary))
        };

        let mut tree = WidgetTree::new();
        let root = tree.mount(scene([1., 1., 1.])).unwrap();
        let _ = frame(&mut tree);
        let outer_element = tree.element_with_key(&outer.into()).unwrap();
        let inner_element = tree.element_with_key(&inner.into()).unwrap();
        let outer_render = tree.render_id(outer_element);
        let inner_render = tree.render_id(inner_element);

        for (next, expected) in [
            ([1., 1., 0.9], &[230. / 255.][..]),
            ([0.8, 1., 0.8], &[0.8, 0.8][..]),
            ([0.7, 0.7, 0.7], &[179. / 255.; 3][..]),
        ] {
            tree.update(root, scene(next)).unwrap();
            let list = frame(&mut tree);
            assert_eq!(tree.element_with_key(&outer.into()), Some(outer_element));
            assert_eq!(tree.element_with_key(&inner.into()), Some(inner_element));
            assert_eq!(tree.render_id(outer_element), outer_render);
            assert_eq!(tree.render_id(inner_element), inner_render);
            if visible {
                let alphas: Vec<_> = list
                    .expanded()
                    .commands()
                    .iter()
                    .filter_map(|op| match op {
                        PaintCommand::PushOpacity { alpha, .. } if *alpha != 1. => Some(*alpha),
                        _ => None,
                    })
                    .collect();
                assert_eq!(alphas, expected);
            }
        }
    }
}

#[test]
fn a_dirty_repaint_boundary_keeps_its_render_identity_after_reparenting() {
    let key = GlobalKey::new();
    let boundary = |color| {
        Widget::from(RepaintBoundary::new(Widget::box_(Size::new(1., 1.), color))).with_key(key)
    };
    let mut tree = WidgetTree::new();
    let root = tree
        .mount(Stack::new([boundary(Color::WHITE)]).into())
        .unwrap();
    let _ = frame(&mut tree);
    let element = tree.element_with_key(&key.into()).unwrap();
    let render = tree.render_id(element).unwrap();
    assert_eq!(tree.parent(element), Some(root));
    let layer = tree.render_compositing_layer(element).unwrap();
    tree.mark_composited_layer_update(element).unwrap();
    assert_eq!(
        tree.render_needs_composited_layer_update(render),
        Some(true)
    );

    tree.update(element, boundary(Color::BLACK)).unwrap();
    tree.update(
        root,
        Stack::new([Padding::new(EdgeInsets::all(50.), boundary(Color::BLACK))]).into(),
    )
    .unwrap();
    let display = frame(&mut tree);
    assert_eq!(tree.element_with_key(&key.into()), Some(element));
    assert_eq!(tree.render_id(element), Some(render));
    assert_eq!(tree.render_compositing_layer(element), Some(layer));
    assert_eq!(
        tree.render_needs_composited_layer_update(render),
        Some(false)
    );
    assert_ne!(tree.parent(element), Some(root));
    assert_eq!(
        tree.element_bounds(element).unwrap().origin,
        Offset::new(50., 50.)
    );
    assert!(display.expanded().commands().iter().any(|op| matches!(
        op,
        PaintCommand::Rect {
            color: Color::BLACK,
            ..
        }
    )));
    assert!(!display.expanded().commands().iter().any(|op| matches!(
        op,
        PaintCommand::Rect {
            color: Color::WHITE,
            ..
        }
    )));
}

#[test]
fn a_painter_failure_cannot_replace_the_live_boundary_or_its_child_effect() {
    use incular_core::{FlutterError, Rect};
    use incular_rendering::DisplayList;
    use incular_widgets::{CustomPaint, CustomPainter};
    use std::{cell::RefCell, rc::Rc};

    #[derive(Copy, Clone, PartialEq)]
    struct Painter {
        color: Color,
        malformed: bool,
    }

    impl CustomPainter for Painter {
        fn paint(&self, size: Size) -> DisplayList {
            let mut commands = DisplayList::new();
            if self.malformed {
                commands.push(PaintCommand::PopOpacity);
            }
            commands.push(PaintCommand::Rect {
                rect: Rect::from_origin_size(Offset::ZERO, size),
                color: self.color,
            });
            commands
        }

        fn should_repaint(&self, previous: &Self) -> bool {
            self != previous
        }
    }

    let boundary_key = GlobalKey::new();
    let effect_key = GlobalKey::new();
    let effect_color = Color::rgba(39, 142, 72, 255);
    let scene = |color, malformed| {
        let child = Widget::from(Opacity::new(
            50. / 255.,
            Widget::box_(Size::new(20., 20.), effect_color),
        ))
        .with_key(effect_key);
        let painted = CustomPaint::from_painter(Size::new(20., 20.), Painter { color, malformed })
            .child(child);
        let boundary = Widget::from(RepaintBoundary::new(painted)).with_key(boundary_key);
        Opacity::new(1., boundary).into()
    };
    let has_color = |list: &DisplayList, color| {
        list.expanded().commands().iter().any(|command|
        matches!(command, PaintCommand::Rect { color: actual, .. } if *actual == color)
    )
    };

    let mut tree = WidgetTree::new();
    let root = tree.mount(scene(Color::WHITE, false)).unwrap();
    assert!(has_color(&frame(&mut tree), Color::WHITE));
    let boundary = tree.element_with_key(&boundary_key.into()).unwrap();
    let effect = tree.element_with_key(&effect_key.into()).unwrap();
    let layer = tree.render_compositing_layer(boundary).unwrap();
    let effect_layer = tree.render_compositing_layer(effect).unwrap();
    let reports = Rc::new(RefCell::new(Vec::new()));

    tree.update(root, scene(Color::BLACK, true)).unwrap();
    let invalid = FlutterError::with_error_handler(
        {
            let reports = reports.clone();
            move |details| reports.borrow_mut().push(details.to_string())
        },
        || frame(&mut tree),
    );
    assert_eq!(reports.borrow().len(), 1);
    assert!(reports.borrow()[0].contains("during paint()"));
    assert!(!has_color(&invalid, Color::BLACK));
    assert!(!has_color(&invalid, Color::WHITE));
    assert!(has_color(&invalid, effect_color));
    assert!(invalid.expanded().commands().iter().any(|command| matches!(
        command,
        PaintCommand::PushOpacity { layer, alpha, .. } if *layer == effect_layer && *alpha == 50. / 255.
    )));

    tree.update(root, scene(Color::BLACK, false)).unwrap();
    let valid = frame(&mut tree);
    assert!(has_color(&valid, Color::BLACK));
    assert!(has_color(&valid, effect_color));
    assert_eq!(tree.element_with_key(&boundary_key.into()), Some(boundary));
    assert_eq!(tree.render_compositing_layer(boundary), Some(layer));
    assert_eq!(tree.render_compositing_layer(effect), Some(effect_layer));
    assert!(matches!(
        tree.compositor_layers().layer(layer),
        Some((LayerKind::Transform { transform, sampling: None }, _)) if transform.is_translation()
    ));
    tree.verify_invariants().unwrap();
}

#[test]
fn a_pending_boundary_enters_and_leaves_its_new_parents_opacity_scope() {
    let key = GlobalKey::new();
    let scene = |moved, color| {
        let boundary = Widget::from(RepaintBoundary::new(Widget::box_(
            Size::new(12., 13.),
            color,
        )))
        .with_key(key);
        let child = if moved {
            Padding::new(EdgeInsets::all(50.), Opacity::new(0.5, boundary)).into()
        } else {
            boundary
        };
        Stack::new([child]).into()
    };
    let mut tree = WidgetTree::new();
    let root = tree.mount(scene(false, Color::WHITE)).unwrap();
    let _ = frame(&mut tree);
    let element = tree.element_with_key(&key.into()).unwrap();
    let render = tree.render_id(element).unwrap();
    let layer = tree.render_compositing_layer(element).unwrap();

    for (moved, color, origin) in [
        (true, Color::BLACK, Offset::new(50., 50.)),
        (false, Color::WHITE, Offset::ZERO),
    ] {
        tree.mark_composited_layer_update(element).unwrap();
        assert_eq!(
            tree.render_needs_composited_layer_update(render),
            Some(true)
        );
        tree.update(root, scene(moved, color)).unwrap();
        let display = frame(&mut tree);
        assert_eq!(tree.element_with_key(&key.into()), Some(element));
        assert_eq!(tree.render_id(element), Some(render));
        assert_eq!(tree.render_compositing_layer(element), Some(layer));
        assert_eq!(
            tree.render_needs_composited_layer_update(render),
            Some(false)
        );
        assert_eq!(tree.element_bounds(element).unwrap().origin, origin);
        let mut alpha = Vec::new();
        let mut painted = Vec::new();
        for op in display.expanded().commands() {
            match op {
                PaintCommand::PushOpacity { alpha: value, .. } => alpha.push(*value),
                PaintCommand::PopOpacity => {
                    alpha.pop().unwrap();
                }
                PaintCommand::Rect { color, .. } => painted.push((*color, alpha.clone())),
                _ => {}
            }
        }
        assert!(alpha.is_empty());
        assert_eq!(
            painted,
            [(color, if moved { vec![128. / 255.] } else { vec![] })]
        );
    }
}
