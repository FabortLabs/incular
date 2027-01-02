//! Controls follow the text direction around them.
use incular_config::{Constraints, TextDirection};
use incular_controls::{
    CompositeController, CompositeItem, CompositeOrientation, ControlIcon, ControlTheme, Divider,
    Meter, Progress, Switch, drawer, number_field, slider, styles::DividerStyle, tabs, toolbar,
};
use incular_controls::{
    overlay::{Align, Side},
    popup::{Portal, Positioner},
};
use incular_core::{
    Code, InputEvent, KeyboardEvent, KeyboardKey, NamedKey, Offset, PointerPhase, Rect, Size,
};
use incular_rendering::{LayerKind, PaintCommand};
use incular_runtime::Runtime;
use incular_semantics::{Role, SemanticAction, SemanticActionKind};
use incular_widgets::{Builder, Center, Directionality, SizedBox, Widget, internal::WidgetTree};
use std::{cell::RefCell, rc::Rc};

const DIRECTIONS: [TextDirection; 2] = [TextDirection::Ltr, TextDirection::Rtl];

/// The rounded and plain rectangles that `widget` paints in a box 200 wide.
fn painted(direction: TextDirection, widget: impl Into<Widget>) -> Vec<Rect> {
    let mut tree = WidgetTree::new();
    tree.mount(Directionality::new(direction, widget).into())
        .expect("mount");
    tree.layout(Constraints::tight(Size::new(200., 100.)))
        .expect("layout");
    let mut origins = vec![Offset::ZERO];
    let mut rects = Vec::new();
    for command in tree.paint().expanded().commands() {
        let origin = *origins.last().expect("balanced transforms");
        let rect = match command {
            PaintCommand::PushTransform { transform } => {
                origins.push(origin + transform.translation_offset());
                continue;
            }
            PaintCommand::PopTransform => {
                origins.pop();
                continue;
            }
            PaintCommand::RRect { rrect, .. } => rrect.rect,
            PaintCommand::Rect { rect, .. } => *rect,
            _ => continue,
        };
        rects.push(Rect::from_origin_size(origin + rect.origin, rect.size));
    }
    rects
}

/// A slider at 0.5 in `direction`, and the values that it reports.
fn slider(
    direction: TextDirection,
    slider: impl FnOnce(slider::Root) -> slider::Root,
) -> (Runtime, Rc<RefCell<Vec<f32>>>) {
    let values = Rc::new(RefCell::new(Vec::new()));
    let reported = values.clone();
    let root = slider(slider::Root::new().value(0.5).step(0.25).track_extent(200.))
        .autofocus(true)
        .on_value_change(move |value| reported.borrow_mut().push(value));
    let mut runtime = Runtime::new(Directionality::new(direction, root).into()).expect("runtime");
    runtime
        .run_frame(Constraints::loose(Size::new(300., 300.)))
        .expect("frame");
    (runtime, values)
}

fn press(runtime: &mut Runtime, key: NamedKey, code: Code) {
    let _ = runtime.handle_input(InputEvent::Key(KeyboardEvent::key_down(
        KeyboardKey::Named(key),
        code,
    )));
}

#[test]
fn a_slider_grows_the_way_the_text_runs() {
    for (direction, rtl, mirrored) in [
        (TextDirection::Ltr, None, false),
        (TextDirection::Rtl, None, true),
        (TextDirection::Rtl, Some(false), false),
        (TextDirection::Ltr, Some(true), true),
    ] {
        let set = |root: slider::Root| match rtl {
            Some(rtl) => root.rtl(rtl),
            None => root,
        };
        let filled = painted(direction, set(slider::Root::new().value(0.25)))[1];
        let expected = if mirrored { 150. } else { 0. };
        assert_eq!((filled.origin.x, filled.size.width), (expected, 50.));

        let (mut runtime, values) = slider(direction, set);
        press(&mut runtime, NamedKey::ArrowRight, Code::ArrowRight);
        let expected = if mirrored { 0.25 } else { 0.75 };
        assert_eq!(*values.borrow(), [expected], "{direction:?} {rtl:?}");

        let (mut runtime, values) = slider(direction, set);
        for phase in [PointerPhase::Down, PointerPhase::Up] {
            let position = Offset::new(198., 3.);
            let _ = runtime.handle_input(InputEvent::Pointer { phase, position });
        }
        let expected = if mirrored { 0. } else { 1. };
        assert_eq!(*values.borrow(), [expected], "{direction:?} {rtl:?}");
    }
}

#[test]
fn more_is_more_for_a_screen_reader_in_both_directions() {
    for direction in DIRECTIONS {
        for vertical in [false, true] {
            let build = |root: slider::Root| if vertical { root.vertical() } else { root };
            let (runtime, _) = slider(direction, build);
            // Every node that offers it, and not only the slider's own.
            let adjustable: Vec<_> = runtime
                .tree()
                .semantics()
                .iter()
                .filter(|(_, node)| node.supports_action(SemanticActionKind::Increment))
                .map(|(id, node)| (id, node.role))
                .collect();
            assert_eq!(adjustable.len(), 1, "{adjustable:?}");
            assert_eq!(adjustable[0].1, Role::Slider);
            for (action, expected) in [
                (SemanticAction::Increment, 0.75),
                (SemanticAction::Decrement, 0.25),
            ] {
                let (mut runtime, values) = slider(direction, build);
                assert!(runtime.dispatch_semantic_action(adjustable[0].0, action));
                assert_eq!(*values.borrow(), [expected], "{direction:?} {vertical}");
            }
        }
    }
}

#[test]
fn bars_fill_from_where_lines_start() {
    for (direction, start) in [(TextDirection::Ltr, 0.), (TextDirection::Rtl, 150.)] {
        for bars in [
            painted(direction, Progress::new().value(0.25)),
            painted(direction, Meter::new().value(0.25)),
        ] {
            assert_eq!((bars[1].origin.x, bars[1].size.width), (start, 50.));
        }
    }
}

#[test]
fn a_switch_turns_on_toward_the_end_of_the_line() {
    let theme = ControlTheme::light();
    let travel = theme.switch.width - theme.switch.height;
    let thumb = |direction, on| {
        let page = Center::new(Switch::new(on));
        let mut runtime =
            Runtime::new(Directionality::new(direction, page).into()).expect("runtime");
        runtime
            .run_frame(Constraints::tight(Size::new(200., 100.)))
            .expect("frame");
        let tree = runtime.tree();
        let root = tree.root().expect("a root");
        let (mut pending, mut rects) = (vec![root], Vec::new());
        while let Some(element) = pending.pop() {
            pending.extend(tree.children(element).expect("mounted"));
            rects.extend(tree.element_bounds(element));
        }
        let with = |size| {
            let found = rects.iter().find(|rect| rect.size == size);
            *found.unwrap_or_else(|| panic!("no {size:?} in {rects:?}"))
        };
        let size = if on {
            theme.switch.active_thumb_size
        } else {
            theme.switch.thumb_size
        };
        let track = with(Size::new(theme.switch.width, theme.switch.height));
        let thumb = with(Size::new(size, size));
        // The thumb slides in the compositor.
        let layers = tree.compositor_layers();
        let slide = layers
            .depth_first_children(layers.root().expect("a root layer"))
            .into_iter()
            .filter_map(|layer| match layers.layer(layer)?.0 {
                LayerKind::Transform { transform, .. } => Some(transform.translation_offset()),
                _ => None,
            })
            .find(|offset| offset.x.abs() == travel);
        let center = |rect: Rect| rect.origin.x + rect.size.width / 2.;
        center(thumb) + slide.map_or(0., |offset| offset.x) - center(track)
    };
    assert_eq!(thumb(TextDirection::Ltr, true), travel / 2.);
    assert_eq!(thumb(TextDirection::Ltr, false), -travel / 2.);
    assert_eq!(thumb(TextDirection::Rtl, true), -travel / 2.);
    assert_eq!(thumb(TextDirection::Rtl, false), travel / 2.);
}

#[test]
fn a_number_field_has_more_at_the_end_of_the_line() {
    for (direction, more_is_right) in [(TextDirection::Ltr, true), (TextDirection::Rtl, false)] {
        let field = number_field::Root::new().value(-5.);
        let mut runtime =
            Runtime::new(Directionality::new(direction, field).into()).expect("runtime");
        runtime
            .run_frame(Constraints::loose(Size::new(200., 100.)))
            .expect("frame");
        let left = |label: &str| {
            let (_, node) = runtime
                .tree()
                .semantics()
                .iter()
                .find(|(_, node)| node.label.as_deref() == Some(label))
                .expect("a button");
            node.bounds.origin.x
        };
        assert_eq!(left("Increment") > left("Decrement"), more_is_right);
    }
}

#[test]
fn a_divider_is_indented_where_lines_start() {
    let divider = || {
        Divider::new().style(DividerStyle {
            indent: Some(30.),
            end_indent: Some(10.),
            ..DividerStyle::default()
        })
    };
    assert_eq!(painted(TextDirection::Ltr, divider())[0].origin.x, 30.);
    assert_eq!(painted(TextDirection::Rtl, divider())[0].origin.x, 10.);
}

#[test]
fn a_drawer_opens_at_the_end_of_the_line_unless_told_otherwise() {
    let left = |direction, side: Option<Side>| {
        let drawer = drawer::Root::new()
            .open(true)
            .width(50.)
            .modal(false)
            .child(SizedBox::expand());
        let drawer = match side {
            Some(side) => drawer.side(side),
            None => drawer,
        };
        painted(direction, drawer)[0].origin.x
    };
    for (side, ltr, rtl) in [
        (None, 150., 0.),
        (Some(Side::End), 150., 0.),
        (Some(Side::Start), 0., 150.),
        (Some(Side::Left), 0., 0.),
        (Some(Side::Right), 150., 150.),
    ] {
        assert_eq!(left(TextDirection::Ltr, side), ltr, "{side:?}");
        assert_eq!(left(TextDirection::Rtl, side), rtl, "{side:?}");
    }
}

#[test]
fn chevrons_that_point_along_the_line_swap() {
    let path = |direction, icon: ControlIcon| {
        let mut tree = WidgetTree::new();
        tree.mount(Directionality::new(direction, Widget::from(icon)).into())
            .expect("mount");
        tree.layout(Constraints::tight(Size::new(16., 16.)))
            .expect("layout");
        tree.paint()
            .expanded()
            .commands()
            .iter()
            .find_map(|command| match command {
                PaintCommand::FillPath { path, .. } => Some(path.bounds()),
                _ => None,
            })
            .expect("a path")
    };
    let ltr = path(TextDirection::Ltr, ControlIcon::ChevronEnd);
    let rtl = path(TextDirection::Rtl, ControlIcon::ChevronEnd);
    assert_ne!(ltr, rtl);
    for icon in [ControlIcon::ChevronRight, ControlIcon::Check] {
        assert_eq!(
            path(TextDirection::Ltr, icon),
            path(TextDirection::Rtl, icon)
        );
    }
}

#[test]
fn a_popup_opens_along_the_line_of_its_anchor() {
    let left = |direction, side: Side, align_offset: f32| {
        let popup = Positioner::new(SizedBox::new().width(60.).height(20.))
            .side(side)
            .align(Align::Start)
            .align_offset(align_offset)
            .side_offset(5.);
        let portal = Portal::new(SizedBox::new().width(40.).height(20.))
            .overlay(popup)
            .open(true);
        let mut tree = WidgetTree::new();
        // Only the part of the page around the anchor has this direction.
        let page = Center::new(Directionality::new(direction, portal));
        tree.mount(Directionality::new(TextDirection::Ltr, page).into())
            .expect("mount");
        tree.layout(Constraints::tight(Size::new(400., 300.)))
            .expect("layout");
        let surface = tree.transient_surfaces().remove(0);
        surface.content_rect.origin.x - surface.anchor_rect.origin.x
    };
    for (side, offset, ltr, rtl) in [
        (Side::Bottom, 0., 0., -20.),
        (Side::Bottom, 6., 6., -26.),
        (Side::End, 0., 45., -65.),
        (Side::Start, 0., -65., 45.),
        (Side::Left, 0., -65., -65.),
    ] {
        assert_eq!(left(TextDirection::Ltr, side, offset), ltr, "{side:?}");
        assert_eq!(left(TextDirection::Rtl, side, offset), rtl, "{side:?}");
    }
}

/// What the parts of a composite control read from the context.
fn navigation(
    direction: TextDirection,
    control: impl FnOnce(Widget) -> Widget,
) -> CompositeController {
    let found = Rc::new(RefCell::new(None));
    let output = found.clone();
    let part = Builder::new(move |context| {
        *output.borrow_mut() = context.depend_on::<CompositeController>();
        SizedBox::shrink().into()
    });
    let mut tree = WidgetTree::new();
    tree.mount(Directionality::new(direction, control(part.into())).into())
        .expect("mount");
    tree.layout(Constraints::tight(Size::new(200., 100.)))
        .expect("layout");
    let mut controller = found.borrow_mut().take().expect("a controller");
    controller.set_items((0..3).map(|id| CompositeItem {
        id: id.to_string(),
        disabled: false,
    }));
    controller.set_active(Some(1));
    controller
}

#[test]
fn arrow_keys_follow_the_line_in_composite_controls() {
    for (direction, next) in [(TextDirection::Ltr, 2), (TextDirection::Rtl, 0)] {
        let tabs = navigation(direction, |part| tabs::Root::new().child(part).into());
        assert_eq!(tabs.next(), Some(next));
        let toolbar = navigation(direction, |part| toolbar::Root::new().child(part).into());
        assert_eq!(toolbar.next(), Some(next));
        let vertical = navigation(direction, |part| {
            tabs::Root::new().vertical().child(part).into()
        });
        assert_eq!(vertical.orientation(), CompositeOrientation::Vertical);
        assert_eq!(vertical.next(), Some(2));
    }
}
