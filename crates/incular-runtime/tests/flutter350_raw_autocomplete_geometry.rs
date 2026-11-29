//! RawAutocomplete anchors, open direction, and live media-query bounds.
use std::{cell::Cell, rc::Rc};

use incular_config::{Alignment, Constraints, EdgeInsets, RuntimeEnvironment, TextDirection};
use incular_core::{
    InputEvent, Offset, PRIMARY_POINTER_BUTTON, PointerDeviceKind, PointerPhase, Rect, Size,
};
use incular_runtime::Runtime;
use incular_widgets::{
    Align, Column, EditableText, ListView, OptionsViewOpenDirection, RawAutocomplete, SizedBox,
    Text, Widget, WidgetsApp,
};

fn raw(
    direction: Option<OptionsViewOpenDirection>,
    options: &'static [&'static str],
    options_view: impl Fn(&[&'static str]) -> Widget + 'static,
) -> RawAutocomplete<&'static str> {
    let autocomplete = RawAutocomplete::new(options.iter().copied(), |option| (*option).to_owned())
        .field_view_builder(|_, controller, focus, _| {
            Widget::from(
                EditableText::new(controller.clone())
                    .focus_node(focus.clone())
                    .text_direction(TextDirection::Ltr)
                    .size(Size::new(200., 30.)),
            )
            .with_key("field")
        })
        .options_view_builder(move |_, _, options| options_view(options).with_key("options"));
    if let Some(direction) = direction {
        autocomplete.options_view_open_direction(direction)
    } else {
        autocomplete
    }
}

fn frame(runtime: &mut Runtime, size: Size) {
    runtime.run_frame(Constraints::tight(size)).unwrap();
}

fn app(widget: impl Into<Widget>, size: Size) -> Runtime {
    let mut runtime = Runtime::new(WidgetsApp::new(widget).into()).unwrap();
    runtime.set_environment(RuntimeEnvironment {
        viewport: size,
        ..RuntimeEnvironment::default()
    });
    frame(&mut runtime, size);
    runtime
}

fn rect(runtime: &Runtime, key: &str) -> Rect {
    let tree = runtime.tree();
    let element = tree
        .element_with_key(&key.into())
        .unwrap_or_else(|| panic!("missing {key}"));
    tree.element_bounds(element).unwrap()
}

fn tap_field(runtime: &mut Runtime) {
    let bounds = rect(runtime, "field");
    let position = bounds.origin + Offset::new(bounds.size.width / 2., bounds.size.height / 2.);
    for phase in [PointerPhase::Down, PointerPhase::Up] {
        let _ = runtime.handle_input(InputEvent::PointerWithMetadata {
            pointer: 1,
            device: 3,
            kind: PointerDeviceKind::Mouse,
            buttons: if phase == PointerPhase::Up {
                0
            } else {
                PRIMARY_POINTER_BUTTON
            },
            button: Some(PRIMARY_POINTER_BUTTON),
            phase,
            position,
            sample: Default::default(),
        });
    }
}

fn bottom(rect: Rect) -> Offset {
    rect.origin + Offset::new(0., rect.size.height)
}

fn simple_direction(direction: Option<OptionsViewOpenDirection>, up: bool) {
    let size = Size::new(800., 600.);
    let mut runtime = app(
        Align::new(
            Alignment::CENTER,
            raw(direction, &["a"], |_| Text::new("a").into()),
        ),
        size,
    );
    tap_field(&mut runtime);
    frame(&mut runtime, size);
    let field = rect(&runtime, "field");
    let options = rect(&runtime, "options");
    if up {
        assert_eq!(bottom(options), field.origin);
    } else {
        assert_eq!(options.origin, bottom(field));
    }
}

#[test]
fn the_default_placement_starts_at_the_fields_bottom_edge() {
    simple_direction(None, false);
}

#[test]
fn explicit_down_placement_starts_at_the_fields_bottom_edge() {
    simple_direction(Some(OptionsViewOpenDirection::Down), false);
}

#[test]
fn explicit_up_placement_ends_at_the_fields_top_edge() {
    simple_direction(Some(OptionsViewOpenDirection::Up), true);
}

#[test]
fn automatic_placement_flips_when_the_retained_field_moves_to_the_bottom() {
    let size = Size::new(800., 600.);
    let revision = Rc::new(Cell::new(0));
    let scene = Widget::stateful_builder(revision.clone(), {
        let revision = revision.clone();
        move |_| {
            let alignment = if revision.get() == 0 {
                Alignment::TOP_CENTER
            } else {
                Alignment::BOTTOM_CENTER
            };
            Align::new(
                alignment,
                raw(
                    Some(OptionsViewOpenDirection::MostSpace),
                    &["a", "b", "c"],
                    |values| ListView::new(values.iter().copied().map(Text::new)).into(),
                ),
            )
            .into()
        }
    });
    let mut runtime = app(scene, size);
    tap_field(&mut runtime);
    frame(&mut runtime, size);
    let first = rect(&runtime, "field");
    assert_eq!(rect(&runtime, "options").origin, bottom(first));

    revision.set(1);
    frame(&mut runtime, size);
    let after = rect(&runtime, "field");
    assert!(after.origin.y > first.origin.y);
    assert_eq!(bottom(rect(&runtime, "options")), after.origin);
}

fn placeholder(direction: Option<OptionsViewOpenDirection>) -> Runtime {
    let size = Size::new(2400., 1800.);
    app(
        Column::new([
            Widget::from(SizedBox::new().height(200.)),
            raw(direction, &["abcd"], |_| SizedBox::expand().into()).into(),
            SizedBox::new().height(200.).into(),
        ]),
        size,
    )
}

#[test]
fn bottom_padding_and_keyboard_inset_both_shrink_the_visible_options() {
    let size = Size::new(2400., 1800.);
    let mut runtime = placeholder(None);
    tap_field(&mut runtime);
    let _ = runtime.handle_input(InputEvent::Text("a".into()));
    frame(&mut runtime, size);
    let initial = rect(&runtime, "options").size.height;
    let mut env = runtime.environment();
    env.safe_insets = EdgeInsets::only(0., 0., 0., 50.);
    assert!(runtime.set_environment(env.clone()));
    frame(&mut runtime, size);
    assert_eq!(rect(&runtime, "options").size.height, initial - 50.);

    env.view_insets = EdgeInsets::only(0., 0., 0., 70.);
    assert!(runtime.set_environment(env));
    frame(&mut runtime, size);
    tap_field(&mut runtime);
    let _ = runtime.handle_input(InputEvent::Text("bc".into()));
    frame(&mut runtime, size);
    assert_eq!(rect(&runtime, "options").size.height, initial - 120.);
}

#[test]
fn top_safe_padding_shrinks_an_upward_options_view() {
    let size = Size::new(2400., 1800.);
    let mut runtime = placeholder(Some(OptionsViewOpenDirection::Up));
    tap_field(&mut runtime);
    let _ = runtime.handle_input(InputEvent::Text("a".into()));
    frame(&mut runtime, size);
    let initial = rect(&runtime, "options").size.height;
    let mut env = runtime.environment();
    env.safe_insets = EdgeInsets::only(0., 100., 0., 0.);
    assert!(runtime.set_environment(env));
    frame(&mut runtime, size);
    assert_eq!(rect(&runtime, "options").size.height, initial - 100.);
}

fn check_retained_width(field_only: bool) {
    let size = Size::new(800., 600.);
    let revision = Rc::new(Cell::new(0));
    let width = |revision: &Cell<u64>| if revision.get() == 0 { 100. } else { 200. };
    let body = if field_only {
        Widget::from(
            raw(None, &["a"], |_| SizedBox::expand().into()).field_view_builder({
                let revision = revision.clone();
                move |_, controller, focus, _| {
                    let controller = controller.clone();
                    let focus = focus.clone();
                    let revision = revision.clone();
                    Widget::stateful_builder(revision.clone(), move |_| {
                        SizedBox::new()
                            .width(width(&revision))
                            .child(
                                Widget::from(
                                    EditableText::new(controller.clone())
                                        .focus_node(focus.clone())
                                        .text_direction(TextDirection::Ltr)
                                        .size(Size::new(200., 30.)),
                                )
                                .with_key("field"),
                            )
                            .into()
                    })
                }
            }),
        )
    } else {
        let revision = revision.clone();
        Widget::stateful_builder(revision.clone(), move |_| {
            SizedBox::new()
                .width(width(&revision))
                .child(raw(None, &["a"], |_| SizedBox::expand().into()))
                .into()
        })
    };
    let mut runtime = app(
        Align::new(
            Alignment::TOP_LEFT,
            incular_widgets::Padding::new(EdgeInsets::symmetric(32., 0.), body),
        ),
        size,
    );
    assert_eq!(rect(&runtime, "field").size.width, 100.);
    assert!(runtime.tree().element_with_key(&"options".into()).is_none());
    tap_field(&mut runtime);
    frame(&mut runtime, size);
    let field = runtime.tree().element_with_key(&"field".into()).unwrap();
    let options = runtime.tree().element_with_key(&"options".into()).unwrap();
    assert_eq!(rect(&runtime, "options").size.width, 100.);

    revision.set(1);
    frame(&mut runtime, size);
    assert_eq!(
        runtime.tree().element_with_key(&"field".into()),
        Some(field)
    );
    assert_eq!(
        runtime.tree().element_with_key(&"options".into()),
        Some(options)
    );
    assert_eq!(rect(&runtime, "field").size.width, 200.);
    assert_eq!(rect(&runtime, "options").size.width, 200.);
}

#[test]
fn options_width_follows_a_rebuild_around_the_retained_autocomplete() {
    check_retained_width(false);
}

#[test]
fn options_width_follows_a_rebuild_local_to_the_field() {
    check_retained_width(true);
}

fn check_transformed_anchor(rotation: bool) {
    let size = Size::new(800., 600.);
    let controller = incular_text::TextEditingController::new();
    let focus = incular_widgets::FocusNode::new();
    let raw = raw(None, &["alpha"], |_| SizedBox::shrink().into())
        .text_editing_controller(controller.clone())
        .focus_node(focus.clone())
        .options_view_builder(|_, select, options| {
            let option = options[0];
            Widget::from(
                incular_widgets::GestureDetector::new(SizedBox::new().width(30.).height(20.))
                    .behavior(incular_widgets::HitTestBehavior::Opaque)
                    .on_tap(move || select(option)),
            )
            .with_key("option")
        });
    let child = SizedBox::new().width(200.).child(raw);
    let transformed = if rotation {
        incular_widgets::Transform::rotation(std::f32::consts::FRAC_PI_2, child)
    } else {
        incular_widgets::Transform::scale(2., child)
    };
    let mut runtime = app(Align::new(Alignment::CENTER, transformed), size);
    tap_field(&mut runtime);
    frame(&mut runtime, size);
    assert!(focus.has_primary_focus());
    let tree = runtime.tree();
    let (field, field_size) = tree
        .element_geometry(tree.element_with_key(&"field".into()).unwrap())
        .unwrap();
    let (option, option_size) = tree
        .element_geometry(tree.element_with_key(&"option".into()).unwrap())
        .unwrap();
    assert_eq!(option_size, Size::new(30., 20.));
    for point in [Offset::ZERO, Offset::new(30., 0.), Offset::new(0., 20.)] {
        assert_eq!(
            option.transform_point(point),
            field.transform_point(point + Offset::new(0., field_size.height))
        );
    }
    let contact = option.transform_point(Offset::new(15., 10.));
    for phase in [PointerPhase::Down, PointerPhase::Up] {
        let _ = runtime.handle_input(InputEvent::PointerWithMetadata {
            pointer: 2,
            device: 3,
            kind: PointerDeviceKind::Mouse,
            buttons: if phase == PointerPhase::Up {
                0
            } else {
                PRIMARY_POINTER_BUTTON
            },
            button: Some(PRIMARY_POINTER_BUTTON),
            phase,
            position: contact,
            sample: Default::default(),
        });
    }
    frame(&mut runtime, size);
    assert_eq!(controller.text(), "alpha");
    assert!(runtime.tree().element_with_key(&"option".into()).is_none());
}

#[test]
fn a_scaled_field_scales_its_popup_and_hit_geometry() {
    check_transformed_anchor(false);
}

#[test]
fn a_quarter_turned_field_rotates_its_popup_and_hit_geometry() {
    check_transformed_anchor(true);
}

const SCREEN_OPTIONS: &[&str] = &[
    "aardvark",
    "bobcat",
    "chameleon",
    "dingo",
    "elephant",
    "flamingo",
    "goose",
    "hippopotamus",
    "iguana",
    "jaguar",
    "koala",
    "lemur",
    "mouse",
    "northern white rhinoceros",
];

fn resizable_popup(size: Size, up: bool) -> Runtime {
    use incular_widgets::Padding;

    let menu = raw(
        Some(if up {
            OptionsViewOpenDirection::Up
        } else {
            OptionsViewOpenDirection::Down
        }),
        SCREEN_OPTIONS,
        |options| {
            Widget::from(
                ListView::builder(options.len(), {
                    let options = options.to_vec();
                    move |index| Widget::from(Text::new(options[index])).with_key(index as u64)
                })
                .padding(EdgeInsets::ZERO)
                .item_extent(48.)
                .shrink_wrap(true),
            )
        },
    )
    .field_view_builder(|_, controller, focus, _| {
        Widget::from(
            SizedBox::new().width(f32::INFINITY).height(24.).child(
                EditableText::new(controller.clone())
                    .focus_node(focus.clone())
                    .text_direction(TextDirection::Ltr),
            ),
        )
        .with_key("field")
    });
    app(
        Padding::symmetric(
            32.,
            0.,
            Align::new(
                if up {
                    Alignment::CENTER
                } else {
                    Alignment::TOP_LEFT
                },
                menu,
            ),
        ),
        size,
    )
}

fn resize_popup(runtime: &mut Runtime, width: f32, height: f32) {
    let size = Size::new(width, height);
    let mut environment = runtime.environment();
    environment.viewport = size;
    runtime.set_environment(environment);
    frame(runtime, size);
}

fn source_rect(left: f32, top: f32, width: f32, height: f32) -> Rect {
    Rect::from_origin_size(Offset::new(left, top), Size::new(width, height))
}

fn visible_choice_count(runtime: &Runtime) -> usize {
    let menu = rect(runtime, "options");
    (0..SCREEN_OPTIONS.len())
        .filter(|index| {
            let key = (*index as u64).into();
            runtime
                .tree()
                .element_with_key(&key)
                .and_then(|id| runtime.tree().element_bounds(id))
                .is_some_and(|row| row.intersects(menu))
        })
        .count()
}

#[test]
fn landscape_to_portrait_preserves_the_top_anchor_and_all_fourteen_rows() {
    let mut runtime = resizable_popup(Size::new(1920., 1080.), false);
    tap_field(&mut runtime);
    frame(&mut runtime, Size::new(1920., 1080.));
    assert_eq!(rect(&runtime, "field"), source_rect(32., 0., 1856., 24.));
    assert_eq!(
        rect(&runtime, "options"),
        source_rect(32., 24., 1856., 672.)
    );
    assert_eq!(visible_choice_count(&runtime), 14);

    resize_popup(&mut runtime, 1070., 1770.);
    assert_eq!(rect(&runtime, "field"), source_rect(32., 0., 1006., 24.));
    assert_eq!(
        rect(&runtime, "options"),
        source_rect(32., 24., 1006., 672.)
    );
    assert_eq!(visible_choice_count(&runtime), 14);
}

#[test]
fn portrait_to_landscape_caps_downward_options_at_the_window_bottom() {
    let mut runtime = resizable_popup(Size::new(1070., 1770.), false);
    tap_field(&mut runtime);
    frame(&mut runtime, Size::new(1070., 1770.));
    assert_eq!(visible_choice_count(&runtime), 14);
    assert_eq!(
        rect(&runtime, "options"),
        source_rect(32., 24., 1006., 672.)
    );

    resize_popup(&mut runtime, 1920., 580.);
    assert_eq!(rect(&runtime, "field"), source_rect(32., 0., 1856., 24.));
    assert_eq!(
        rect(&runtime, "options"),
        source_rect(32., 24., 1856., 556.)
    );
    assert_eq!(visible_choice_count(&runtime), 12);
}

#[test]
fn tiny_downward_window_overlaps_the_field_to_keep_a_whole_option() {
    let mut runtime = resizable_popup(Size::new(1070., 1770.), false);
    tap_field(&mut runtime);
    frame(&mut runtime, Size::new(1070., 1770.));
    resize_popup(&mut runtime, 1920., 580.);
    assert_eq!(visible_choice_count(&runtime), 12);

    resize_popup(&mut runtime, 1920., 48.);
    assert_eq!(rect(&runtime, "field"), source_rect(32., 0., 1856., 24.));
    assert_eq!(rect(&runtime, "options"), source_rect(32., 0., 1856., 48.));
    assert_eq!(visible_choice_count(&runtime), 1);
}

#[test]
fn upward_options_track_centered_field_and_overlap_it_in_the_shortest_window() {
    let mut runtime = resizable_popup(Size::new(1070., 1770.), true);
    tap_field(&mut runtime);
    frame(&mut runtime, Size::new(1070., 1770.));
    assert_eq!(rect(&runtime, "field"), source_rect(32., 873., 1006., 24.));
    assert_eq!(
        rect(&runtime, "options"),
        source_rect(32., 201., 1006., 672.)
    );
    assert_eq!(visible_choice_count(&runtime), 14);

    resize_popup(&mut runtime, 1920., 580.);
    assert_eq!(rect(&runtime, "field"), source_rect(32., 278., 1856., 24.));
    assert_eq!(rect(&runtime, "options"), source_rect(32., 0., 1856., 278.));
    assert_eq!(visible_choice_count(&runtime), 6);

    resize_popup(&mut runtime, 1920., 90.);
    assert_eq!(rect(&runtime, "field"), source_rect(32., 33., 1856., 24.));
    assert_eq!(rect(&runtime, "options"), source_rect(32., 0., 1856., 48.));
    assert_eq!(visible_choice_count(&runtime), 1);
}
