use std::{cell::RefCell, rc::Rc, time::Duration};

use incular_config::{Alignment, Constraints, TextDirection};
use incular_core::{Color, Offset, Size, time::Instant};
use incular_rendering::{DisplayList, PaintCommand};
use incular_runtime::{Runtime, TextShortcutPlatform};
use incular_scroll::ScrollController;
use incular_text::{TextEditingController, TextSelection, TextStyle};
use incular_widgets::{Align, EditableText, FocusNode, SizedBox, Widget, internal::Key};

const TOOLBAR: Color = Color::rgba(14, 160, 137, 255);
const MENU_KEY: &str = "editor lifecycle toolbar";
const FIELD_KEY: &str = "editor lifecycle field";
const LIMITS: Size = Size {
    width: 300.,
    height: 200.,
};

fn paints_toolbar(list: &DisplayList) -> bool {
    list.expanded().commands().iter().any(|command| {
        matches!(
            command, PaintCommand::Rect { color, .. } if *color == TOOLBAR
        )
    })
}

fn menu(log: &Rc<RefCell<Vec<bool>>>) -> Widget {
    Widget::box_(Size::new(48., 22.), TOOLBAR)
        .with_key(MENU_KEY)
        .observe_retained_mount({
            let log = log.clone();
            move |mounted| log.borrow_mut().push(mounted)
        })
}

fn frame(runtime: &mut Runtime, start: Instant, millis: u64) -> DisplayList {
    runtime
        .run_frame_at(
            Constraints::tight(LIMITS),
            start + Duration::from_millis(millis),
        )
        .unwrap()
        .0
}

fn verify_controller_scroll(platform: TextShortcutPlatform) {
    let mobile = matches!(
        platform,
        TextShortcutPlatform::Android | TextShortcutPlatform::Ios
    );
    let editor = TextEditingController::with_text("hello \n world \n this \n is \n text");
    editor.set_selection(TextSelection::collapsed(0));
    let focus = FocusNode::new();
    let scroll = ScrollController::new();
    let lifecycle = Rc::new(RefCell::new(Vec::new()));
    let field = EditableText::new(editor.clone())
        .focus_node(focus.clone())
        .text_direction(TextDirection::Ltr)
        .max_lines(Some(3))
        .style(TextStyle::new().font_size(16.).height(Some(1.4)))
        .scroll_controller(scroll.clone())
        .show_selection_handles(true)
        .selection_handles_builder(|_, _| SizedBox::shrink().into())
        .context_menu_builder({
            let lifecycle = lifecycle.clone();
            move |_, _| menu(&lifecycle)
        });
    let mut runtime = Runtime::new(
        Align::new(
            Alignment::TOP_LEFT,
            SizedBox::new()
                .width(180.)
                .height(50.)
                .child(Widget::from(field).with_key(FIELD_KEY)),
        )
        .into(),
    )
    .unwrap();
    runtime.set_text_shortcut_platform(platform);
    let start = Instant::now();
    frame(&mut runtime, start, 0);
    focus.request_focus();
    frame(&mut runtime, start, 16);
    let field = runtime.focused_element().unwrap();
    assert!(runtime.select_editable_words_in_range(
        field,
        Offset::new(20., 10.),
        Offset::new(20., 10.)
    ));
    assert_eq!(editor.selection(), TextSelection::new(0, 5));
    frame(&mut runtime, start, 32);
    assert!(runtime.show_editable_text_toolbar(field));
    frame(&mut runtime, start, 48);
    let shown = frame(&mut runtime, start, 248);
    let menu_key = Key::from(MENU_KEY);
    assert!(paints_toolbar(&shown) && runtime.tree().element_with_key(&menu_key).is_some());
    assert_eq!(*lifecycle.borrow(), [true]);

    assert!(scroll.jump_to(50.));
    let first_jump = frame(&mut runtime, start, 264);
    let hidden = frame(&mut runtime, start, 464);
    assert_eq!(scroll.offset(), 50.);
    assert_eq!(editor.selection(), TextSelection::new(0, 5));
    assert!(focus.has_primary_focus());
    let overlay = runtime.tree().text_field_toolbar_state(field).unwrap();
    assert_eq!(overlay.is_showing(), !mobile);
    if mobile {
        assert!(
            !paints_toolbar(&first_jump),
            "the old toolbar must not flash for one frame"
        );
        assert!(runtime.tree().element_with_key(&menu_key).is_none());
        assert!(!paints_toolbar(&hidden));
        assert_eq!(*lifecycle.borrow(), [true, false]);
    }

    assert!(scroll.jump_to(0.));
    frame(&mut runtime, start, 480);
    let returned = frame(&mut runtime, start, 680);
    assert_eq!(overlay.is_showing(), !mobile);
    if mobile {
        assert!(!paints_toolbar(&returned));
        assert!(runtime.show_editable_text_toolbar(field));
        frame(&mut runtime, start, 696);
        assert!(paints_toolbar(&frame(&mut runtime, start, 896)));
    } else {
        assert!(paints_toolbar(&returned));
    }
    assert!(focus.has_primary_focus());
    assert_eq!(editor.selection(), TextSelection::new(0, 5));
}

#[test]
fn jumping_the_editor_scroll_past_selection_unmounts_only_the_mobile_toolbar() {
    for platform in [
        TextShortcutPlatform::Android,
        TextShortcutPlatform::Ios,
        TextShortcutPlatform::Linux,
    ] {
        verify_controller_scroll(platform);
    }
}

fn verify_visible_selection_while_scrolling(angle: f32, platform: TextShortcutPlatform) {
    use incular_widgets::{Center, Transform};

    const FAMILY: &str = "Pinned rotated editor Ahem";
    let Some(path) = std::env::var_os("INCULAR_FLUTTER_AHEM_PATH") else {
        return;
    };
    incular_text::register_application_font_as(FAMILY, std::fs::read(path).unwrap());
    let editor = TextEditingController::with_text("line\nabcdefghijklmnop\nmore\nlines");
    let focus = FocusNode::new();
    let scroll = ScrollController::new();
    let lifecycle = Rc::new(RefCell::new(Vec::new()));
    let field = EditableText::new(editor.clone())
        .focus_node(focus.clone())
        .text_direction(TextDirection::Ltr)
        .max_lines(Some(3))
        .style(
            TextStyle::new()
                .font_family(FAMILY)
                .font_size(16.)
                .height(Some(1.)),
        )
        .scroll_controller(scroll.clone())
        .context_menu_builder({
            let lifecycle = lifecycle.clone();
            move |_, _| menu(&lifecycle)
        });
    let mut runtime = Runtime::new(
        Center::new(Transform::rotation(
            angle,
            SizedBox::new()
                .width(180.)
                .height(50.)
                .child(Widget::from(field).with_key(FIELD_KEY)),
        ))
        .into(),
    )
    .unwrap();
    runtime.set_text_shortcut_platform(platform);
    let start = Instant::now();
    frame(&mut runtime, start, 0);
    focus.request_focus();
    frame(&mut runtime, start, 16);
    let field = runtime.focused_element().unwrap();
    editor.set_selection(TextSelection::new(12, 15));
    frame(&mut runtime, start, 32);
    assert!(runtime.show_editable_text_toolbar(field));
    frame(&mut runtime, start, 48);
    assert!(paints_toolbar(&frame(&mut runtime, start, 248)));

    assert!(scroll.jump_to(4.));
    let after = frame(&mut runtime, start, 264);
    assert_eq!(scroll.offset(), 4.);
    let endpoints = runtime
        .tree()
        .text_field_selection_handle_viewport(field, false)
        .unwrap();
    assert!(endpoints.start_in_viewport && endpoints.end_in_viewport);
    assert!(focus.has_primary_focus());
    assert_eq!(editor.selection(), TextSelection::new(12, 15));
    let mobile = matches!(
        platform,
        TextShortcutPlatform::Android | TextShortcutPlatform::Ios
    );
    assert_eq!(
        paints_toolbar(&after),
        !mobile,
        "{platform:?}, angle {angle}"
    );
    let expected: &[bool] = if mobile { &[true, false] } else { &[true] };
    assert_eq!(*lifecycle.borrow(), expected);
}

#[test]
fn a_controller_jump_closes_the_mobile_toolbar_even_when_both_endpoints_stay_visible() {
    for angle in [0., std::f32::consts::FRAC_PI_2] {
        for platform in [
            TextShortcutPlatform::Android,
            TextShortcutPlatform::Ios,
            TextShortcutPlatform::Linux,
        ] {
            verify_visible_selection_while_scrolling(angle, platform);
        }
    }
}
