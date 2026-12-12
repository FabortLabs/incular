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

fn tap_key(runtime: &mut Runtime, key: &str) {
    let bounds = rect(runtime, key);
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

fn tap_field(runtime: &mut Runtime) {
    tap_key(runtime, "field");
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

#[test]
fn scrolling_a_focused_field_offscreen_hides_options_and_restores_only_on_mobile() {
    verify_scrolled_autocomplete_focus_policy(false);
}

#[test]
fn scrolling_a_focused_field_offscreen_does_not_reopen_browser_options() {
    verify_scrolled_autocomplete_focus_policy(true);
}

pub fn verify_scrolled_autocomplete_focus_policy(browser: bool) {
    use std::time::Duration;

    use incular_config::TargetPlatform;
    use incular_core::time::Instant;
    use incular_rendering::{DisplayList, PaintCommand};
    use incular_widgets::{ScrollController, internal::RawPointerEvent};

    let size = Size::new(800., 600.);
    let viewport = source_rect(0., 0., 800., 600.);
    const OPTION_INK: incular_core::Color = incular_core::Color::rgba(1, 17, 203, 239);
    // Isolate actual option draws from other framework diagnostics.
    let draws_options = |frame: &DisplayList| {
        frame.expanded().commands().iter().any(
            |command| matches!(command, PaintCommand::Rect { color, .. } if *color == OPTION_INK),
        )
    };
    for (platform, should_restore) in [
        (TargetPlatform::Linux, false),
        (TargetPlatform::MacOs, false),
        (TargetPlatform::Windows, false),
        (TargetPlatform::Android, true),
        (TargetPlatform::Ios, true),
        (TargetPlatform::Fuchsia, true),
    ] {
        let should_restore = should_restore && !browser;
        let scroll = ScrollController::new();
        let autocomplete = raw(None, SCREEN_OPTIONS, |options| {
            ListView::builder(options.len(), {
                let values = options.to_vec();
                move |index| {
                    Widget::from(incular_widgets::ColoredBox::new(
                        OPTION_INK,
                        Text::new(values[index]),
                    ))
                }
            })
            .shrink_wrap(true)
            .item_extent(48.)
            .into()
        });
        let list = ListView::new([
            Widget::from(SizedBox::new().height(1000.)),
            Widget::from(autocomplete),
            Widget::from(SizedBox::new().height(1000.)),
        ])
        .controller(scroll.clone());
        let mut runtime = Runtime::new(WidgetsApp::new(list).into()).unwrap();
        runtime.set_text_target_platform(platform);
        // WASM uses the production default; the native suite explicitly
        // covers both host policies without requiring a browser.
        #[cfg(not(target_arch = "wasm32"))]
        runtime.set_browser_text_input(browser);
        runtime.set_environment(RuntimeEnvironment {
            viewport: size,
            ..RuntimeEnvironment::default()
        });
        let mut now = Instant::now();
        let step = |runtime: &mut Runtime, now| {
            runtime
                .run_frame_at(Constraints::tight(size), now)
                .unwrap()
                .0
        };
        let onstage = |runtime: &Runtime, key: &str| {
            runtime
                .tree()
                .element_with_key(&key.into())
                .and_then(|element| runtime.tree().element_bounds(element))
                .is_some_and(|bounds| bounds.intersects(viewport))
        };
        let initial = step(&mut runtime, now);
        assert!(!onstage(&runtime, "field"));
        assert!(!onstage(&runtime, "options"));
        assert!(
            !draws_options(&initial),
            "a closed menu must start without option paint"
        );

        // scrollUntilVisible ends with Scrollable.ensureVisible, aligning
        // the newly materialized field to the leading edge.
        assert!(scroll.jump_to(1000.));
        now += Duration::from_millis(20);
        step(&mut runtime, now);
        assert!(onstage(&runtime, "field"), "initial return on {platform:?}");
        assert!(!onstage(&runtime, "options"));
        let field_before = runtime.tree().element_with_key(&"field".into()).unwrap();
        let field = rect(&runtime, "field");
        let center = field.origin + Offset::new(field.size.width / 2., field.size.height / 2.);
        for phase in [PointerPhase::Down, PointerPhase::Up] {
            now += Duration::from_millis(10);
            runtime.handle_raw_pointer_event(
                RawPointerEvent::new(
                    1,
                    1,
                    PointerDeviceKind::Touch,
                    if phase == PointerPhase::Down {
                        PRIMARY_POINTER_BUTTON
                    } else {
                        0
                    },
                    center,
                    phase,
                    now,
                )
                .with_button(Some(PRIMARY_POINTER_BUTTON)),
            );
        }
        now += Duration::from_millis(20);
        let opened = step(&mut runtime, now);
        let options = runtime
            .tree()
            .element_with_key(&"options".into())
            .and_then(|id| runtime.tree().element_bounds(id));
        let focus_now = runtime.focused_element().map(|id| {
            (
                id,
                runtime.tree().element_bounds(id),
                runtime.tree().text_controller(id).is_some(),
            )
        });
        assert!(
            onstage(&runtime, "options"),
            "popup opens on {platform:?}; field={field:?}; options={options:?}; focus={focus_now:?}, original field id={field_before:?}, current field id={:?}",
            runtime.tree().element_with_key(&"field".into())
        );
        assert!(draws_options(&opened), "open options must actually paint");

        assert!(scroll.jump_to(0.));
        now += Duration::from_millis(20);
        let hidden = step(&mut runtime, now);
        assert!(!onstage(&runtime, "field"));
        assert!(!onstage(&runtime, "options"), "offscreen on {platform:?}");
        assert!(!draws_options(&hidden), "offscreen options must not paint");
        let mut focus_track = vec![runtime.focused_element()];
        assert_eq!(
            focus_track[0],
            Some(field_before),
            "scrolling the editor out of view must not itself move focus"
        );

        // Flutter's scrollUntilVisible uses a real touch drag, not a
        // controller-only jump. Its initial down is outside the field.
        for (phase, y) in [
            (PointerPhase::Down, 550.),
            (PointerPhase::Move, 525.),
            (PointerPhase::Move, 400.),
            (PointerPhase::Move, 275.),
            (PointerPhase::Move, 150.),
            (PointerPhase::Move, 25.),
            (PointerPhase::Up, 25.),
        ] {
            now += Duration::from_millis(if phase == PointerPhase::Up { 150 } else { 20 });
            runtime.handle_raw_pointer_event(
                RawPointerEvent::new(
                    2,
                    1,
                    PointerDeviceKind::Touch,
                    if phase == PointerPhase::Up {
                        0
                    } else {
                        PRIMARY_POINTER_BUTTON
                    },
                    Offset::new(400., y),
                    phase,
                    now,
                )
                .with_button((phase != PointerPhase::Move).then_some(PRIMARY_POINTER_BUTTON)),
            );
            step(&mut runtime, now);
            focus_track.push(runtime.focused_element());
        }
        assert_eq!(
            focus_track[1] == Some(field_before),
            should_restore,
            "the outside touch-down focus policy must match the host on {platform:?}"
        );
        now += Duration::from_millis(500);
        let returned = step(&mut runtime, now);
        assert!(
            onstage(&runtime, "field"),
            "offset={} on {platform:?}",
            scroll.offset()
        );
        assert_eq!(
            onstage(&runtime, "options"),
            should_restore,
            "{platform:?}; open={focus_now:?}; away and drag focus={focus_track:?}; current={:?}; field={:?}",
            runtime.focused_element(),
            runtime.tree().element_with_key(&"field".into())
        );
        assert_eq!(
            draws_options(&returned),
            should_restore,
            "paint on {platform:?}"
        );

        assert!(scroll.jump_to(scroll.max_offset()));
        now += Duration::from_millis(20);
        step(&mut runtime, now);
        assert!(!onstage(&runtime, "field"));
        assert!(!onstage(&runtime, "options"));
    }
}

#[test]
fn a_popup_hides_at_the_nested_viewport_edge_even_inside_the_window() {
    use incular_config::TargetPlatform;
    use incular_widgets::ScrollController;

    let size = Size::new(800., 600.);
    let scroll = ScrollController::new();
    let autocomplete = raw(None, &["one"], |_| {
        SizedBox::from_size(Size::new(200., 48.)).into()
    });
    let list = ListView::new([
        Widget::from(SizedBox::new().height(300.)),
        Widget::from(autocomplete),
        Widget::from(SizedBox::new().height(500.)),
    ])
    .controller(scroll.clone());
    let mut runtime = app(
        Align::new(
            Alignment::CENTER,
            SizedBox::new().width(800.).height(240.).child(list),
        ),
        size,
    );
    runtime.set_text_target_platform(TargetPlatform::Android);
    let show_at = |runtime: &mut Runtime, offset| {
        assert!(scroll.jump_to(offset));
        frame(runtime, size);
    };
    let options = |runtime: &Runtime| runtime.tree().element_with_key(&"options".into());
    show_at(&mut runtime, 260.);
    tap_field(&mut runtime);
    frame(&mut runtime, size);
    assert!(options(&runtime).is_some());
    let focus = runtime.focused_element().unwrap();

    show_at(&mut runtime, 329.);
    let one_pixel = rect(&runtime, "field");
    assert_eq!(one_pixel.origin.y + one_pixel.size.height, 181.);
    assert!(
        options(&runtime).is_some(),
        "one visible pixel retains the popup"
    );

    show_at(&mut runtime, 330.);
    let touching = rect(&runtime, "field");
    assert_eq!(touching.origin.y + touching.size.height, 180.);
    assert!(touching.intersects(source_rect(0., 0., size.width, size.height)));
    assert!(
        options(&runtime).is_none(),
        "touching the viewport edge has no painted area"
    );
    assert_eq!(runtime.focused_element(), Some(focus));

    show_at(&mut runtime, 260.);
    assert!(options(&runtime).is_some());
    assert_eq!(runtime.focused_element(), Some(focus));
}

const OPEN_DIRECTIONS: [OptionsViewOpenDirection; 3] = [
    OptionsViewOpenDirection::Up,
    OptionsViewOpenDirection::Down,
    OptionsViewOpenDirection::MostSpace,
];

#[test]
fn all_popup_directions_align_a_narrow_rtl_options_view_to_the_fields_right_edge() {
    use incular_widgets::{Directionality, Padding};

    let size = Size::new(800., 600.);
    for direction in OPEN_DIRECTIONS {
        let widget = raw(Some(direction), &["a"], |_| {
            SizedBox::new().width(100.).height(48.).into()
        });
        let mut runtime = app(
            Directionality::new(
                TextDirection::Rtl,
                Padding::symmetric(32., 0., Align::new(Alignment::CENTER, widget)),
            ),
            size,
        );
        assert!(runtime.tree().element_with_key(&"options".into()).is_none());
        tap_field(&mut runtime);
        frame(&mut runtime, size);
        let field = rect(&runtime, "field");
        let options = rect(&runtime, "options");
        assert_eq!(options.size.width, 100.);
        assert_eq!(
            options.origin.x + options.size.width,
            field.origin.x + field.size.width,
            "{direction:?}"
        );
    }
}

#[test]
fn expanding_popup_width_matches_the_field_and_most_space_breaks_a_center_tie_downward() {
    use incular_widgets::Padding;

    let size = Size::new(800., 600.);
    for direction in OPEN_DIRECTIONS {
        let widget = raw(Some(direction), &["a"], |_| SizedBox::expand().into());
        let mut runtime = app(
            Padding::symmetric(32., 0., Align::new(Alignment::CENTER, widget)),
            size,
        );
        tap_field(&mut runtime);
        frame(&mut runtime, size);
        let field = rect(&runtime, "field");
        let options = rect(&runtime, "options");
        assert_eq!(options.size.width, field.size.width);
        match direction {
            OptionsViewOpenDirection::Up => assert_eq!(bottom(options), field.origin),
            OptionsViewOpenDirection::Down | OptionsViewOpenDirection::MostSpace => {
                assert_eq!(options.origin, bottom(field), "{direction:?}");
            }
        }
    }
}

#[test]
fn downward_options_follow_a_moved_field_on_the_first_requested_frame() {
    let size = Size::new(800., 600.);
    let revision = Rc::new(Cell::new(0));
    let child = Widget::from(raw(None, &["chameleon", "elephant"], |_| {
        SizedBox::expand().into()
    }));
    let scene = Widget::stateful_builder(revision.clone(), {
        let revision = revision.clone();
        move |_| {
            Align::new(
                if revision.get() == 0 {
                    Alignment::CENTER
                } else {
                    Alignment::TOP_CENTER
                },
                child.clone(),
            )
            .into()
        }
    });
    let mut runtime = app(scene, size);
    tap_field(&mut runtime);
    frame(&mut runtime, size);
    let field_id = runtime.tree().element_with_key(&"field".into()).unwrap();
    let controller = runtime.tree().text_controller(field_id).unwrap();
    controller.set_text("ele");
    frame(&mut runtime, size);
    let first = rect(&runtime, "field");
    let first_popup = rect(&runtime, "options");
    assert_eq!(first_popup.origin, bottom(first));
    let focus = runtime.focused_element();

    revision.set(1);
    frame(&mut runtime, size);
    let moved = rect(&runtime, "field");
    let moved_popup = rect(&runtime, "options");
    assert!(moved.origin.y < first.origin.y);
    assert_ne!(moved_popup.origin, first_popup.origin);
    assert_eq!(moved_popup.origin, bottom(moved));
    assert_eq!(
        runtime.tree().element_with_key(&"field".into()),
        Some(field_id)
    );
    assert_eq!(runtime.focused_element(), focus);
    assert_eq!(controller.text(), "ele");
}

#[test]
fn tapping_the_third_mounted_option_selects_it_for_every_open_direction() {
    use incular_widgets::GestureDetector;
    use std::cell::RefCell;

    let size = Size::new(800., 600.);
    for direction in OPEN_DIRECTIONS {
        let controller = Rc::new(RefCell::new(None));
        let supplied_count = Rc::new(Cell::new(0));
        let menu = raw(Some(direction), SCREEN_OPTIONS, |_| unreachable!())
            .field_view_builder({
                let controller = controller.clone();
                move |_, editing, focus, _| {
                    controller.replace(Some(editing.clone()));
                    Widget::from(
                        EditableText::new(editing.clone())
                            .focus_node(focus.clone())
                            .text_direction(TextDirection::Ltr)
                            .size(Size::new(800., 24.)),
                    )
                    .with_key("field")
                }
            })
            .options_view_builder({
                let supplied_count = supplied_count.clone();
                move |_, select, values| {
                    supplied_count.set(values.len());
                    let values = values.to_vec();
                    Widget::from(
                        ListView::builder(values.len(), move |index| {
                            let option = values[index];
                            let select = select.clone();
                            Widget::from(
                                GestureDetector::new(Text::new(option))
                                    .on_tap(move || select(option)),
                            )
                            .with_key(option)
                        })
                        .padding(EdgeInsets::all(8.))
                        .item_extent(48.),
                    )
                    .with_key("options")
                }
            });
        let mut runtime = app(
            Column::new([
                Widget::from(SizedBox::new().height(200.)),
                Widget::from(menu),
            ]),
            size,
        );
        assert!(runtime.tree().element_with_key(&"options".into()).is_none());
        tap_field(&mut runtime);
        frame(&mut runtime, size);
        assert_eq!(supplied_count.get(), SCREEN_OPTIONS.len());
        assert!(rect(&runtime, "chameleon").intersects(rect(&runtime, "options")));
        tap_key(&mut runtime, "chameleon");
        frame(&mut runtime, size);
        assert!(
            runtime.tree().element_with_key(&"options".into()).is_none(),
            "{direction:?}"
        );
        assert_eq!(
            controller.borrow().as_ref().unwrap().text(),
            "chameleon",
            "{direction:?}"
        );
    }
}

#[test]
fn a_clamped_popup_overlaps_the_field_only_when_its_direction_cannot_fit_a_row() {
    use incular_widgets::Padding;
    use std::cell::RefCell;

    let size = Size::new(800., 600.);
    for direction in OPEN_DIRECTIONS {
        let at_bottom = Rc::new(Cell::new(0));
        let controller = Rc::new(RefCell::new(None));
        let scene = Widget::stateful_builder(at_bottom.clone(), {
            let at_bottom = at_bottom.clone();
            let controller = controller.clone();
            move |_| {
                let menu = raw(Some(direction), SCREEN_OPTIONS, |options| {
                    let options = options.to_vec();
                    Widget::from(
                        ListView::builder(options.len(), move |index| {
                            Widget::from(Text::new(options[index])).with_key(index as u64)
                        })
                        .padding(EdgeInsets::ZERO)
                        .item_extent(48.)
                        .shrink_wrap(true),
                    )
                })
                .options_builder(|value| {
                    SCREEN_OPTIONS
                        .iter()
                        .copied()
                        .filter(|option| option.contains(&value.text.to_lowercase()))
                        .collect()
                })
                .field_view_builder({
                    let controller = controller.clone();
                    move |_, editing, focus, _| {
                        controller.replace(Some(editing.clone()));
                        Widget::from(
                            SizedBox::new().width(f32::INFINITY).height(24.).child(
                                EditableText::new(editing.clone())
                                    .focus_node(focus.clone())
                                    .text_direction(TextDirection::Ltr),
                            ),
                        )
                        .with_key("field")
                    }
                });
                Padding::symmetric(
                    32.,
                    0.,
                    Align::new(
                        if at_bottom.get() == 0 {
                            Alignment::BOTTOM_CENTER
                        } else {
                            Alignment::TOP_CENTER
                        },
                        menu,
                    ),
                )
                .into()
            }
        });
        let mut runtime = app(scene, size);
        assert!(runtime.tree().element_with_key(&"options".into()).is_none());
        let field_id = runtime.tree().element_with_key(&"field".into()).unwrap();
        tap_field(&mut runtime);
        frame(&mut runtime, size);
        controller.borrow().as_ref().unwrap().set_text("go");
        frame(&mut runtime, size);
        if direction == OptionsViewOpenDirection::Down {
            assert_eq!(rect(&runtime, "options"), source_rect(32., 552., 736., 48.));
            assert_eq!(visible_choice_count(&runtime), 1);
        } else {
            assert_eq!(
                rect(&runtime, "options"),
                source_rect(32., 432., 736., 144.)
            );
            assert_eq!(visible_choice_count(&runtime), 3);
        }

        at_bottom.set(1);
        frame(&mut runtime, size);
        assert_eq!(
            runtime.tree().element_with_key(&"field".into()),
            Some(field_id)
        );
        if direction == OptionsViewOpenDirection::Up {
            assert_eq!(rect(&runtime, "options"), source_rect(32., 0., 736., 48.));
            assert_eq!(visible_choice_count(&runtime), 1);
        } else {
            assert_eq!(rect(&runtime, "options"), source_rect(32., 24., 736., 144.));
            assert_eq!(visible_choice_count(&runtime), 3);
        }
    }
}

fn verify_split_field_popup_edge(direction: OptionsViewOpenDirection) {
    use incular_config::MainAxisAlignment;
    use incular_text::TextEditingController;
    use incular_widgets::{AutocompleteSubmitController, FocusNode};

    let size = Size::new(800., 600.);
    let editing = TextEditingController::new();
    let focus = FocusNode::new();
    let autocomplete = Widget::from(
        RawAutocomplete::new(["a"], |item| (*item).to_owned())
            .split_field(
                editing.clone(),
                focus.clone(),
                AutocompleteSubmitController::new(),
            )
            .options_view_open_direction(direction)
            .options_view_builder(|_, _, _| Widget::from(Text::new("a")).with_key("option")),
    )
    .with_key("anchor");
    let field = Widget::from(
        EditableText::new(editing)
            .focus_node(focus.clone())
            .text_direction(TextDirection::Ltr)
            .size(Size::new(800., 24.)),
    )
    .with_key("field");
    let up = direction == OptionsViewOpenDirection::Up;
    let column = if up {
        Column::new([autocomplete, field]).main_axis_alignment(MainAxisAlignment::End)
    } else {
        Column::new([field, autocomplete])
    };
    let mut runtime = app(column, size);
    assert!(runtime.tree().element_with_key(&"option".into()).is_none());
    focus.request_focus();
    frame(&mut runtime, size);
    assert!(focus.has_focus());
    let anchor = rect(&runtime, "anchor");
    assert_eq!(anchor.size, Size::new(800., 0.));
    let field = rect(&runtime, "field");
    let option = rect(&runtime, "option");
    if up {
        assert_eq!(anchor.origin, field.origin);
        assert_eq!(bottom(option), anchor.origin);
    } else {
        assert_eq!(anchor.origin, bottom(field));
        assert_eq!(option.origin, bottom(anchor));
    }
}

#[test]
fn a_split_field_popup_starts_at_the_empty_anchors_lower_edge_when_opening_down() {
    verify_split_field_popup_edge(OptionsViewOpenDirection::Down);
}

#[test]
fn a_split_field_popup_ends_at_the_empty_anchors_upper_edge_when_opening_up() {
    verify_split_field_popup_edge(OptionsViewOpenDirection::Up);
}
