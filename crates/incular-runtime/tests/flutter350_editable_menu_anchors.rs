//! Real EditableText context menu builders receive Flutter selection anchors.
use std::{cell::Cell, rc::Rc, time::Duration};

use incular_config::{Alignment, Constraints, EdgeInsets, TextDirection};
use incular_core::{Matrix4, Offset, Size, time::Instant};
use incular_runtime::{Runtime, TextShortcutPlatform};
use incular_text::{TextEditingController, TextSelection, TextStyle};
use incular_widgets::{
    Align, EditableText, FocusNode, Padding, SizedBox, TextSelectionToolbarAnchors, Transform,
    Widget,
};

fn show_menu(text: &str, selection: TextSelection, perspective: f64, x: f32, bottom: f32) {
    let Some(path) = std::env::var_os("INCULAR_FLUTTER_AHEM_PATH") else {
        return;
    };
    const FAMILY: &str = "Pinned editable toolbar Ahem";
    incular_text::register_application_font_as(FAMILY, std::fs::read(path).unwrap());
    let controller = TextEditingController::with_text(text);
    controller.set_selection(selection);
    let focus = FocusNode::new();
    let shown = Rc::new(Cell::new(None::<TextSelectionToolbarAnchors>));
    let editor = EditableText::new(controller.clone())
        .focus_node(focus.clone())
        .autofocus(true)
        .text_direction(TextDirection::Ltr)
        .style(TextStyle::new().font_family(FAMILY).font_size(14.))
        .max_lines(if text.contains('\n') { None } else { Some(1) })
        .context_menu_builder({
            let shown = shown.clone();
            move |_, menu| {
                shown.set(Some(menu.anchors));
                Widget::from(SizedBox::square(20.)).with_key("neutral toolbar marker")
            }
        });
    let mut matrix = *Matrix4::IDENTITY.columns();
    matrix[7] = perspective;
    let transform = Transform::from_matrix4(
        Matrix4::from_columns(matrix),
        SizedBox::new().width(400.).child(editor),
    )
    .unwrap();
    let scene = Align::new(
        Alignment::TOP_LEFT,
        Padding::new(EdgeInsets::only(40., 40., 0., 0.), transform),
    );
    let mut runtime = Runtime::new(scene.into()).unwrap();
    runtime.set_text_shortcut_platform(TextShortcutPlatform::Android);
    let view = Constraints::tight(Size::new(800., 600.));
    let now = Instant::now();
    runtime.run_frame_at(view, now).unwrap();
    let field = runtime.focused_element().unwrap();
    assert!(runtime.show_editable_text_toolbar(field));
    runtime
        .run_frame_at(view, now + Duration::from_millis(16))
        .unwrap();
    assert!(
        runtime
            .tree()
            .element_with_key(&"neutral toolbar marker".into())
            .is_some()
    );
    let anchors = shown.get().unwrap();
    let secondary = anchors.secondary_anchor.unwrap();
    for (actual, expected) in [
        (anchors.primary_anchor, Offset::new(x, 40.)),
        (secondary, Offset::new(x, bottom)),
    ] {
        assert!(
            (actual.x - expected.x).abs() < 0.001,
            "{actual:?} != {expected:?}"
        );
        assert!(
            (actual.y - expected.y).abs() < 0.001,
            "{actual:?} != {expected:?}"
        );
    }
    assert!(focus.has_primary_focus());
    assert_eq!(controller.selection(), selection);
}

#[test]
fn a_flat_range_uses_its_center_instead_of_the_extent() {
    show_menu("abcdefghij", TextSelection::new(2, 8), 0., 110., 54.);
}

#[test]
fn a_projected_range_uses_local_endpoints_and_clamps_to_the_projected_editor() {
    show_menu(
        "abcdefghij",
        TextSelection::new(2, 8),
        0.01,
        110.,
        40. + 14. / 1.14,
    );
}

#[test]
fn a_projected_collapsed_menu_also_clamps_to_the_projected_editor() {
    show_menu(
        "abcdefghij",
        TextSelection::collapsed(5),
        0.01,
        110.,
        40. + 14. / 1.14,
    );
}

#[test]
fn a_multiline_range_uses_the_full_editor_width() {
    show_menu("abcde\nfghij", TextSelection::new(2, 8), 0., 240., 68.);
}
