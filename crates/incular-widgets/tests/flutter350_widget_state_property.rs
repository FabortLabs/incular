use incular_core::Color;
use incular_text::TextStyle;
use incular_widgets::{
    BorderRadius, BorderSide, MouseCursor, RoundedRectangleBorder, WidgetState as State,
    WidgetStateBorderSide, WidgetStateColor, WidgetStateMouseCursor, WidgetStateOutlinedBorder,
    WidgetStateProperty, WidgetStatePropertyAll, WidgetStateTextStyle, WidgetStates,
};

const ORIGINAL_STATES: [State; 7] = [
    State::Hovered,
    State::Focused,
    State::Pressed,
    State::Dragged,
    State::Selected,
    State::Disabled,
    State::Error,
];

fn states<const N: usize>(items: [State; N]) -> WidgetStates {
    items.into_iter().collect()
}

#[test]
fn resolver_receives_the_states_and_preserves_insertion_order() {
    let property =
        WidgetStateProperty::resolve_with(|states: WidgetStates| states.iter().next().unwrap());
    for state in ORIGINAL_STATES {
        assert_eq!(property.resolve(states([state])), state);
    }
    assert_eq!(
        property.resolve(states([State::Error, State::Hovered, State::Error])),
        State::Error
    );
}

#[test]
fn ordered_boolean_constraints_return_matching_values_or_nullable_default() {
    let active = State::Hovered | State::Focused | State::Pressed;
    let property = WidgetStateProperty::from_nullable_map([
        (active.clone() & State::Error, Some("active error")),
        (State::Disabled | State::Error, Some("kinda sus")),
        (
            !(State::Dragged | State::Selected) & !active.clone(),
            Some("this is boring"),
        ),
        (active, Some("active")),
    ]);
    assert_eq!(
        property.resolve(states([State::Focused, State::Error])),
        Some("active error")
    );
    assert_eq!(
        property.resolve(states([State::ScrolledUnder])),
        Some("this is boring")
    );
    assert_eq!(
        property.resolve(states([State::Disabled])),
        Some("kinda sus")
    );
    assert_eq!(property.resolve(states([State::Hovered])), Some("active"));
    assert_eq!(property.resolve(states([State::Dragged])), None);
}

#[test]
fn the_all_factory_ignores_interaction_state() {
    let property = WidgetStateProperty::all(123);
    for state in ORIGINAL_STATES {
        assert_eq!(property.resolve(states([state])), 123);
    }
}

#[test]
fn the_constant_property_works_for_both_empty_and_populated_sets() {
    const PROPERTY: WidgetStatePropertyAll<i32> = WidgetStatePropertyAll(123);
    assert_eq!(PROPERTY.resolve(states([])), 123);
    for state in ORIGINAL_STATES {
        assert_eq!(PROPERTY.resolve(states([state])), 123);
    }
}

#[test]
fn constant_properties_format_color_and_fraction_like_flutter() {
    assert_eq!(
        WidgetStatePropertyAll(Some(Color::WHITE)).to_string(),
        "WidgetStatePropertyAll(Color(alpha: 1.0000, red: 1.0000, green: 1.0000, blue: 1.0000, colorSpace: ColorSpace.sRGB))",
    );
    assert_eq!(
        WidgetStatePropertyAll(Some(33. + 1. / 3.)).to_string(),
        "WidgetStatePropertyAll(33.3)",
    );
}

#[test]
fn text_style_interpolation_resolves_each_endpoint_with_the_supplied_states() {
    let first = WidgetStateProperty::all(TextStyle::new().font_size(14.));
    let second = WidgetStateProperty::all(TextStyle::new().font_size(20.));
    for (t, expected) in [(0., 14.), (0.5, 17.), (1., 20.)] {
        let value = WidgetStateProperty::lerp(
            Some(first.clone()),
            Some(second.clone()),
            t,
            |from, to, t| TextStyle::lerp_optional(from.as_ref(), to.as_ref(), t),
        )
        .unwrap();
        assert_eq!(value.resolve(states([])).unwrap().size, expected);
    }
    let dynamic = WidgetStateProperty::resolve_with(|states: WidgetStates| {
        TextStyle::new().font_size(if states.contains(State::Focused) {
            10.
        } else {
            4.
        })
    });
    let value = WidgetStateProperty::lerp(Some(dynamic), Some(second), 0.5, |from, to, t| {
        TextStyle::lerp_optional(from.as_ref(), to.as_ref(), t)
    })
    .unwrap();
    assert_eq!(value.resolve(states([])).unwrap().size, 12.);
    assert_eq!(value.resolve(states([State::Focused])).unwrap().size, 15.);
}

#[test]
fn border_side_interpolation_matches_color_and_width_without_adding_a_stroke() {
    let red = BorderSide::solid(Color::from_argb32(0xffff0000), 4.);
    let blue = BorderSide::solid(Color::from_argb32(0xff0000ff), 12.);
    // The original matcher names byte 127 within its tolerance.
    // Flutter's precise midpoint rounds to byte 128 in toARGB32().
    for (t, color, width) in [
        (0., 0xffff0000, 4.),
        (0.5, 0xff800080, 8.),
        (1., 0xff0000ff, 12.),
    ] {
        let result = WidgetStateBorderSide::lerp(
            Some(WidgetStateProperty::all(Some(red))),
            Some(WidgetStateProperty::all(Some(blue))),
            t,
        )
        .unwrap()
        .resolve(states([]))
        .unwrap();
        assert_eq!(result.color.to_argb32(), color);
        assert_eq!(result.width, width);
        assert_eq!(result.stroke_align, red.stroke_align);
    }
    let result = WidgetStateBorderSide::lerp(None, Some(WidgetStateProperty::all(Some(blue))), 0.)
        .unwrap()
        .resolve(states([]));
    assert_eq!(
        result,
        Some(BorderSide::solid(Color::from_argb32(0x000000ff), 0.))
    );
    assert!(WidgetStateBorderSide::lerp(None, None, 0.5).is_none());
    let absent = WidgetStateProperty::all(None::<BorderSide>);
    assert!(
        WidgetStateBorderSide::lerp(Some(absent.clone()), Some(absent), 0.5)
            .unwrap()
            .resolve(states([]))
            .is_none()
    );
}

#[test]
fn typed_map_equality_compares_mapping_contents_but_resolution_keeps_order() {
    let active = || State::Focused | State::Hovered;
    let entries = |white, black| [(active(), white), (State::ANY, black)];
    let a = WidgetStateColor::from_map(entries(Color::WHITE, Color::BLACK));
    let b = WidgetStateColor::from_map(entries(Color::WHITE, Color::BLACK));
    let c = WidgetStateColor::from_map(entries(Color::BLACK, Color::WHITE));
    assert_eq!(a, b);
    assert_ne!(a, c);
    let switched =
        WidgetStateColor::from_map([(State::ANY, Color::BLACK), (active(), Color::WHITE)]);
    assert_eq!(a, switched);
    assert_eq!(a.resolve(states([State::Focused])), Color::WHITE);
    assert_eq!(switched.resolve(states([State::Focused])), Color::BLACK);

    let white = BorderSide::solid(Color::WHITE, 1.);
    let black = BorderSide::default();
    let side =
        |first, second| WidgetStateBorderSide::from_map([(active(), first), (State::ANY, second)]);
    assert_eq!(side(white, black), side(white, black));
    assert_ne!(side(white, black), side(black, white));

    let outline = |first, second| {
        WidgetStateOutlinedBorder::from_map([
            (
                active(),
                RoundedRectangleBorder::new(first, BorderRadius::ZERO),
            ),
            (
                State::ANY,
                RoundedRectangleBorder::new(second, BorderRadius::ZERO),
            ),
        ])
    };
    assert_eq!(outline(white, black), outline(white, black));
    assert_ne!(outline(white, black), outline(black, white));

    let cursor =
        |first, second| WidgetStateMouseCursor::from_map([(active(), first), (State::ANY, second)]);
    assert_eq!(
        cursor(MouseCursor::Defer, MouseCursor::Uncontrolled),
        cursor(MouseCursor::Defer, MouseCursor::Uncontrolled)
    );
    assert_ne!(
        cursor(MouseCursor::Defer, MouseCursor::Uncontrolled),
        cursor(MouseCursor::Uncontrolled, MouseCursor::Defer)
    );

    let style = |first, second| {
        WidgetStateTextStyle::from_map([
            (active(), TextStyle::new().color(first)),
            (State::ANY, TextStyle::new().color(second)),
        ])
    };
    assert_eq!(
        style(Color::WHITE, Color::BLACK),
        style(Color::WHITE, Color::BLACK)
    );
    assert_ne!(
        style(Color::WHITE, Color::BLACK),
        style(Color::BLACK, Color::WHITE)
    );
}

#[test]
fn direct_mapper_equality_and_hash_ignore_order_but_resolution_does_not() {
    use std::hash::{DefaultHasher, Hash, Hasher};

    use incular_widgets::WidgetStateMapper;

    let a = WidgetStateMapper::new([(State::Hovered.into(), "hover"), (State::ANY, "default")]);
    let b = WidgetStateMapper::new([(State::ANY, "default"), (State::Hovered.into(), "hover")]);
    let hash = |mapper: &WidgetStateMapper<&str>| {
        let mut hasher = DefaultHasher::new();
        mapper.hash(&mut hasher);
        hasher.finish()
    };
    assert_eq!(a, b);
    assert_eq!(hash(&a), hash(&b));
    assert_eq!(a.resolve(states([State::Hovered])), "hover");
    assert_eq!(b.resolve(states([State::Hovered])), "default");
    assert_eq!(a.resolve(states([])), "default");
    let property: WidgetStateProperty<_> = a.clone().into();
    assert_eq!(property.resolve(states([State::Hovered])), "hover");

    let overwrite = WidgetStateMapper::new([
        (State::Hovered.into(), "old"),
        (State::ANY, "default"),
        (State::Hovered.into(), "new"),
    ]);
    assert_eq!(overwrite.resolve(states([State::Hovered])), "new");
    assert_eq!(overwrite.resolve(states([State::Pressed])), "default");
    assert_ne!(overwrite, a);
}

#[test]
fn direct_mapper_returns_null_or_reports_an_unmatched_rule() {
    use incular_widgets::WidgetStateMapper;

    let nullable = WidgetStateMapper::new_nullable([(State::Hovered.into(), Some("hover"))]);
    assert_eq!(nullable.resolve(states([State::Hovered])), Some("hover"));
    assert_eq!(nullable.resolve(states([State::Pressed])), None);
    let required = WidgetStateMapper::new([(State::Hovered.into(), "hover")]);
    assert_eq!(required.maybe_resolve(states([State::Pressed])), None);
    assert!(
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            required.resolve(states([State::Pressed]))
        }))
        .is_err()
    );
}

#[test]
fn the_ready_made_cursors_fall_back_to_the_arrow_while_disabled() {
    for (cursor, enabled) in [
        (WidgetStateMouseCursor::clickable(), MouseCursor::Click),
        (
            WidgetStateMouseCursor::adaptive_clickable(),
            MouseCursor::Basic,
        ),
        (WidgetStateMouseCursor::textable(), MouseCursor::Text),
    ] {
        assert_eq!(cursor.resolve(states([State::Hovered])), enabled);
        assert_eq!(
            cursor.resolve(states([State::Hovered, State::Disabled])),
            MouseCursor::Basic
        );
    }
}
