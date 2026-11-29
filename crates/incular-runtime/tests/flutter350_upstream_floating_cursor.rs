use std::time::Duration;

use incular_config::{Constraints, TextDirection};
use incular_core::{Color, InputEvent, Offset, PointerPhase, Size, time::Instant};
use incular_platform::{FloatingCursorDragState as Drag, FlutterFloatingCursorPoint};
use incular_rendering::{Brush, DisplayList, PaintCommand};
use incular_runtime::{Runtime, TextShortcutPlatform};
use incular_text::{TextEditingController, TextSelection, TextStyle, register_application_font_as};
use incular_widgets::EditableText;

const TEXT: &str = "hello world this is fun and cool and awesome!";
const RED: Color = Color::rgba(255, 0, 0, 255);

fn view() -> Constraints {
    Constraints::tight(Size::new(800., 600.))
}

fn mount(deterministic: bool) -> Option<(Runtime, TextEditingController, Instant)> {
    const FAMILY: &str = "FlutterTest direct floating cursor";
    let font = std::env::var_os("INCULAR_FLUTTER_TEST_FONT_PATH")?;
    register_application_font_as(FAMILY, std::fs::read(font).unwrap());
    let controller = TextEditingController::with_text(TEXT);
    let editor = EditableText::new(controller.clone())
        .text_direction(TextDirection::Ltr)
        .style(TextStyle::new().font_family(FAMILY).font_size(14.))
        .cursor_color(RED);
    let mut runtime = Runtime::new(editor.into()).unwrap();
    runtime.set_text_shortcut_platform(TextShortcutPlatform::Android);
    runtime.set_debug_deterministic_cursor(deterministic);
    let time = Instant::now();
    runtime.run_frame_at(view(), time).unwrap();
    let at = Offset::new(50., 9.);
    for (step, phase) in [PointerPhase::Down, PointerPhase::Up]
        .into_iter()
        .enumerate()
    {
        let _ = runtime.handle_input_at(
            InputEvent::Pointer {
                phase,
                position: at,
            },
            time + Duration::from_millis(step as u64 + 16),
        );
    }
    let time = time + Duration::from_millis(32);
    runtime.run_frame_at(view(), time).unwrap();
    assert!(runtime.focused_element().is_some());
    Some((runtime, controller, time))
}

fn direct(runtime: &mut Runtime, state: Drag, x: f32, y: f32) {
    assert!(runtime.update_floating_cursor(FlutterFloatingCursorPoint {
        state,
        offset: Offset::new(x, y),
    }));
}

fn finish(runtime: &mut Runtime, time: &mut Instant) {
    direct(runtime, Drag::End, 0., 0.);
    *time += Duration::from_millis(250);
    runtime.run_frame_at(view(), *time).unwrap();
}

#[test]
fn the_floating_cursor_places_at_the_exact_offset_after_reversing_from_either_edge() {
    let Some((mut runtime, controller, mut time)) = mount(true) else {
        return;
    };
    controller.set_selection(TextSelection::collapsed(29));
    runtime.run_frame_at(view(), time).unwrap();
    for (coordinates, before, after) in [
        ([2090., 2100., 2090., 1400.], 29, 8),
        ([-5000., -5010., -5000., -4850.], 8, 10),
    ] {
        direct(&mut runtime, Drag::Start, 20., 20.);
        for x in coordinates {
            direct(&mut runtime, Drag::Update, x, 20.);
            assert_eq!(controller.selection(), TextSelection::collapsed(before));
        }
        finish(&mut runtime, &mut time);
        assert_eq!(controller.selection(), TextSelection::collapsed(after));
    }
}

#[test]
fn a_nonzero_floating_start_origin_changes_the_final_selection_only_after_settle() {
    let Some((mut runtime, controller, mut time)) = mount(true) else {
        return;
    };
    controller.set_selection(TextSelection::collapsed(29));
    runtime.run_frame_at(view(), time).unwrap();
    direct(&mut runtime, Drag::Start, 20., 20.);
    direct(&mut runtime, Drag::Update, -250., 20.);
    assert_eq!(controller.selection(), TextSelection::collapsed(29));
    finish(&mut runtime, &mut time);
    assert_eq!(controller.selection(), TextSelection::collapsed(10));
}

#[test]
fn a_floating_cursor_can_end_without_moving_or_changing_its_selection() {
    let Some((mut runtime, controller, mut time)) = mount(true) else {
        return;
    };
    controller.set_selection(TextSelection::collapsed(29));
    runtime.run_frame_at(view(), time).unwrap();
    direct(&mut runtime, Drag::Start, 0., 0.);
    assert_eq!(controller.selection(), TextSelection::collapsed(29));
    finish(&mut runtime, &mut time);
    assert_eq!(controller.selection(), TextSelection::collapsed(29));
}

fn caret_visible(frame: &DisplayList) -> bool {
    frame.commands().iter().any(|command| {
        let color = match command {
            PaintCommand::Rect { color, .. }
            | PaintCommand::RRect {
                brush: Brush::Solid(color),
                ..
            } => color,
            _ => return false,
        };
        color.red == RED.red
            && color.green == RED.green
            && color.blue == RED.blue
            && color.alpha != 0
    })
}

#[test]
fn a_floating_caret_is_steady_during_drag_then_resumes_blinking() {
    let Some((mut runtime, _, mut time)) = mount(false) else {
        return;
    };
    let observe = |runtime: &mut Runtime, time: &mut Instant, blinking| {
        let phase = caret_visible(&runtime.run_frame_at(view(), *time).unwrap().0);
        for (step, millis) in [500, 500, 50, 500, 500].into_iter().enumerate() {
            *time += Duration::from_millis(millis);
            let on = caret_visible(&runtime.run_frame_at(view(), *time).unwrap().0);
            assert_eq!(
                on,
                if blinking {
                    phase ^ matches!(step, 0 | 3)
                } else {
                    true
                }
            );
        }
    };
    observe(&mut runtime, &mut time, true);
    direct(&mut runtime, Drag::Start, 0., 0.);
    observe(&mut runtime, &mut time, false);
    finish(&mut runtime, &mut time);
    observe(&mut runtime, &mut time, true);
}

#[test]
fn a_new_floating_gesture_can_interrupt_a_previous_settle() {
    let Some((mut runtime, controller, mut time)) = mount(true) else {
        return;
    };
    controller.set_selection(TextSelection::collapsed(29));
    runtime.run_frame_at(view(), time).unwrap();
    direct(&mut runtime, Drag::Start, 20., 20.);
    direct(&mut runtime, Drag::Update, -250., 20.);
    assert_eq!(controller.selection(), TextSelection::collapsed(29));
    direct(&mut runtime, Drag::End, 0., 0.);
    direct(&mut runtime, Drag::Start, 20., 20.);
    time += Duration::from_millis(250);
    runtime.run_frame_at(view(), time).unwrap();
    direct(&mut runtime, Drag::Update, -250., 20.);
    finish(&mut runtime, &mut time);
    assert_eq!(controller.text(), TEXT);
    assert!(controller.selection().is_collapsed());
}
