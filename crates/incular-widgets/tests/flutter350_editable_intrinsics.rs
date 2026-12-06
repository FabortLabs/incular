//! Actual retained editor measurement against the Flutter 3.50.0 Ahem fixture.

use incular_config::{Constraints, TextDirection};
use incular_core::Size;
use incular_text::{
    StrutStyle, TextEditingController, TextScaler, TextStyle, register_application_font_as,
};
use incular_widgets::{EditableText, Widget, internal::WidgetTree};

const FAMILY: &str = "Pinned Editable Ahem";

fn base_style() -> Option<TextStyle> {
    let Ok(font) = std::env::var("INCULAR_FLUTTER_AHEM_PATH") else {
        return None;
    };
    let bytes = std::fs::read(font).expect("read pinned Ahem");
    register_application_font_as(FAMILY, bytes);
    Some(TextStyle::default().font_family(FAMILY).font_size(10.))
}

fn frame(tree: &mut WidgetTree) {
    tree.layout(Constraints::loose(Size::new(400., 600.)))
        .unwrap();
}

fn editor(controller: &TextEditingController, style: &TextStyle) -> EditableText {
    EditableText::new(controller.clone())
        .style(style.clone())
        .text_direction(TextDirection::Ltr)
        // The reference is low-level RenderEditable, whose cursor is 1px.
        // Widget-level EditableText's existing 2px default is unchanged.
        .cursor_width(1.)
}

#[test]
fn an_explicit_scaler_updates_the_intrinsic_width_without_scaling_the_caret_gap() {
    let Some(style) = base_style() else { return };
    let controller = TextEditingController::with_text("Hello World");
    let scene =
        |scale| Widget::from(editor(&controller, &style).text_scaler(TextScaler::linear(scale)));
    let mut tree = WidgetTree::new();
    let root = tree.mount(scene(1.)).unwrap();
    frame(&mut tree);
    let render = tree.render_id(root);
    let before = tree.element_bounds(root);
    let layouts = tree.diagnostics().layouts;
    assert_eq!(tree.editable_max_intrinsic_width(root), Some(112.));
    assert_eq!(tree.element_bounds(root), before);
    assert_eq!(tree.diagnostics().layouts, layouts);

    tree.update(root, scene(2.)).unwrap();
    frame(&mut tree);
    assert_eq!(tree.render_id(root), render);
    assert_eq!(tree.editable_max_intrinsic_width(root), Some(222.));
    assert_eq!(
        tree.editable_intrinsic_height(root, f32::INFINITY),
        Some(20.)
    );
    assert_eq!(tree.element_bounds(root).unwrap().size.height, 20.);
}

#[test]
fn switching_from_unlimited_lines_to_one_updates_intrinsics_and_the_retained_viewport() {
    let Some(style) = base_style() else { return };
    let controller = TextEditingController::with_text("A\nA\nA\nA\nA");
    let scene = |lines| Widget::from(editor(&controller, &style).max_lines(lines));
    let mut tree = WidgetTree::new();
    let root = tree.mount(scene(None)).unwrap();
    let render = tree.render_id(root);
    frame(&mut tree);
    assert_eq!(
        tree.editable_intrinsic_height(root, f32::INFINITY),
        Some(50.)
    );
    assert_eq!(tree.element_bounds(root).unwrap().size.height, 50.);

    tree.update(root, scene(Some(1))).unwrap();
    frame(&mut tree);
    assert_eq!(tree.render_id(root), render);
    assert_eq!(
        tree.editable_intrinsic_height(root, f32::INFINITY),
        Some(10.)
    );
    assert_eq!(tree.element_bounds(root).unwrap().size.height, 10.);
}

#[test]
fn a_forced_strut_controls_both_intrinsic_and_laid_out_height() {
    let Some(style) = base_style() else { return };
    let controller = TextEditingController::with_text("Hello World");
    let scene = |force| {
        let editor = editor(&controller, &style);
        if force {
            editor
                .strut_style(StrutStyle::new().font_size(100.).force_strut_height(true))
                .into()
        } else {
            editor.into()
        }
    };
    let mut tree = WidgetTree::new();
    let root = tree.mount(scene(false)).unwrap();
    frame(&mut tree);
    let render = tree.render_id(root);
    assert_eq!(
        tree.editable_intrinsic_height(root, f32::INFINITY),
        Some(10.)
    );
    assert_eq!(tree.element_bounds(root).unwrap().size.height, 10.);

    tree.update(root, scene(true)).unwrap();
    frame(&mut tree);
    assert_eq!(tree.render_id(root), render);
    assert_eq!(
        tree.editable_intrinsic_height(root, f32::INFINITY),
        Some(100.)
    );
    assert_eq!(tree.element_bounds(root).unwrap().size.height, 100.);
    assert_eq!(tree.editable_max_intrinsic_width(root), Some(112.));
}

#[test]
fn an_explicit_scaler_resolves_the_strut_without_following_ambient_scaling() {
    let Some(style) = base_style() else { return };
    let controller = TextEditingController::with_text("Hello World");
    let scene = |explicit| {
        let field = editor(&controller, &style);
        if explicit {
            field
                .text_scaler(TextScaler::linear(2.))
                .strut_style(StrutStyle::new().font_size(50.).force_strut_height(true))
                .into()
        } else {
            field.into()
        }
    };
    let mut tree = WidgetTree::new();
    let mut ambient = tree.environment().clone();
    ambient.text_scale = 3.;
    tree.set_environment(ambient.clone());
    let root = tree.mount(scene(false)).unwrap();
    frame(&mut tree);
    let render = tree.render_id(root);
    assert_eq!(tree.element_bounds(root).unwrap().size.height, 30.);
    assert_eq!(tree.editable_max_intrinsic_width(root), Some(332.));

    tree.update(root, scene(true)).unwrap();
    frame(&mut tree);
    assert_eq!(tree.render_id(root), render);
    assert_eq!(tree.element_bounds(root).unwrap().size.height, 100.);
    assert_eq!(tree.editable_intrinsic_height(root, 200.), Some(100.));
    assert_eq!(tree.editable_max_intrinsic_width(root), Some(222.));

    ambient.text_scale = 4.;
    tree.set_environment(ambient);
    frame(&mut tree);
    assert_eq!(tree.element_bounds(root).unwrap().size.height, 100.);
    assert_eq!(tree.editable_max_intrinsic_width(root), Some(222.));

    tree.update(root, scene(false)).unwrap();
    frame(&mut tree);
    assert_eq!(tree.render_id(root), render);
    assert_eq!(tree.element_bounds(root).unwrap().size.height, 40.);
    assert_eq!(tree.editable_max_intrinsic_width(root), Some(442.));
}

#[test]
fn default_editor_strut_stabilizes_line_height_when_the_glyph_font_falls_back() {
    let Some(style) = base_style() else { return };
    const FALLBACK: &str = "Pinned Editable Inter";
    register_application_font_as(
        FALLBACK,
        include_bytes!("../../../harness/flutter/fonts/Inter-Regular.ttf").to_vec(),
    );
    let style = style.font_size(20.).fallback_families([FALLBACK]);
    let controller = TextEditingController::with_text("AΨ");
    let scene = |disabled| {
        let field = editor(&controller, &style);
        Widget::from(if disabled {
            field.strut_style(StrutStyle::new().font_size(0.))
        } else {
            field
        })
    };
    let mut tree = WidgetTree::new();
    let root = tree.mount(scene(false)).unwrap();
    frame(&mut tree);
    let render = tree.render_id(root);
    assert_eq!(tree.element_bounds(root).unwrap().size.height, 20.);
    assert_eq!(tree.editable_intrinsic_height(root, 200.), Some(20.));

    tree.update(root, scene(true)).unwrap();
    frame(&mut tree);
    assert_eq!(tree.render_id(root), render);
    let height = tree.element_bounds(root).unwrap().size.height;
    assert!(height > 20., "fallback line height is {height}");
    assert_eq!(tree.editable_intrinsic_height(root, 200.), Some(height));

    tree.update(root, scene(false)).unwrap();
    frame(&mut tree);
    assert_eq!(tree.element_bounds(root).unwrap().size.height, 20.);

    let before = tree.text_diagnostics();
    for value in ["AAΨ", "ΨA", "AAAAΨ"] {
        controller.set_text(value);
        frame(&mut tree);
        assert_eq!(tree.element_bounds(root).unwrap().size.height, 20.);
    }
    let after = tree.text_diagnostics();
    assert_eq!(after.strut_font_shapes, before.strut_font_shapes);
    assert!(after.strut_font_hits >= before.strut_font_hits + 3);

    register_application_font_as(
        "Late Editor Font",
        include_bytes!("../../../harness/flutter/fonts/Inter-Regular.ttf").to_vec(),
    );
    assert!(tree.has_pending_application_fonts());
    let before_layout = tree.diagnostics().layouts;
    assert!(tree.editable_intrinsic_widths(root).is_some());
    assert!(!tree.has_pending_application_fonts());
    assert_eq!(tree.diagnostics().layouts, before_layout);
    frame(&mut tree);
    assert!(tree.diagnostics().layouts > before_layout);
    assert!(tree.text_diagnostics().strut_font_shapes > after.strut_font_shapes);
    assert_eq!(tree.element_bounds(root).unwrap().size.height, 20.);
}

#[test]
fn minimum_intrinsic_width_uses_word_breaks_and_never_includes_the_caret_gap() {
    use incular_text::TextIntrinsicWidths;

    let Some(style) = base_style() else { return };
    let style = style.line_height_multiplier(1.);
    let controller = TextEditingController::with_text("12345");
    let scene = |scale, lines| {
        editor(&controller, &style)
            .text_scaler(TextScaler::linear(scale))
            .max_lines(lines)
            .into()
    };
    let mut tree = WidgetTree::new();
    let root = tree.mount(scene(1., Some(1))).unwrap();
    let retained = tree.render_id(root);
    assert_eq!(tree.editable_min_intrinsic_width(root), Some(50.));
    assert_eq!(tree.editable_max_intrinsic_width(root), Some(52.));
    assert_eq!(
        tree.editable_intrinsic_height(root, f32::INFINITY),
        Some(10.)
    );

    controller.set_text("Hi World");
    tree.update(root, scene(1., None)).unwrap();
    frame(&mut tree);
    let actual = tree.element_bounds(root);
    let layouts = tree.diagnostics().layouts;
    assert_eq!(
        tree.editable_intrinsic_widths(root),
        Some(TextIntrinsicWidths { min: 50., max: 82. })
    );
    assert_eq!(tree.element_bounds(root), actual);
    assert_eq!(tree.diagnostics().layouts, layouts);

    tree.update(root, scene(2., None)).unwrap();
    frame(&mut tree);
    assert_eq!(tree.render_id(root), retained);
    assert_eq!(
        tree.editable_intrinsic_widths(root),
        Some(TextIntrinsicWidths {
            min: 100.,
            max: 162.
        })
    );
}

fn editable_debug_properties(
    tree: &WidgetTree,
    id: incular_widgets::internal::ElementId,
) -> std::collections::BTreeMap<String, String> {
    use incular_core::DiagnosticsSerializationOptions;
    let node = tree.element_diagnostics(id).unwrap();
    node.properties()
        .iter()
        .filter_map(|property| {
            let entry = property.to_json(DiagnosticsSerializationOptions::default(), &());
            Some((
                entry["name"].as_str()?.to_owned(),
                entry["description"].as_str()?.to_owned(),
            ))
        })
        .collect()
}

#[test]
fn the_cold_editable_reports_settings_without_materializing_or_observing_its_layout() {
    use incular_core::{Color, reactivity::TrackingGuard};
    use incular_text::TextSelection;
    use std::{cell::Cell, rc::Rc};

    let Some(style) = base_style() else { return };
    let style = style.height(Some(1.));
    let controller = TextEditingController::with_text("12345");
    let scene = |cursor, locale: &str| {
        Widget::from(
            editor(&controller, &style)
                .show_cursor(false)
                .cursor_color(cursor)
                .locale(locale.parse().unwrap()),
        )
    };
    let mut tree = WidgetTree::new();
    let root = tree.mount(scene(Color::BLACK, "ja-JP")).unwrap();
    let render = tree.render_id(root);
    assert!(tree.parent(root).is_none());
    assert_eq!(tree.editable_min_intrinsic_width(root), Some(50.));
    assert_eq!(tree.editable_max_intrinsic_width(root), Some(52.));
    assert_eq!(
        tree.editable_intrinsic_height(root, f32::INFINITY),
        Some(10.)
    );

    let observed = Rc::new(Cell::new(0));
    let observed_reads = observed.clone();
    let before = {
        let _tracking = TrackingGuard::enter(move |_| observed_reads.set(observed_reads.get() + 1));
        editable_debug_properties(&tree, root)
    };
    assert_eq!(observed.get(), 0);
    assert!(before["renderObject"].starts_with("RenderEditable"));
    for (name, expected) in [
        ("maxLines", "1"),
        ("minLines", "null"),
        ("locale", "ja-JP"),
        ("fontSize", "10.0"),
        ("lineHeight", "1.0x"),
        ("cursorColor", "Color(0xff000000)"),
        ("showCursor", "false"),
        ("selectionColor", "null"),
        ("selection", "null"),
        ("scrollOffset", "(0.0, 0.0)"),
    ] {
        assert_eq!(
            before.get(name).map(String::as_str),
            Some(expected),
            "{name}"
        );
    }
    assert!(!before.contains_key("constraints"));
    assert!(!before.contains_key("size"));
    assert!(!before.contains_key("text"));
    assert_eq!(tree.diagnostics().layouts, 0);

    controller.set_text("a😀b");
    controller.set_selection(TextSelection::new(1, 5));
    tree.update(root, scene(Color::WHITE, "en-US")).unwrap();
    frame(&mut tree);
    let after = editable_debug_properties(&tree, root);
    assert_eq!(tree.render_id(root), render);
    assert_eq!(after["selection"], "1 → 3 (UTF-16)");
    assert_eq!(after["locale"], "en-US");
    assert_eq!(after["cursorColor"], "Color(0xffffffff)");
    assert!(after.contains_key("constraints"));
    assert!(after.contains_key("size"));
}

#[test]
fn an_obscured_editable_diagnostic_never_exposes_text_or_range_offsets() {
    use incular_core::DiagnosticLevel;
    use incular_text::TextSelection;

    let Some(style) = base_style() else { return };
    let controller = TextEditingController::with_text("unmistakable private value");
    controller.set_selection(TextSelection::new(2, 7));
    let mut tree = WidgetTree::new();
    let root = tree
        .mount(editor(&controller, &style).obscure_text(true).into())
        .unwrap();
    frame(&mut tree);
    let node = tree.element_diagnostics(root).unwrap();
    let contents = node.to_string_deep(DiagnosticLevel::Hidden);
    assert!(
        !contents.contains("unmistakable private value"),
        "{contents}"
    );
    let details = editable_debug_properties(&tree, root);
    assert_eq!(details["selection"], "redacted");
    assert!(!details.contains_key("text"));
}
