//! Real toolbar paste leaves a correctly sized, unclipped focused cursor.
use std::{cell::RefCell, path::PathBuf, rc::Rc, time::Duration};

use incular_config::{Alignment, Constraints, RuntimeEnvironment, TargetPlatform, TextDirection};
use incular_core::{
    Color, InputEvent, Offset, PRIMARY_POINTER_BUTTON, PointerDeviceKind, PointerPhase, Rect, Size,
    Transform, time::Instant,
};
use incular_rendering::{Brush, DisplayList, PaintCommand, RRect};
use incular_runtime::Runtime;
use incular_text::{TextEditingController, TextSelection, TextStyle, register_application_font_as};
use incular_widgets::{
    Align, Column, ContextMenuButtonType, Directionality, EditableText, FocusNode, GestureDetector,
    SizedBox, Widget,
};

const CURSOR: Color = Color::from_argb32(0xff2196f3);
const FONT: &str = "Pinned Flutter Ahem Clipboard Cursor";

fn style() -> Option<TextStyle> {
    let path = std::env::var_os("INCULAR_FLUTTER_AHEM_PATH")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                .join("../../.tmp/flutter/packages/flutter_tools/static/Ahem.ttf")
        });
    if !path.is_file() {
        eprintln!("Pinned Flutter Ahem missing; exact geometry comparison skipped");
        return None;
    }
    register_application_font_as(FONT, std::fs::read(path).unwrap());
    Some(
        TextStyle::new()
            .font_family(FONT)
            .font_size(20.)
            .line_height_multiplier(1.),
    )
}

fn center(rect: Rect) -> Offset {
    rect.origin + Offset::new(rect.size.width / 2., rect.size.height / 2.)
}

fn painted_cursor(list: &DisplayList) -> (Rect, Option<RRect>) {
    let mut transforms = vec![Transform::IDENTITY];
    let mut clips = Vec::new();
    let mut caret = Vec::new();
    for cmd in list.commands() {
        let transform = *transforms.last().unwrap();
        let to_world = |rect| transform.try_transform_rect_bbox(rect).unwrap();
        match cmd {
            PaintCommand::PushTransform { transform: next } => {
                transforms.push(transform.then(*next))
            }
            PaintCommand::PopTransform => {
                transforms.pop();
            }
            PaintCommand::PushClip { rect } => clips.push(Some(to_world(*rect))),
            PaintCommand::PushClipRRect { rrect, .. } => clips.push(Some(to_world(rrect.rect))),
            PaintCommand::PushClipPath { .. } => clips.push(None),
            PaintCommand::PopClip => {
                clips.pop();
            }
            PaintCommand::Rect {
                rect,
                color: CURSOR,
            } => caret.push((to_world(*rect), None, clips.clone())),
            PaintCommand::RRect {
                rrect,
                brush: Brush::Solid(CURSOR),
            } => {
                caret.push((to_world(rrect.rect), Some(*rrect), clips.clone()));
            }
            _ => {}
        }
    }
    let [(rect, rounded, clips)] = caret.as_slice() else {
        panic!("expected exactly one opaque cursor paint, got {caret:?}");
    };
    for clip in clips.iter().flatten() {
        assert_eq!(clip.intersection(*rect), Some(*rect), "caret was clipped");
    }
    (*rect, *rounded)
}

fn check(platform: TargetPlatform, text: &str, height: Option<f32>, radius: f32) {
    let Some(style) = style() else {
        return;
    };
    let controller = TextEditingController::new();
    let focus = FocusNode::new();
    let changes = Rc::new(RefCell::new(Vec::new()));
    let apple = matches!(platform, TargetPlatform::Ios | TargetPlatform::MacOs);
    let offset = if apple { 10. } else { 0. };
    let editor = EditableText::new(controller.clone())
        .focus_node(focus.clone())
        .size(Size::new(800., 20.))
        .text_direction(TextDirection::Ltr)
        .style(style)
        .cursor_color(CURSOR)
        .cursor_width(15.)
        .cursor_height(height)
        .cursor_radius(radius)
        .on_changed({
            let changes = changes.clone();
            move |value| changes.borrow_mut().push(value.to_owned())
        })
        .selection_handles_builder(|_, _| SizedBox::shrink().into())
        .context_menu_builder(|_, menu| {
            let Some(paste) = menu
                .button_items
                .iter()
                .find(|item| item.button_type() == ContextMenuButtonType::Paste)
                .cloned()
            else {
                return SizedBox::shrink().into();
            };
            Align::new(
                Alignment::BOTTOM_RIGHT,
                Widget::from(
                    GestureDetector::new(Widget::box_(Size::new(50., 30.), Color::WHITE))
                        .on_tap(move || paste.press()),
                )
                .with_key("Paste"),
            )
            .into()
        });
    let scene = Directionality::new(
        TextDirection::Ltr,
        Column::new([
            Widget::from(SizedBox::new().height(offset)),
            Widget::from(editor).with_key("editor"),
        ]),
    );
    let mut runtime = Runtime::new(scene.into()).unwrap();
    runtime.set_text_target_platform(platform);
    runtime.set_debug_deterministic_cursor(true);
    runtime.set_clipboard_text(text);
    runtime.set_environment(RuntimeEnvironment {
        viewport: Size::new(800., 600.),
        scale_factor: 3.,
        ..RuntimeEnvironment::default()
    });
    let bounds = Constraints::tight(Size::new(800., 600.));
    let zero = Instant::now();
    let time = |ms| zero + Duration::from_millis(ms);
    let frame = |runtime: &mut Runtime, ms| runtime.run_frame_at(bounds, time(ms)).unwrap().0;
    let send = |runtime: &mut Runtime, id, kind, phase, position, ms| {
        let _ = runtime.handle_input_at(
            InputEvent::PointerWithMetadata {
                pointer: id,
                device: 3,
                kind,
                buttons: if phase == PointerPhase::Up {
                    0
                } else {
                    PRIMARY_POINTER_BUTTON
                },
                button: Some(PRIMARY_POINTER_BUTTON),
                phase,
                position,
                sample: Default::default(),
            },
            time(ms),
        );
    };
    frame(&mut runtime, 0);
    let field = runtime.tree().element_with_key(&"editor".into()).unwrap();
    let point = center(runtime.tree().element_bounds(field).unwrap());
    send(
        &mut runtime,
        1,
        PointerDeviceKind::Touch,
        PointerPhase::Down,
        point,
        16,
    );
    frame(&mut runtime, 550);
    send(
        &mut runtime,
        1,
        PointerDeviceKind::Touch,
        PointerPhase::Up,
        point,
        566,
    );
    frame(&mut runtime, 582);
    assert!(
        focus.has_primary_focus(),
        "the long press must focus the editor"
    );
    let field = runtime.focused_element().unwrap();
    let _ = runtime.show_editable_text_toolbar(field);
    frame(&mut runtime, 600);
    let button = runtime
        .tree()
        .element_with_key(&"Paste".into())
        .expect("presented Paste action");
    let point = center(runtime.tree().element_bounds(button).unwrap());
    send(
        &mut runtime,
        2,
        PointerDeviceKind::Mouse,
        PointerPhase::Down,
        point,
        616,
    );
    send(
        &mut runtime,
        2,
        PointerDeviceKind::Mouse,
        PointerPhase::Up,
        point,
        630,
    );
    let list = frame(&mut runtime, 646);

    assert_eq!(*changes.borrow(), [text]);
    assert_eq!(controller.text(), text);
    assert_eq!(controller.selection(), TextSelection::collapsed(text.len()));
    assert!(focus.has_primary_focus());
    assert_eq!(runtime.focused_element(), Some(field));
    assert!(runtime.tree().element_with_key(&"Paste".into()).is_none());

    let (rect, rounded) = painted_cursor(&list);
    let expected_height = height.unwrap_or(20.) + if apple { 2. } else { 0. };
    let expected = Rect::from_origin_size(
        Offset::new(
            text.len() as f32 * 20.,
            offset + (20. - expected_height) / 2.,
        ),
        Size::new(15., expected_height),
    );
    assert_eq!(rect, expected);
    if radius > 0. {
        let shape = rounded.expect("a nonzero radius uses a rounded rect");
        assert_eq!(shape, RRect::uniform(shape.rect, radius));
        assert!(
            !shape.contains(shape.rect.origin),
            "the corner must not be filled"
        );
        assert!(shape.contains(center(shape.rect)));
    } else {
        assert!(rounded.is_none());
    }
}

#[test]
fn android_paste_keeps_the_requested_wide_rectangular_caret() {
    check(TargetPlatform::Android, " ", None, 0.);
}

#[test]
fn android_paste_paints_the_requested_radius_on_the_wide_caret() {
    check(TargetPlatform::Android, " ", None, 3.);
}

#[test]
fn apple_paste_keeps_the_wide_caret_at_two_pixels_over_default_line_height() {
    for platform in [TargetPlatform::Ios, TargetPlatform::MacOs] {
        check(platform, "Hello world!", None, 0.);
    }
}

#[test]
fn apple_paste_centers_the_explicit_taller_caret_with_its_platform_allowance() {
    for platform in [TargetPlatform::Ios, TargetPlatform::MacOs] {
        check(platform, "Hello world!", Some(30.), 0.);
    }
}
