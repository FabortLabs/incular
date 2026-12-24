//! Actual wgpu pixels and text-input focus for an undecorated, empty editor.
#![cfg(all(target_os = "linux", feature = "vulkan"))]

use std::time::Duration;

use incular_config::{Constraints, RuntimeEnvironment, TargetPlatform, TextDirection};
use incular_core::{
    Color, InputEvent, Offset, PRIMARY_POINTER_BUTTON, PointerDeviceKind, PointerPhase, Rect, Size,
    time::Instant,
};
use incular_platform::TextInputCommand;
use incular_runtime::Runtime;
use incular_text::{TextEditingController, TextStyle};
use incular_wgpu::WgpuRenderer;
use incular_widgets::{
    ColoredBox, Directionality, EditableText, FocusNode, Positioned, RepaintBoundary, Stack,
    TapRegionSurface,
};

#[test]
fn clicking_the_plain_empty_editor_paints_only_the_caret_until_blur() {
    let io = tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap();
    let mut renderer = match io.block_on(WgpuRenderer::new_headless()) {
        Ok(renderer) => renderer,
        Err(err) if std::env::var_os("INCULAR_WGPU_REQUIRE_GPU").is_none() => {
            eprintln!("no wgpu adapter: {err}");
            return;
        }
        Err(err) => panic!("required wgpu adapter: {err}"),
    };
    check_focus_surface(&mut renderer, false, 19);
    check_focus_surface(&mut renderer, true, 26);
}

fn check_focus_surface(renderer: &mut WgpuRenderer, centered: bool, top: usize) {
    let focus = FocusNode::new();
    let view = Size::new(96., 64.);
    let controller = TextEditingController::new();
    let scene = |centered| {
        let editor = EditableText::new(controller.clone())
            .focus_node(focus.clone())
            .style(
                TextStyle::new()
                    .font_size(14.)
                    .line_height_multiplier(1.)
                    .color(Color::BLACK),
            )
            .cursor_width(2.)
            .cursor_height(Some(12.))
            .cursor_color(Color::rgba(255, 0, 0, 255))
            .background_cursor_color(Color::TRANSPARENT);
        let editor = if centered {
            editor.center_single_line_vertically(true)
        } else {
            editor
        };
        RepaintBoundary::new(TapRegionSurface::new(Directionality::new(
            TextDirection::Ltr,
            ColoredBox::new(
                Color::WHITE,
                Stack::new([Positioned::from_rect(
                    Rect::from_origin_size(Offset::new(16., 18.), Size::new(64., 28.)),
                    incular_widgets::Widget::from(editor).with_key("plain-editor"),
                )]),
            ),
        )))
    };
    let mut runtime = Runtime::new(scene(centered).into()).unwrap();
    runtime.set_environment(RuntimeEnvironment {
        viewport: view,
        scale_factor: 1.,
        ..RuntimeEnvironment::default()
    });
    runtime.set_text_target_platform(TargetPlatform::Linux);
    runtime.set_debug_deterministic_cursor(true);
    let now = Instant::now();
    let mut capture = |runtime: &mut Runtime, millis: u64| -> Vec<(usize, usize)> {
        runtime
            .run_frame_at(
                Constraints::tight(view),
                now + Duration::from_millis(millis),
            )
            .unwrap();
        let root = runtime.tree().root().unwrap();
        let scene = runtime
            .tree_mut()
            .record_repaint_boundary_for_image(root, 1.)
            .unwrap();
        let pixels = renderer.capture_layer_image(&scene).unwrap();
        assert_eq!((pixels.width, pixels.height), (96, 64));
        let mut red = Vec::new();
        for (i, rgba) in pixels.rgba8.as_chunks::<4>().0.iter().enumerate() {
            let (x, y) = (i % 96, i / 96);
            if *rgba == [255, 0, 0, 255] {
                red.push((x, y));
            } else {
                assert_eq!(*rgba, [255; 4], "unexpected ink at ({x}, {y})");
            }
        }
        red
    };
    let click = |runtime: &mut Runtime, position, millis: u64| {
        for (phase, delay, buttons) in [
            (PointerPhase::Down, 0, PRIMARY_POINTER_BUTTON),
            (PointerPhase::Up, 1, 0),
        ] {
            let _ = runtime.handle_input_at(
                InputEvent::PointerWithMetadata {
                    pointer: 1,
                    device: 1,
                    kind: PointerDeviceKind::Mouse,
                    buttons,
                    button: Some(PRIMARY_POINTER_BUTTON),
                    sample: Default::default(),
                    phase,
                    position,
                },
                now + Duration::from_millis(millis + delay),
            );
        }
    };
    assert!(capture(&mut runtime, 0).is_empty());
    assert!(!focus.has_focus());
    assert!(runtime.take_text_input_commands().is_empty());

    click(&mut runtime, Offset::new(48., 32.), 10);
    let caret = capture(&mut runtime, 12);
    assert!(focus.has_focus());
    let commands = runtime.take_text_input_commands();
    assert!(
        commands
            .iter()
            .any(|command| matches!(command, TextInputCommand::SetClient { .. }))
    );
    let last_cursor = commands.iter().rev().find_map(|command| match command {
        TextInputCommand::SetCaretRect { rect, .. } => Some(*rect),
        TextInputCommand::SetClient { caret_rect, .. } => Some(*caret_rect),
        _ => None,
    });
    assert_eq!(
        last_cursor,
        Some(Rect::from_origin_size(
            Offset::new(16., top as f32),
            Size::new(2., 12.)
        )),
        "host caret geometry must agree with paint"
    );
    let expected = (top..top + 12)
        .flat_map(|y| [(16, y), (17, y)])
        .collect::<Vec<_>>();
    assert_eq!(caret, expected);

    let key = "plain-editor".into();
    let element = runtime.tree().element_with_key(&key);
    assert!(element.is_some());
    let root = runtime.tree().root().unwrap();
    runtime
        .schedule_update(root, scene(!centered).into())
        .unwrap();
    let moved_top = if centered { 19 } else { 26 };
    let moved = capture(&mut runtime, 20);
    assert_eq!(runtime.tree().element_with_key(&key), element);
    assert!(focus.has_focus());
    assert_eq!(
        moved,
        (moved_top..moved_top + 12)
            .flat_map(|y| [(16, y), (17, y)])
            .collect::<Vec<_>>(),
    );
    let commands = runtime.take_text_input_commands();
    assert!(!commands.iter().any(|command| {
        matches!(
            command,
            TextInputCommand::Clear { .. } | TextInputCommand::SetClient { .. }
        )
    }));
    assert!(commands.iter().any(|command| {
        matches!(command, TextInputCommand::SetCaretRect { rect, .. } if *rect ==
            Rect::from_origin_size(Offset::new(16., moved_top as f32), Size::new(2., 12.)))
    }));

    click(&mut runtime, Offset::new(6., 6.), 30);
    assert!(capture(&mut runtime, 32).is_empty());
    assert!(!focus.has_focus());
    assert!(
        runtime
            .take_text_input_commands()
            .iter()
            .any(|command| { matches!(command, TextInputCommand::Clear { .. }) })
    );
}
