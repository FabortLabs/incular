//! Flutter 3.50.0 retained Flex and baseline layout counterparts.

use incular_config::{Axis, Constraints, CrossAxisAlignment, MainAxisAlignment, VerticalDirection};
use incular_core::{Offset, Rect, Size};
use incular_widgets::{
    Baseline, Center, Directionality, Flex, Placeholder, SizedBox, TextDirection, Widget,
    internal::{Key, WidgetTree},
};

fn squares(count: u64) -> impl Iterator<Item = Widget> {
    (1..=count).map(|key| Widget::from(SizedBox::square(100.)).with_key(key))
}

fn bounds(tree: &WidgetTree, key: u64) -> Rect {
    let element = tree.element_with_key(&Key::from(key)).expect("fixture key");
    tree.element_bounds(element).expect("fixture bounds")
}

// rendering/flex_test.dart:494, "MainAxisAlignment.spaceBetween with RenderFlex.spacing".
#[test]
fn flex_space_between_with_spacing_relayouts_when_axis_changes() {
    let scene = |axis| {
        Flex::new(axis, squares(3))
            .text_direction(TextDirection::Ltr)
            .main_axis_alignment(MainAxisAlignment::SpaceBetween)
            .spacing(14.)
            .into()
    };
    let frame = Constraints::loose(Size::new(500., 400.));
    let mut tree = WidgetTree::new();
    let root = tree.mount(scene(Axis::Horizontal)).expect("mount");
    tree.layout(frame).expect("horizontal layout");
    for (key, x) in [(1, 0.), (2, 200.), (3, 400.)] {
        let child = bounds(&tree, key);
        assert_eq!((child.origin.x, child.size.width), (x, 100.));
    }
    tree.update(root, scene(Axis::Vertical))
        .expect("change axis");
    tree.layout(frame).expect("vertical layout");
    for (key, y) in [(1, 0.), (2, 150.), (3, 300.)] {
        let child = bounds(&tree, key);
        assert_eq!((child.origin.y, child.size.height), (y, 100.));
    }
}

// rendering/flex_test.dart:914, "children with no baselines are top-aligned".
// Neither child exposes a baseline, even with an explicit alphabetic selector.
#[test]
fn flex_children_without_baselines_stay_at_top_in_both_vertical_directions() {
    let scene = |vertical_direction| {
        Flex::horizontal(squares(2))
            .text_direction(TextDirection::Ltr)
            .text_baseline(incular_text::TextBaseline::Alphabetic)
            .cross_axis_alignment(CrossAxisAlignment::Baseline)
            .vertical_direction(vertical_direction)
            .into()
    };
    let frame = Constraints::tight(Size::new(800., 600.));
    let mut tree = WidgetTree::new();
    let root = tree.mount(scene(VerticalDirection::Up)).expect("mount");
    tree.layout(frame).expect("bottom-up layout");
    let render = tree.render_id(root).unwrap();
    assert!(matches!(
        tree.render_object_kind(render),
        Some(incular_widgets::internal::RenderKind::Flex {
            text_baseline: Some(incular_text::TextBaseline::Alphabetic),
            ..
        }),
    ));
    assert_eq!(tree.baseline(render), None);
    for key in [1, 2] {
        assert_eq!(bounds(&tree, key).origin.y, 0.);
    }
    tree.update(root, scene(VerticalDirection::Down))
        .expect("change vertical direction");
    tree.layout(frame).expect("top-down layout");
    assert_eq!(tree.render_id(root), Some(render));
    assert_eq!(tree.baseline(render), None);
    for key in [1, 2] {
        assert_eq!(bounds(&tree, key).origin.y, 0.);
    }
}

// rendering/flex_test.dart:1256, "Negative RenderFlex.spacing throws an exception".
// The equivalent retained constructor path goes through the Flex widget.
#[cfg(debug_assertions)]
#[test]
fn flex_rejects_negative_spacing_in_debug_instead_of_using_a_zero_gap() {
    let error = std::panic::catch_unwind(|| {
        Widget::from(
            Flex::horizontal(squares(1))
                .text_direction(TextDirection::Ltr)
                .spacing(-15.),
        )
    })
    .expect_err("RenderFlex must reject the negative spacing at construction");
    let diagnostic = error
        .downcast_ref::<String>()
        .map(String::as_str)
        .or_else(|| error.downcast_ref::<&str>().copied())
        .unwrap();
    assert!(diagnostic.contains("RenderFlex.spacing must be non-negative"));
}

// widgets/baseline_test.dart:115, "Baseline does not crash at zero area".
#[test]
fn baseline_placeholder_can_complete_a_zero_area_layout() {
    let baseline = Widget::from(Baseline::new(180., Placeholder::new())).with_key(1_u64);
    let scene = Directionality::new(TextDirection::Ltr, Center::new(baseline));
    let mut tree = WidgetTree::new();
    tree.mount(scene.into()).expect("mount");
    tree.layout(Constraints::tight(Size::ZERO))
        .expect("zero-area layout");
    assert_eq!(
        bounds(&tree, 1),
        Rect::from_origin_size(Offset::ZERO, Size::ZERO)
    );
}

// rendering/flex_test.dart:937, "Vertical Flex Baseline".
#[test]
fn dry_vertical_flex_uses_the_first_real_baseline_in_logical_child_order() {
    use incular_text::TextBaseline;
    use incular_widgets::{ConstrainedBox, Text};

    let square = || Widget::from(SizedBox::square(100.));
    let marked = || {
        Widget::from(ConstrainedBox::new(
            Constraints::tight(Size::new(100., 100.)),
            Baseline::new(10., Text::new("A").text_direction(TextDirection::Ltr)),
        ))
    };
    let scene = |alignment, direction| {
        Flex::vertical([square(), marked(), square(), marked(), square()])
            .text_direction(TextDirection::Ltr)
            .main_axis_alignment(alignment)
            .vertical_direction(direction)
            .into()
    };
    let states = [
        (MainAxisAlignment::Start, VerticalDirection::Down, 110.),
        (MainAxisAlignment::End, VerticalDirection::Down, 210.),
        (MainAxisAlignment::End, VerticalDirection::Up, 310.),
        (MainAxisAlignment::Start, VerticalDirection::Up, 410.),
    ];
    let frame = Constraints::tight(Size::new(800., 600.));
    let mut tree = WidgetTree::new();
    let root = tree.mount(scene(states[0].0, states[0].1)).unwrap();
    let render = tree.render_id(root).unwrap();

    for (alignment, direction, expected) in states {
        tree.update(root, scene(alignment, direction)).unwrap();
        let previous_baseline = tree.baseline(render);
        let previous_size = tree.render_size(render);
        let layouts = tree.diagnostics().layouts;
        for _ in 0..2 {
            assert_eq!(
                tree.dry_baseline(render, frame, TextBaseline::Alphabetic),
                Some(expected),
                "{alignment:?}, {direction:?}",
            );
        }
        assert_eq!(tree.baseline(render), previous_baseline);
        assert_eq!(tree.render_size(render), previous_size);
        assert_eq!(tree.diagnostics().layouts, layouts);
        tree.layout(frame).unwrap();
        assert_eq!(tree.render_id(root), Some(render));
        assert_eq!(tree.baseline(render), Some(expected));
        assert_eq!(tree.render_size(render), Some(Size::new(800., 600.)));
    }
}

#[test]
fn selected_row_baselines_keep_real_paragraph_metrics_and_baselineless_children() {
    use incular_text::TextBaseline;
    use incular_widgets::{ConstrainedBox, Row, Text};

    let marker = |key: u64, baseline| {
        Widget::from(ConstrainedBox::new(
            Constraints::tight(Size::new(100., 100.)),
            Baseline::new(baseline, Text::new("A").text_direction(TextDirection::Ltr)),
        ))
        .with_key(key)
    };
    let scene = |policy| {
        Row::builder()
            .children([
                marker(10, 40.),
                marker(11, 10.),
                Widget::from(SizedBox::square(100.)).with_key(12_u64),
            ])
            .cross_axis_alignment(CrossAxisAlignment::Baseline)
            .text_direction(TextDirection::Ltr)
            .text_baseline(policy)
            .build()
            .into()
    };
    let frame = Constraints::loose(Size::new(400., 200.));
    let mut tree = WidgetTree::new();
    let root = tree.mount(scene(TextBaseline::Alphabetic)).unwrap();
    let render = tree.render_id(root).unwrap();
    for policy in [TextBaseline::Alphabetic, TextBaseline::Ideographic] {
        tree.update(root, scene(policy)).unwrap();
        assert_eq!(tree.dry_baseline(render, frame, policy), Some(40.));
        tree.layout(frame).unwrap();
        assert!(matches!(tree.render_object_kind(render),
            Some(incular_widgets::internal::RenderKind::Flex { text_baseline: Some(actual), .. }) if *actual == policy
        ));
        assert_eq!(tree.render_size(render), Some(Size::new(400., 130.)));
        assert_eq!(tree.baseline(render), Some(40.));
        assert_eq!(
            [10, 11, 12].map(|key| bounds(&tree, key).origin.y),
            [0., 30., 0.]
        );
    }
}

#[test]
fn baseline_type_is_applied_to_the_live_child_and_its_dry_size() {
    use incular_text::TextBaseline;
    use incular_widgets::Text;

    let child = |policy| {
        Baseline::builder()
            .baseline(180.)
            .baseline_type(policy)
            .child(Text::new("A").text_direction(TextDirection::Ltr))
            .build()
            .into()
    };
    let frame = Constraints::loose(Size::new(800., 600.));
    let mut tree = WidgetTree::new();
    let root = tree.mount(child(TextBaseline::Alphabetic)).unwrap();
    let render = tree.render_id(root).unwrap();
    let mut prior = None;
    for policy in [TextBaseline::Alphabetic, TextBaseline::Ideographic] {
        tree.update(root, child(policy)).unwrap();
        let size = tree.dry_layout_size(render, frame).unwrap();
        assert!(size.height >= 180.);
        assert_eq!(tree.dry_baseline(render, frame, policy), Some(180.));
        tree.layout(frame).unwrap();
        assert_eq!(tree.render_size(render), Some(size));
        assert_eq!(tree.baseline(render), Some(180.));
        assert_eq!(tree.render_id(root), Some(render));
        assert_eq!(*prior.get_or_insert(size), size);
    }
}

#[test]
fn baseline_position_uses_the_pinned_fluttertest_fonts_real_metrics() {
    use incular_text::{TextBaseline, TextEngine, TextStyle};
    use incular_widgets::{DefaultTextStyle, Text};

    let sdk = std::path::Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../incular-widgets"))
        .join("../../.tmp/flutter");
    let ahem = sdk.join("packages/flutter_tools/static/Ahem.ttf");
    let source = sdk.join("engine/src/flutter/runtime/test_font_data.cc");
    if !(ahem.is_file() && source.is_file()) {
        eprintln!("Pinned Flutter fonts are needed for the Baseline comparison");
        return;
    }
    let data = std::fs::read_to_string(source).unwrap();
    let embedded = data
        .split_once("static const unsigned char kFlutterTestFont[] = {")
        .unwrap()
        .1
        .split_once("};")
        .unwrap()
        .0;
    let font: Vec<u8> = embedded
        .split(',')
        .filter_map(|token| token.trim().strip_prefix("0x"))
        .map(|byte| u8::from_str_radix(byte, 16).unwrap())
        .collect();
    assert_eq!(font.len(), 2984);
    let mut engine = TextEngine::with_system_fonts(false);
    assert!(engine.register_font_bytes_as("Baseline Ahem", std::fs::read(ahem).unwrap()));
    assert!(engine.register_font_bytes_as("Baseline FlutterTest", font));

    let text = |family: &str| {
        DefaultTextStyle::new(
            TextStyle::new().font_family(family).font_size(100.),
            Widget::from(Text::new("X").text_direction(TextDirection::Ltr)).with_key(141_u64),
        )
    };
    let scene = |use_baseline| {
        Center::new(if use_baseline {
            Widget::from(
                Baseline::new(175., text("Baseline FlutterTest"))
                    .baseline_type(TextBaseline::Alphabetic),
            )
            .with_key(142_u64)
        } else {
            text("Baseline Ahem").into()
        })
        .into()
    };
    let frame = Constraints::tight(Size::new(800., 600.));
    let mut tree = WidgetTree::with_text_engine(engine);
    let root = tree.mount(scene(false)).unwrap();
    tree.layout(frame).unwrap();
    assert_eq!(bounds(&tree, 141).size, Size::new(100., 100.));

    tree.update(root, scene(true)).unwrap();
    tree.layout(frame).unwrap();
    assert_eq!(bounds(&tree, 141).size, Size::new(100., 100.));
    assert_eq!(bounds(&tree, 142).size, Size::new(100., 200.));
    assert_eq!(
        bounds(&tree, 141).origin.y - bounds(&tree, 142).origin.y,
        100.
    );
}
