//! The exact rendering/paragraph_intrinsics_test.dart query sequences.

use incular_config::{Axis, Constraints, TextDirection};
use incular_core::Size;
use incular_text::{StrutStyle, TextEngine, TextScaler, TextStyle};
use incular_widgets::{
    Directionality, ListBody, SizedBox, Text, Widget,
    internal::{Key, WidgetTree},
};

const FAMILY: &str = "Pinned Flutter intrinsic query Ahem";
const PARAGRAPH: Key = Key::Value(9);
const LIST: Key = Key::Value(10);

fn pinned_tree() -> WidgetTree {
    let font = std::env::var_os("INCULAR_FLUTTER_AHEM_PATH")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| {
            std::path::Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../incular-widgets"))
                .join("../../.tmp/flutter/packages/flutter_tools/static/Ahem.ttf")
        });
    let mut engine = TextEngine::with_system_fonts(false);
    assert!(engine.register_font_bytes_as(FAMILY, std::fs::read(font).unwrap()));
    WidgetTree::with_text_engine(engine)
}

fn paragraph(text: &str) -> Text {
    Text::new(text).text_direction(TextDirection::Ltr).style(
        TextStyle::new()
            .font_family(FAMILY)
            .font_size(10.)
            .height(Some(1.)),
    )
}

#[test]
fn list_body_and_paragraph_report_the_same_single_child_intrinsics_in_both_axes() {
    let scene = |axis| {
        Directionality::new(
            TextDirection::Ltr,
            Widget::from(
                ListBody::new([Widget::from(paragraph("Hello World")).with_key(PARAGRAPH)])
                    .main_axis(axis),
            )
            .with_key(LIST),
        )
        .into()
    };
    let mut tree = pinned_tree();
    let render =
        |tree: &WidgetTree, key: &Key| tree.render_id(tree.element_with_key(key).unwrap()).unwrap();
    let root = tree.mount(scene(Axis::Vertical)).unwrap();
    tree.layout(Constraints::at_most(800., f32::INFINITY))
        .unwrap();
    let paragraph = render(&tree, &PARAGRAPH);
    let list = render(&tree, &LIST);
    let inf = f32::INFINITY;
    let max = tree.max_intrinsic_width(paragraph, inf).unwrap();
    let min = tree.min_intrinsic_width(paragraph, inf).unwrap();
    let constrained = 0.9 * max;
    let one = tree.min_intrinsic_height(paragraph, inf).unwrap();
    let two = tree.min_intrinsic_height(paragraph, constrained).unwrap();
    let many = tree.min_intrinsic_height(paragraph, 0.).unwrap();
    assert_eq!(max, 110.);
    assert!(0. < min && min < max);
    assert!(one < two && two < one * 3. && two < many);
    for (width, height) in [(inf, one), (constrained, two), (0., many)] {
        assert_eq!(tree.max_intrinsic_height(paragraph, width), Some(height));
    }

    for axis in [Axis::Vertical, Axis::Horizontal] {
        tree.update(root, scene(axis)).unwrap();
        let limits = if axis.is_horizontal() {
            Constraints::at_most(f32::INFINITY, 600.)
        } else {
            Constraints::at_most(800., f32::INFINITY)
        };
        tree.layout(limits).unwrap();
        let before = tree.diagnostics().layouts;
        assert!(matches!(
            tree.render_object_kind(list),
            Some(incular_widgets::internal::RenderKind::ListBody { direction }) if direction.axis() == axis
        ));
        assert_eq!(render(&tree, &LIST), list);
        assert_eq!(render(&tree, &PARAGRAPH), paragraph);
        for height in [inf, 0.] {
            assert_eq!(tree.min_intrinsic_width(list, height), Some(min));
            assert_eq!(tree.max_intrinsic_width(list, height), Some(max));
        }
        for (width, expected) in [(inf, one), (constrained, two), (min, two), (0., many)] {
            assert_eq!(
                tree.min_intrinsic_height(list, width),
                Some(expected),
                "{axis:?} {width}"
            );
            assert_eq!(
                tree.max_intrinsic_height(list, width),
                Some(expected),
                "{axis:?} {width}"
            );
        }
        assert_eq!(tree.diagnostics().layouts, before);
    }
}

#[test]
fn a_horizontal_list_sums_both_intrinsic_dimensions_while_a_vertical_list_uses_maxima() {
    let scene = |axis| {
        Directionality::new(
            TextDirection::Ltr,
            ListBody::new([
                SizedBox::new().width(10.).height(20.),
                SizedBox::new().width(30.).height(40.),
            ])
            .main_axis(axis),
        )
        .into()
    };
    let mut tree = WidgetTree::new();
    let root = tree.mount(scene(Axis::Vertical)).unwrap();
    tree.layout(Constraints::at_most(800., f32::INFINITY))
        .unwrap();
    let [child] = tree.children(root).unwrap() else {
        panic!("list in Directionality")
    };
    let id = tree.render_id(*child).unwrap();
    for (axis, size) in [
        (Axis::Vertical, Size::new(30., 40.)),
        (Axis::Horizontal, Size::new(40., 60.)),
    ] {
        tree.update(root, scene(axis)).unwrap();
        tree.layout(if axis.is_horizontal() {
            Constraints::at_most(f32::INFINITY, 600.)
        } else {
            Constraints::at_most(800., f32::INFINITY)
        })
        .unwrap();
        assert!(matches!(
            tree.render_object_kind(id),
            Some(incular_widgets::internal::RenderKind::ListBody { direction }) if direction.axis() == axis
        ));
        assert_eq!(tree.min_intrinsic_width(id, 100.), Some(size.width));
        assert_eq!(tree.max_intrinsic_width(id, 0.), Some(size.width));
        assert_eq!(tree.min_intrinsic_height(id, 100.), Some(size.height));
        assert_eq!(tree.max_intrinsic_height(id, 0.), Some(size.height));
    }
}

#[test]
fn a_retained_paragraph_updates_the_intrinsic_width_when_its_text_scaler_changes() {
    let view = |scale| {
        paragraph("Hello World")
            .text_scaler(TextScaler::linear(scale))
            .into()
    };
    let mut tree = pinned_tree();
    let root = tree.mount(view(1.)).unwrap();
    let id = tree.render_id(root).unwrap();
    assert_eq!(tree.max_intrinsic_width(id, f32::INFINITY), Some(110.));
    tree.update(root, view(2.)).unwrap();
    assert_eq!(tree.max_intrinsic_width(id, f32::INFINITY), Some(220.));
    assert_eq!(tree.render_id(root), Some(id));
    assert_eq!(tree.diagnostics().layouts, 0);
}

#[test]
fn retained_max_lines_caps_the_actual_intrinsic_height_for_hard_breaks() {
    let view = |cap| paragraph("A\nA\nA\nA\nA").max_lines(cap).into();
    let mut tree = pinned_tree();
    let root = tree.mount(view(None)).unwrap();
    let id = tree.render_id(root).unwrap();
    assert_eq!(tree.max_intrinsic_height(id, f32::INFINITY), Some(50.));
    tree.update(root, view(Some(1))).unwrap();
    assert_eq!(tree.max_intrinsic_height(id, f32::INFINITY), Some(10.));
    assert_eq!(tree.render_id(root), Some(id));
    assert_eq!(tree.diagnostics().layouts, 0);
}

#[test]
fn a_forced_strut_sets_the_retained_paragraphs_intrinsic_height() {
    let view = |enabled| {
        let text = paragraph("Hello World");
        if enabled {
            text.strut_style(StrutStyle::new().font_size(100.).force_strut_height(true))
                .into()
        } else {
            text.into()
        }
    };
    let mut tree = pinned_tree();
    let root = tree.mount(view(false)).unwrap();
    let id = tree.render_id(root).unwrap();
    assert_eq!(tree.max_intrinsic_height(id, f32::INFINITY), Some(10.));
    tree.update(root, view(true)).unwrap();
    assert_eq!(tree.max_intrinsic_height(id, f32::INFINITY), Some(100.));
    assert_eq!(tree.render_id(root), Some(id));
    assert_eq!(tree.diagnostics().layouts, 0);
}
