use std::time::Duration;

use incular_config::{Alignment, Axis, Clip, Constraints, StackFit, TextDirection};
use incular_core::{
    Color, InputEvent, Offset, PRIMARY_POINTER_BUTTON, PointerDeviceKind, PointerPhase,
    PointerSampleMetadata, Size, time::Instant,
};
use incular_rendering::{DisplayList, PaintCommand};
use incular_runtime::{Runtime, TextShortcutPlatform};
use incular_scroll::ScrollController;
use incular_text::{TextEditingController, TextSelection, TextStyle};
use incular_widgets::{
    Align, ColoredBox, EditableText, FocusNode, Positioned, SelectionHandleType, SizedBox, Stack,
};

fn check_alpha(actual: (f32, Option<f32>), expected: (f32, f32)) {
    assert!(
        (actual.0 - expected.0).abs() < 0.01
            && (actual.1.expect("range still has two handles") - expected.1).abs() < 0.01,
        "got {actual:?}, expected {expected:?}"
    );
}

fn verify_offscreen_handles(platform: TextShortcutPlatform, explicit_selection: bool) {
    let controller = TextEditingController::with_text("XXXXX          XXXXX");
    let focus = FocusNode::new();
    let Some(font) = std::env::var_os("INCULAR_FLUTTER_AHEM_PATH") else {
        return;
    };
    let family = "Viewport handle probe Ahem";
    incular_text::register_application_font_as(family, std::fs::read(font).unwrap());
    let style = TextStyle::new()
        .font_size(14.)
        .height(Some(1.))
        .font_family(family);
    let start_color = Color::rgba(215, 38, 193, 255);
    let end_color = Color::rgba(35, 175, 114, 255);
    let editor = EditableText::new(controller.clone())
        .focus_node(focus.clone())
        .text_direction(TextDirection::Ltr)
        .style(style)
        .selection_handle_builder(move |_, handle| {
            let color = if handle.handle_type == SelectionHandleType::Left {
                start_color
            } else {
                end_color
            };
            Stack::new([Positioned::builder()
                .left(handle.anchor.x)
                .top(handle.anchor.y)
                .width(10.)
                .height(10.)
                .child(ColoredBox::new(color, SizedBox::expand()))
                .build()])
            .fit(StackFit::Passthrough)
            .clip_behavior(Clip::None)
            .into()
        });
    let programmatic_scroll = explicit_selection.then(ScrollController::new);
    let editor = if let Some(scroll) = &programmatic_scroll {
        editor
            .show_selection_handles(true)
            .scroll_controller(scroll.clone())
    } else {
        editor
    };
    let mut runtime = Runtime::new(
        Align::new(
            Alignment::TOP_LEFT,
            SizedBox::new().width(100.).child(editor),
        )
        .into(),
    )
    .unwrap();
    runtime.set_text_shortcut_platform(platform);
    let constraints = Constraints::tight(Size::new(800., 600.));
    let now = Instant::now();
    let frame = |rt: &mut Runtime, ms| {
        rt.run_frame_at(constraints, now + Duration::from_millis(ms))
            .unwrap()
    };
    let touch = |rt: &mut Runtime, x, phase, ms| {
        let _ = rt.handle_input_at(
            InputEvent::PointerWithMetadata {
                pointer: 1,
                device: 2,
                kind: PointerDeviceKind::Touch,
                buttons: if phase == PointerPhase::Down {
                    PRIMARY_POINTER_BUTTON
                } else {
                    0
                },
                button: Some(PRIMARY_POINTER_BUTTON),
                sample: PointerSampleMetadata::default(),
                phase,
                position: Offset::new(x, 7.),
            },
            now + Duration::from_millis(ms),
        );
    };
    let long_press = |rt: &mut Runtime, x, ms| {
        touch(rt, x, PointerPhase::Down, ms);
        frame(rt, ms + 550);
        touch(rt, x, PointerPhase::Up, ms + 551);
        frame(rt, ms + 551);
    };
    frame(&mut runtime, 0);
    if explicit_selection {
        touch(&mut runtime, 20., PointerPhase::Down, 10);
        touch(&mut runtime, 20., PointerPhase::Up, 30);
        frame(&mut runtime, 30);
        let field = runtime.focused_element().unwrap();
        assert!(runtime.select_editable_words_in_range(
            field,
            Offset::new(20., 7.),
            Offset::new(20., 7.),
        ));
        frame(&mut runtime, 31);
    } else {
        long_press(&mut runtime, 20., 10);
    }
    let field = runtime.focused_element().unwrap();
    assert_eq!(controller.selection(), TextSelection::new(0, 5));

    let snapshot = |rt: &Runtime| {
        rt.tree()
            .text_field_selection_handle_viewport(field, false)
            .unwrap()
    };
    let check = |rt: &Runtime, vis: (bool, bool), xs: Option<(f32, f32)>, alpha| {
        let geometry = snapshot(rt);
        assert_eq!((geometry.start_in_viewport, geometry.end_in_viewport), vis);
        let end = geometry.handles.end.unwrap();
        if let Some((left, right)) = xs {
            assert!(
                (geometry.handles.start.anchor.x - left).abs() < 0.1,
                "{geometry:?}"
            );
            assert!((end.anchor.x - right).abs() < 0.1, "{geometry:?}");
        }
        let handles = rt.tree().text_field_selection_handles(field).unwrap();
        assert!(handles.is_showing());
        check_alpha(handles.individual_handle_opacities().unwrap(), alpha);
        assert!(focus.has_primary_focus());
    };
    let scroll_to = |rt: &mut Runtime, pixels: f32| {
        if let Some(scroll) = &programmatic_scroll {
            assert!(scroll.jump_to(pixels));
            return;
        }
        let current = rt.tree().text_field_scroll_offset(field).unwrap().x;
        assert!(rt.tree_mut().editable_drag_scroll(
            field,
            Axis::Horizontal,
            Offset::new(pixels - current, 0.),
            Offset::ZERO,
        ));
    };
    let painted = |list: &DisplayList, target| {
        list.expanded().commands().iter().any(|p| match p {
            PaintCommand::Rect { color, .. } => *color == target,
            _ => false,
        })
    };

    let (list, _) = frame(&mut runtime, 711);
    check(&runtime, (true, true), Some((0., 70.)), (1., 1.));
    assert!(painted(&list, start_color) && painted(&list, end_color));

    scroll_to(&mut runtime, 0.25);
    frame(&mut runtime, 718);
    check(&runtime, (true, true), Some((0., 69.75)), (1., 1.));

    scroll_to(&mut runtime, 20.);
    let (_, stats) = frame(&mut runtime, 730);
    assert!(
        stats.requested_another_frame,
        "fading must keep the frame loop alive"
    );
    check(&runtime, (false, true), Some((0., 50.)), (1., 1.));
    let (list, _) = frame(&mut runtime, 805);
    check(&runtime, (false, true), Some((0., 50.)), (0.5, 1.));
    assert!(list.expanded().commands().iter().any(|p| matches!(
        p, PaintCommand::PushOpacity { alpha, .. } if (*alpha - 0.5).abs() < 0.01
    )));
    let (list, _) = frame(&mut runtime, 880);
    check(&runtime, (false, true), Some((0., 50.)), (0., 1.));
    assert!(!painted(&list, start_color) && painted(&list, end_color));

    let max = runtime.tree().editable_max_scroll_extent(field).unwrap();
    scroll_to(&mut runtime, max);
    frame(&mut runtime, 900);
    let (list, _) = frame(&mut runtime, 1050);
    check(&runtime, (false, false), Some((0., 0.)), (0., 0.));
    assert!(!painted(&list, start_color) && !painted(&list, end_color));

    touch(&mut runtime, 80., PointerPhase::Down, 1100);
    touch(&mut runtime, 80., PointerPhase::Up, 1140);
    frame(&mut runtime, 1140);
    assert!(runtime.select_editable_words_in_range(
        field,
        Offset::new(80., 7.),
        Offset::new(80., 7.),
    ));
    frame(&mut runtime, 1600);
    frame(&mut runtime, 2300);
    assert_eq!(controller.selection(), TextSelection::new(15, 20));
    check(&runtime, (true, true), None, (1., 1.));

    // Expose only the selection start, then neither end, without closing
    // the overlay or moving its rightmost leader outside the viewport.
    scroll_to(&mut runtime, 150.);
    frame(&mut runtime, 2320);
    let (list, _) = frame(&mut runtime, 2395);
    check(&runtime, (true, false), None, (1., 0.5));
    assert!(list.expanded().commands().iter().any(|p| matches!(
        p, PaintCommand::PushOpacity { alpha, .. } if (*alpha - 0.5).abs() < 0.01
    )));
    let (list, _) = frame(&mut runtime, 2470);
    assert!(painted(&list, start_color) && !painted(&list, end_color));
    let clip = snapshot(&runtime);
    assert_eq!(clip.handles.end.unwrap().anchor.x, 100.);
    check(&runtime, (true, false), None, (1., 0.));
    scroll_to(&mut runtime, 0.);
    frame(&mut runtime, 2490);
    frame(&mut runtime, 2640);
    check(&runtime, (false, false), Some((100., 100.)), (0., 0.));
    assert_eq!(controller.selection(), TextSelection::new(15, 20));
}

#[test]
fn offscreen_selection_handles_stay_on_the_viewport_edge_and_fade_independently() {
    verify_offscreen_handles(TextShortcutPlatform::Android, false);
}

#[test]
fn apple_selection_handles_fade_independently_after_explicit_word_selection() {
    for platform in [TextShortcutPlatform::Ios, TextShortcutPlatform::MacOs] {
        verify_offscreen_handles(platform, true);
    }
}
