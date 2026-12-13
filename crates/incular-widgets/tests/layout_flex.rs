//! Flex descriptor behavior tests.

use incular_config::{
    Axis, CrossAxisAlignment, FlexFit, MainAxisAlignment, MainAxisSize, TextDirection,
    VerticalDirection,
};
use incular_widgets::{Column, Expanded, Flex, Flexible, Row, SizedBox, Spacer, Text, Widget};

#[test]
fn builders_match_explicit_defaults() {
    assert_eq!(Row::builder().build(), Row::default());
    assert_eq!(Column::builder().build(), Column::default());
    assert_eq!(Flex::builder().build(), Flex::default());
    assert_eq!(Spacer::builder().build(), Spacer::default());

    let child: Widget = Text::new("child").into();
    assert_eq!(
        Flexible::builder().child(child.clone()).build(),
        Flexible::new(child.clone())
    );
    assert_eq!(
        Expanded::builder().child(child.clone()).build(),
        Expanded::new(child)
    );
}

#[test]
fn builders_convert_widget_children_and_preserve_valid_values() {
    let row = Row::builder()
        .children([SizedBox::shrink(), SizedBox::shrink()])
        .spacing(8.0)
        .build();
    assert_eq!(row.children.len(), 2);
    assert_eq!(row.spacing, 8.0);

    let column = Column::builder()
        .children([Text::new("first"), Text::new("second")])
        .build();
    assert_eq!(column.children.len(), 2);

    // Flutter 3.41.7 rendering/flex.dart RenderFlex._getFlex returns 0 for a
    // flex of 0 and `if (flex > 0)` (lines 726 and 1232) treats it as
    // inflexible, so Flexible and Expanded keep a flex of 0 unchanged.
    let flexible = Flexible::builder()
        .child(SizedBox::shrink())
        .flex(0)
        .fit(FlexFit::Tight)
        .build();
    assert_eq!(flexible.flex, 0);
    assert_eq!(flexible.fit, FlexFit::Tight);

    let expanded = Expanded::builder()
        .child(SizedBox::shrink())
        .flex(0)
        .build();
    assert_eq!(expanded.flex, 0);
}

// Flutter 3.41.7 widgets/spacer.dart:45 `assert(flex > 0)`: a Spacer with zero
// flex is rejected in debug builds, it is not floored to one.
#[cfg(debug_assertions)]
#[test]
#[should_panic(expected = "Spacer flex must be greater than zero")]
fn spacer_rejects_zero_flex_through_the_builder() {
    let _ = Spacer::builder().flex(0).build();
}

#[cfg(debug_assertions)]
#[test]
#[should_panic(expected = "Spacer flex must be greater than zero")]
fn spacer_rejects_zero_flex_through_flex_factor() {
    let _ = Spacer::flex_factor(0);
}

#[test]
fn builder_preserves_flex_configuration() {
    let row = Row::builder()
        .children([Text::new("first"), Text::new("second")])
        .main_axis_alignment(MainAxisAlignment::SpaceEvenly)
        .main_axis_size(MainAxisSize::Min)
        .cross_axis_alignment(CrossAxisAlignment::End)
        .text_direction(TextDirection::Rtl)
        .vertical_direction(VerticalDirection::Up)
        .spacing(12.0)
        .build();

    assert_eq!(row.main_axis_alignment, MainAxisAlignment::SpaceEvenly);
    assert_eq!(row.main_axis_size, MainAxisSize::Min);
    assert_eq!(row.cross_axis_alignment, CrossAxisAlignment::End);
    assert_eq!(row.text_direction, Some(TextDirection::Rtl));
    assert_eq!(row.vertical_direction, VerticalDirection::Up);
    assert_eq!(row.spacing, 12.0);
    assert_eq!(row.children.len(), 2);
    let _: Widget = row.into();

    let flex = Flex::builder()
        .direction(Axis::Vertical)
        .children([Text::new("child")])
        .build();
    assert_eq!(flex.direction, Axis::Vertical);
    assert_eq!(flex.children.len(), 1);
    let _: Widget = flex.into();
}

#[test]
fn flexible_and_expanded_preserve_lowering() {
    let flexible = Flexible::builder()
        .child(Text::new("flexible"))
        .flex(3)
        .fit(FlexFit::Loose)
        .build();
    assert_eq!(flexible.flex, 3);
    assert_eq!(flexible.fit, FlexFit::Loose);
    assert_eq!(Widget::from(flexible).debug_type_name(), "Flexible");

    let expanded = Expanded::builder()
        .child(Text::new("expanded"))
        .flex(2)
        .build();
    assert_eq!(expanded.flex, 2);
    // Flutter keeps `Expanded` as its own widget in the element tree.
    assert_eq!(Widget::from(expanded).debug_type_name(), "Expanded");
}

#[cfg(debug_assertions)]
#[test]
fn debug_rejects_negative_spacing_from_all_flex_construction_paths() {
    use std::panic::catch_unwind;

    let invalid = [
        catch_unwind(|| {
            let _ = Row::builder().spacing(-8.).build();
        }),
        catch_unwind(|| {
            let _ = Column::new([SizedBox::shrink()]).spacing(-8.);
        }),
        catch_unwind(|| {
            let _ = Flex::builder().spacing(-8.).build();
        }),
        catch_unwind(|| {
            let mut flex = Flex::horizontal([SizedBox::shrink()]);
            flex.spacing = -8.;
            let _: Widget = flex.into();
        }),
    ];
    assert!(invalid.iter().all(Result::is_err));
}

#[cfg(not(debug_assertions))]
#[test]
fn release_flex_spacing_keeps_the_existing_non_negative_fallback() {
    assert_eq!(Row::builder().spacing(-8.).build().get_spacing(), 0.);
}
