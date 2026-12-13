//! Flutter 3.50.0 render_object_widget_test.dart: real decorated render lifecycle.

use incular_config::{Constraints, RuntimeEnvironment};
use incular_core::{Color, Size};
use incular_rendering::{Brush, DisplayList, PaintCommand};
use incular_runtime::Runtime;
use incular_widgets::{
    BoxDecoration, Builder, DecoratedBox, MediaQuery, Orientation, Widget,
    internal::{Key, RenderKind},
};

const PARENT: u64 = 1;
const CHILD: u64 = 2;
const GREEN: Color = Color::rgba(0, 255, 0, 255);
const BLUE: Color = Color::rgba(0, 0, 255, 255);
const RED: Color = Color::rgba(255, 0, 0, 255);

fn decoration(color: Color) -> DecoratedBox {
    DecoratedBox::empty().decoration(BoxDecoration::new().color(color))
}

fn layout(runtime: &mut Runtime) -> DisplayList {
    runtime
        .run_frame(Constraints::tight(Size::new(800., 600.)))
        .unwrap()
        .0
}

fn fills(frame: &DisplayList) -> Vec<Color> {
    let mut colors = Vec::new();
    for command in frame.expanded().commands() {
        match command {
            PaintCommand::RRect {
                brush: Brush::Solid(color),
                ..
            } if [RED, BLUE, GREEN].contains(color) => {
                colors.push(*color);
            }
            PaintCommand::Rect { color, .. } if [RED, BLUE, GREEN].contains(color) => {
                colors.push(*color);
            }
            PaintCommand::Border { .. } => panic!("a fill-only decoration must not paint a border"),
            _ => {}
        }
    }
    colors
}

#[test]
fn a_childless_decorated_render_keeps_its_identity_across_background_updates() {
    let make = |color| Widget::from(decoration(color)).with_key(PARENT);
    let mut runtime = Runtime::new(make(RED)).unwrap();
    let root = runtime.tree().root().unwrap();
    let source = runtime.tree().render_id(root).unwrap();
    for color in [RED, BLUE] {
        runtime.schedule_update(root, make(color)).unwrap();
        assert_eq!(fills(&layout(&mut runtime)), [color]);
        let tree = runtime.tree();
        assert_eq!(tree.render_id(root), Some(source));
        assert!(tree.children(root).unwrap().is_empty());
        let Some(RenderKind::Decorated { background, .. }) = tree.render_object_kind(source) else {
            panic!("a real decorated render is required");
        };
        assert_eq!(*background, Some(Brush::Solid(color)));
    }
}

#[test]
fn a_retained_decorated_parent_adds_and_removes_real_children() {
    let make = |wrappers| {
        let parent = decoration(RED);
        let Some(wrappers) = wrappers else {
            return Widget::from(parent).with_key(PARENT);
        };
        let mut branch = Widget::from(decoration(BLUE)).with_key(CHILD);
        for _ in 0..wrappers {
            let inner = branch;
            branch = Builder::new(move |_| inner.clone()).into();
        }
        Widget::from(parent.child(branch)).with_key(PARENT)
    };
    let mut runtime = Runtime::new(make(Some(0))).unwrap();
    let root = runtime.tree().root().unwrap();
    let parent_render = runtime.tree().render_id(root).unwrap();
    let mut previous_removed = None;
    for wrappers in [Some(0), Some(1), Some(0), None, Some(2), None] {
        runtime.schedule_update(root, make(wrappers)).unwrap();
        let paint = layout(&mut runtime);
        let tree = runtime.tree();
        assert_eq!(tree.render_id(root), Some(parent_render));
        assert_eq!(
            tree.children(root).unwrap().len(),
            usize::from(wrappers.is_some())
        );
        if let Some(wrappers) = wrappers {
            let leaf = tree.element_with_key(&Key::from(CHILD)).unwrap();
            assert!(tree.children(leaf).unwrap().is_empty());
            let mut ancestor = tree.parent(leaf).unwrap();
            for _ in 0..wrappers {
                ancestor = tree.parent(ancestor).unwrap();
            }
            assert_eq!(ancestor, root);
            assert_eq!(fills(&paint), [RED, BLUE]);
            previous_removed = Some(leaf);
        } else {
            assert!(tree.element_with_key(&Key::from(CHILD)).is_none());
            assert!(!tree.element_exists(previous_removed.take().unwrap()));
            assert_eq!(fills(&paint), [RED]);
        }
    }
}

#[test]
fn a_media_dependency_repaints_the_same_childless_decoration() {
    let widget = Widget::from(Builder::new(|context| {
        let color = match MediaQuery::orientation_of(context) {
            Orientation::Landscape => GREEN,
            Orientation::Portrait => BLUE,
        };
        Widget::from(decoration(color)).with_key(PARENT)
    }));
    let make = |width, height| {
        Widget::from(MediaQuery::new(
            RuntimeEnvironment {
                viewport: Size::new(width, height),
                ..Default::default()
            },
            widget.clone(),
        ))
    };
    let mut runtime = Runtime::new(make(400., 300.)).unwrap();
    assert_eq!(fills(&layout(&mut runtime)), [GREEN]);
    let root = runtime.tree().root().unwrap();
    let id = runtime.tree().element_with_key(&Key::from(PARENT)).unwrap();
    let same = runtime.tree().render_id(id);
    runtime.schedule_update(root, make(300., 400.)).unwrap();
    assert_eq!(fills(&layout(&mut runtime)), [BLUE]);
    assert_eq!(
        runtime.tree().element_with_key(&Key::from(PARENT)),
        Some(id)
    );
    assert_eq!(runtime.tree().render_id(id), same);
}

#[test]
fn removing_a_render_branch_invalidates_its_ids_not_the_parent_render() {
    // Flutter callers holding old RenderObject references can still see the
    // detached descendants. Incular's render lookups are generational:
    // removing a branch retires its old handles instead of exporting it.
    let scene = Widget::from(
        decoration(RED).child(
            Widget::from(decoration(BLUE).child(Widget::from(decoration(GREEN)).with_key(3_u64)))
                .with_key(CHILD),
        ),
    )
    .with_key(PARENT);
    let mut runtime = Runtime::new(scene).unwrap();
    assert_eq!(fills(&layout(&mut runtime)), [RED, BLUE, GREEN]);
    let tree = runtime.tree();
    let root = tree.root().unwrap();
    let child = tree.element_with_key(&Key::from(CHILD)).unwrap();
    let grandchild = tree.element_with_key(&Key::from(3_u64)).unwrap();
    let old = [root, child, grandchild].map(|id| tree.render_id(id).unwrap());
    assert_eq!(tree.parent(child), Some(root));
    assert_eq!(tree.parent(grandchild), Some(child));
    runtime
        .schedule_update(root, Widget::from(decoration(RED)).with_key(PARENT))
        .unwrap();
    assert_eq!(fills(&layout(&mut runtime)), [RED]);
    let tree = runtime.tree();
    assert_eq!(tree.render_id(root), Some(old[0]));
    assert!(tree.children(root).unwrap().is_empty());
    for (element, render) in [(child, old[1]), (grandchild, old[2])] {
        assert!(!tree.element_exists(element));
        assert!(tree.render_object_kind(render).is_none());
        assert!(tree.element_for_render(render).is_none());
    }
}

#[test]
fn an_empty_foreground_painter_respects_an_explicit_size_without_painting_a_border() {
    use incular_widgets::{Center, DecorationPosition};

    let decorated = decoration(RED)
        .position(DecorationPosition::Foreground)
        .size(Size::new(30., 20.));
    let mut runtime =
        Runtime::new(Center::new(Widget::from(decorated).with_key(PARENT)).into()).unwrap();
    let draw = layout(&mut runtime);
    let tree = runtime.tree();
    let box_id = tree.element_with_key(&Key::from(PARENT)).unwrap();
    assert_eq!(tree.element_layout_size(box_id), Some(Size::new(30., 20.)));
    assert_eq!(fills(&draw), [RED]);
}

#[test]
fn a_layered_decoration_does_not_contribute_to_dry_or_real_content_geometry() {
    use incular_widgets::BoxShape::Circle;

    let child_size = Size::new(41., 24.);
    let minimum = Size::new(12., 10.);
    let bounds = Constraints::new(12., 80., 10., 60.);
    let scene = |has_child| {
        let mut described =
            DecoratedBox::empty().decoration(BoxDecoration::new().color(RED).shape(Circle));
        if has_child {
            described = described.child(Widget::box_(child_size, BLUE));
        }
        Widget::from(described).with_key(PARENT)
    };
    let mut runtime = Runtime::new(scene(false)).unwrap();
    let root = runtime.tree().root().unwrap();
    let render = runtime.tree().render_id(root).unwrap();
    for (has_child, expected, intrinsic) in [
        (false, minimum, Size::ZERO),
        (true, child_size, child_size),
        (false, minimum, Size::ZERO),
    ] {
        runtime.schedule_update(root, scene(has_child)).unwrap();
        runtime.run_frame(bounds).unwrap();
        let tree = runtime.tree();
        assert_eq!(tree.render_id(root), Some(render));
        assert_eq!(tree.element_layout_size(root), Some(expected));
        assert_eq!(tree.dry_layout_size(render, bounds), Some(expected));
        assert_eq!(tree.max_intrinsic_width(render, 60.), Some(intrinsic.width));
        assert_eq!(
            tree.min_intrinsic_height(render, 80.),
            Some(intrinsic.height)
        );
    }
}

#[test]
fn changing_paint_position_does_not_remount_the_unkeyed_child() {
    check_position_with_shapes([incular_widgets::BoxShape::Rectangle; 3]);
}

#[test]
fn changing_circle_paint_position_keeps_the_unkeyed_child_and_real_hits() {
    check_position_with_shapes([incular_widgets::BoxShape::Circle; 3]);
}

#[test]
fn changing_painters_and_positions_keeps_native_paint_order_and_real_hits() {
    use incular_widgets::BoxShape::{Circle, Rectangle};
    check_position_with_shapes([Circle, Rectangle, Circle]);
}

fn check_position_with_shapes(shapes: [incular_widgets::BoxShape; 3]) {
    use incular_core::{InputEvent, Offset, PointerPhase};
    use incular_widgets::{DecorationPosition, GestureDetector};
    use std::{cell::Cell, rc::Rc};

    const TINT: Color = Color::rgba(255, 0, 0, 128);
    let mounts = Rc::new(Cell::new(0));
    let tapped_state = Rc::new(Cell::new(0));
    let stateful = Widget::with_mounted_value(
        {
            let mounts = mounts.clone();
            move || {
                mounts.set(mounts.get() + 1);
                Rc::new(Cell::new(0))
            }
        },
        {
            let tapped_state = tapped_state.clone();
            move |count, _| {
                GestureDetector::new(Widget::box_(Size::new(80., 60.), BLUE).with_key(CHILD))
                    .on_tap({
                        let count = count.clone();
                        let tapped_state = tapped_state.clone();
                        move || {
                            count.set(count.get() + 1);
                            tapped_state.set(count.get());
                        }
                    })
                    .into()
            }
        },
    );
    let scene = |shape, position| {
        Widget::from(
            DecoratedBox::new(stateful.clone())
                .decoration(BoxDecoration::new().color(TINT).shape(shape))
                .position(position),
        )
        .with_key(PARENT)
    };
    let mut runtime = Runtime::new(scene(shapes[0], DecorationPosition::Background)).unwrap();
    let root = runtime.tree().root().unwrap();
    let mut child = None;
    for (index, position) in [
        DecorationPosition::Background,
        DecorationPosition::Foreground,
        DecorationPosition::Background,
    ]
    .into_iter()
    .enumerate()
    {
        if index != 0 {
            runtime
                .schedule_update(root, scene(shapes[index], position))
                .unwrap();
        }
        let picture = layout(&mut runtime);
        let tree = runtime.tree();
        let child_id = tree.element_with_key(&Key::from(CHILD)).unwrap();
        let id = (child_id, tree.render_id(child_id).unwrap());
        assert_eq!(
            *child.get_or_insert(id),
            id,
            "content moved on paint-order update"
        );
        assert_eq!(mounts.get(), 1);
        let colors = picture
            .expanded()
            .commands()
            .iter()
            .filter_map(|op| match op {
                PaintCommand::Rect { color, .. }
                | PaintCommand::HardEdgeRect { color, .. }
                | PaintCommand::RRect {
                    brush: Brush::Solid(color),
                    ..
                }
                | PaintCommand::FillPath {
                    brush: Brush::Solid(color),
                    ..
                } if [TINT, BLUE].contains(color) => Some(*color),
                _ => None,
            })
            .collect::<Vec<_>>();
        let expected = match position {
            DecorationPosition::Background => [TINT, BLUE],
            DecorationPosition::Foreground => [BLUE, TINT],
        };
        assert_eq!(colors, expected);
        for phase in [PointerPhase::Down, PointerPhase::Up] {
            let _ = runtime.handle_input(InputEvent::Pointer {
                phase,
                position: Offset::new(400., 300.),
            });
        }
        assert_eq!(tapped_state.get(), index + 1);
    }
}

#[test]
fn switching_a_circle_decoration_keeps_a_tapped_editor_focused() {
    use incular_widgets::BoxShape::Circle;
    check_editor_focus_across_painters([Circle; 3].map(editor_decoration));
}

#[test]
fn moving_between_compact_and_layered_decoration_keeps_the_editor_focused() {
    use incular_widgets::BoxShape::{Circle, Rectangle};
    check_editor_focus_across_painters([Rectangle, Circle, Rectangle].map(editor_decoration));
}

#[test]
fn moving_between_physical_and_directional_decoration_keeps_the_editor_focused() {
    use incular_widgets::{BorderRadiusDirectional, BoxShape::Rectangle, Radius};
    let plain = editor_decoration(Rectangle);
    let directional = plain
        .clone()
        .directional_border_radius(BorderRadiusDirectional {
            top_start: Radius::circular(16.),
            ..BorderRadiusDirectional::ZERO
        });
    check_editor_focus_across_painters([plain.clone(), directional, plain]);
}

#[test]
fn moving_to_a_layered_directional_corner_keeps_the_editor_focused() {
    use incular_widgets::{BorderRadiusDirectional, BoxShape::Rectangle, Radius};
    let plain = editor_decoration(Rectangle);
    let elliptical = plain
        .clone()
        .directional_border_radius(BorderRadiusDirectional {
            top_start: Radius::elliptical(16., 8.),
            ..BorderRadiusDirectional::ZERO
        });
    check_editor_focus_across_painters([plain.clone(), elliptical, plain]);
}

#[test]
fn moving_to_a_directional_border_keeps_the_editor_focused() {
    use incular_widgets::{BorderDirectional, BorderSide, BorderStyle, BoxShape::Rectangle};
    let plain = editor_decoration(Rectangle);
    let logical = plain.clone().directional_border(BorderDirectional {
        start: BorderSide::new(GREEN, 3., BorderStyle::Solid),
        ..BorderDirectional::default()
    });
    check_editor_focus_across_painters([plain.clone(), logical, plain]);
}

fn editor_decoration(shape: incular_widgets::BoxShape) -> BoxDecoration {
    BoxDecoration::new()
        .color(Color::rgba(255, 0, 0, 128))
        .shape(shape)
}

fn check_editor_focus_across_painters(decorations: [BoxDecoration; 3]) {
    use incular_core::{InputEvent, Offset, PointerPhase};
    use incular_platform::{PlatformEvent, TextInputState};
    use incular_text::TextEditingController;
    use incular_widgets::{
        DecorationPosition, Directionality, EditableText, FocusNode, TextDirection,
    };

    let controller = TextEditingController::with_text("a");
    let focus = FocusNode::new();
    let editor = Widget::from(
        EditableText::new(controller.clone())
            .text_direction(TextDirection::Ltr)
            .size(Size::new(180., 40.))
            .focus_node(focus.clone()),
    )
    .with_key(CHILD);
    let scene = |decoration, position| {
        Widget::from(Directionality::new(
            TextDirection::Ltr,
            Widget::from(
                DecoratedBox::new(editor.clone())
                    .decoration(decoration)
                    .position(position),
            )
            .with_key(PARENT),
        ))
    };
    let [initial, second, third] = decorations;
    let mut runtime = Runtime::new(scene(initial, DecorationPosition::Background)).unwrap();
    let viewport = Constraints::tight(Size::new(180., 40.));
    runtime.run_frame(viewport).unwrap();
    let root = runtime.tree().root().unwrap();
    let child = runtime.tree().element_with_key(&Key::from(CHILD)).unwrap();
    let render = runtime.tree().render_id(child).unwrap();

    for phase in [PointerPhase::Down, PointerPhase::Up] {
        let _ = runtime.handle_input(InputEvent::Pointer {
            phase,
            position: Offset::new(25., 20.),
        });
    }
    runtime.run_frame(viewport).unwrap();
    assert!(focus.has_primary_focus());
    assert_eq!(runtime.focused_element(), Some(child));
    for (decoration, position, text) in [
        (second, DecorationPosition::Foreground, "ab"),
        (third, DecorationPosition::Background, "abc"),
    ] {
        runtime
            .schedule_update(root, scene(decoration, position))
            .unwrap();
        runtime.run_frame(viewport).unwrap();
        assert!(focus.has_primary_focus());
        assert_eq!(runtime.focused_element(), Some(child));
        assert_eq!(runtime.tree().render_id(child), Some(render));
        let _ = runtime.handle_platform_event(PlatformEvent::TextEditingState(TextInputState {
            text: text.into(),
            selection_start: text.len(),
            selection_end: text.len(),
            composing: None,
        }));
        runtime.run_frame(viewport).unwrap();
        assert_eq!(controller.text(), text);
    }
}

#[test]
fn replacing_a_decoration_clears_an_omitted_border_and_radius() {
    use incular_rendering::CornerRadii;
    use incular_widgets::{Border, BorderRadius};

    let original = BoxDecoration::new()
        .color(BLUE)
        .border(Border::new(4., RED))
        .border_radius(BorderRadius::circular(8.));
    let replacement = BoxDecoration::new().color(GREEN);
    let box_for = |decorate| {
        let decorated = DecoratedBox::empty().decoration(original.clone());
        if decorate {
            decorated.decoration(replacement.clone())
        } else {
            decorated
        }
    };
    let mut runtime = Runtime::new(Widget::from(box_for(false)).with_key(PARENT)).unwrap();
    let root = runtime.tree().root().unwrap();
    let before = layout(&mut runtime);
    assert!(
        before
            .expanded()
            .commands()
            .iter()
            .any(|command| matches!(command, PaintCommand::Border { .. }))
    );
    let source = runtime.tree().render_id(root);
    runtime
        .schedule_update(root, Widget::from(box_for(true)).with_key(PARENT))
        .unwrap();
    let after = layout(&mut runtime);
    assert_eq!(runtime.tree().render_id(root), source);
    assert_eq!(fills(&after), [GREEN]);
    assert!(after.expanded().commands().iter().any(|command| matches!(
        command,
        PaintCommand::RRect { rrect, brush: Brush::Solid(GREEN) }
            if rrect.radii == CornerRadii::ZERO && rrect.rect.size == Size::new(800., 600.)
    )));
}

#[test]
fn a_new_box_decoration_drops_its_old_fill_but_keeps_unrelated_explicit_paint() {
    use incular_rendering::{Border as RenderBorder, CornerRadii};

    let empty = || {
        Widget::from(
            DecoratedBox::empty()
                .decoration(BoxDecoration::new().color(BLUE))
                .decoration(BoxDecoration::new()),
        )
    };
    let mut runtime = Runtime::new(empty()).unwrap();
    assert!(fills(&layout(&mut runtime)).is_empty());

    let styled = || {
        Widget::from(
            DecoratedBox::empty()
                .border(RenderBorder::new(2., RED))
                .radius(3.)
                .decoration(BoxDecoration::new().color(BLUE))
                .decoration(BoxDecoration::new().color(GREEN)),
        )
    };
    let root = runtime.tree().root().unwrap();
    runtime.schedule_update(root, styled()).unwrap();
    let paint = layout(&mut runtime);
    assert!(paint.expanded().commands().iter().any(|command| matches!(
        command,
        PaintCommand::Border { rrect, border }
            if border.color == RED && border.width == 2. && rrect.radii == CornerRadii::uniform(3.)
    )));
    assert!(paint.expanded().commands().iter().any(|command| matches!(
        command,
        PaintCommand::RRect {
            brush: Brush::Solid(GREEN),
            ..
        }
    )));
}
