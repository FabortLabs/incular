use std::{cell::RefCell, fs, path::PathBuf, rc::Rc};

use incular_config::Constraints;
use incular_core::Size;
use incular_widgets::{
    Widget,
    internal::{FramePhase, WidgetTree},
};

fn recursive_builder() -> Widget {
    type Builder = Rc<dyn Fn(Constraints) -> Widget>;

    let slot: Rc<RefCell<Option<Builder>>> = Rc::new(RefCell::new(None));
    let slot_for_builder = Rc::clone(&slot);
    let builder: Builder = Rc::new(move |_| {
        let next = slot_for_builder
            .borrow()
            .as_ref()
            .expect("recursive builder installed")
            .clone();
        incular_widgets::LayoutBuilder::new(move |_, constraints| next(constraints)).into()
    });
    *slot.borrow_mut() = Some(Rc::clone(&builder));

    incular_widgets::LayoutBuilder::new(move |_, constraints| builder(constraints)).into()
}

fn report_directory(test_name: &str) -> PathBuf {
    std::env::temp_dir().join(format!("incular-{test_name}-{}", std::process::id()))
}

#[test]
fn recursive_layout_is_reported_before_stack_exhaustion() {
    let directory = report_directory("recursion");
    let mut tree = WidgetTree::new();
    tree.set_recursion_limit(16);
    tree.set_recursion_report_directory(&directory);
    tree.set_diagnostic_trigger("test recursive layout");
    tree.mount(recursive_builder())
        .expect("mount recursive builder");

    let panic = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        tree.layout(Constraints::tight(Size::new(100., 100.)))
            .expect("layout");
    }));

    assert!(panic.is_err());
    let report = tree.last_recursion_report().expect("recursion report");
    assert_eq!(report.phase, FramePhase::Build);
    assert!(!report.reentered);
    assert_eq!(report.trigger.as_deref(), Some("test recursive layout"));
    assert!(report.reason.contains("exceeded the configured limit"));
    assert!(!report.widget_path.is_empty());
    assert!(report.log_path.as_ref().is_some_and(|path| path.exists()));

    let _ = fs::remove_dir_all(directory);
}

#[test]
fn recursion_report_display_includes_public_diagnostics() {
    let directory = report_directory("recursion-display");
    let mut tree = WidgetTree::new();
    tree.set_recursion_limit(16);
    tree.set_recursion_report_directory(&directory);
    tree.set_diagnostic_trigger("open recursive fixture");
    tree.mount(recursive_builder())
        .expect("mount recursive builder");

    let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        tree.layout(Constraints::tight(Size::new(80., 80.)))
            .expect("layout");
    }));

    let report = tree.last_recursion_report().expect("recursion report");
    let rendered = report.to_string();
    assert!(rendered.contains("Build"));
    assert!(rendered.contains("open recursive fixture"));
    assert!(rendered.contains("configured limit"));

    let _ = fs::remove_dir_all(directory);
}

#[test]
fn deferred_input_reports_preserve_labels_without_user_text() {
    use incular_core::{
        Code, ImeEvent, InputEvent, KeyboardEvent, KeyboardKey, Offset, PointerPhase,
        input::{PointerDeviceKind, PointerPanZoomEvent, PointerPanZoomPhase, TrackpadGesture},
    };

    let directory = report_directory("input-summary");
    let builder = recursive_builder();
    let check = |prefix, event: InputEvent, expected| {
        let mut tree = WidgetTree::new();
        tree.set_recursion_limit(16);
        tree.set_recursion_report_directory(&directory);
        tree.set_diagnostic_trigger("previous input");
        tree.set_diagnostic_input_trigger(prefix, &event);
        drop(event);
        tree.mount(builder.clone()).unwrap();
        let failure = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            tree.layout(Constraints::tight(Size::new(100., 100.)))
                .unwrap();
        }));
        assert!(failure.is_err());
        let report = tree.last_recursion_report().unwrap();
        assert_eq!(report.trigger.as_deref(), Some(expected));
    };

    // Count Unicode scalar values, not grapheme clusters, bytes or UTF-16 units.
    let text = "a\u{301}測🙂";
    check(None, InputEvent::Text(text.into()), "text_input(chars=4)");
    check(
        Some("simulation::"),
        InputEvent::Ime(ImeEvent::Preedit {
            text: text.into(),
            selection: Some((0, text.len())),
        }),
        "simulation::ime_preedit(chars=4)",
    );
    check(
        None,
        InputEvent::Ime(ImeEvent::Commit("".into())),
        "ime_commit(chars=0)",
    );
    check(None, InputEvent::Ime(ImeEvent::End), "ime_end");
    check(
        None,
        InputEvent::Ime(ImeEvent::ReadOnlySelection {
            client: 1,
            base: 2,
            extent: 3,
        }),
        "ime_read_only_selection",
    );
    check(
        None,
        InputEvent::Key(KeyboardEvent::key_down(
            KeyboardKey::Character("é".into()),
            Code::KeyE,
        )),
        "key(Down, KeyE)",
    );

    let position = Offset::new(1.25, -3.5);
    let phase = PointerPhase::Move;
    check(
        None,
        InputEvent::Pointer { phase, position },
        "pointer(Move, 1.2, -3.5)",
    );
    check(
        None,
        InputEvent::PointerWithId {
            pointer: 4,
            phase,
            position,
        },
        "pointer(4, Move, 1.2, -3.5)",
    );
    check(
        Some("synthesized"),
        InputEvent::PointerWithMetadata {
            pointer: 4,
            device: 6,
            kind: PointerDeviceKind::Touch,
            buttons: 1,
            button: Some(1),
            sample: Default::default(),
            phase: PointerPhase::Down,
            position,
        },
        "synthesizedpointer(4, device=6, Touch, buttons=0x1, changed=Some(1), Down, 1.2, -3.5)",
    );
    check(
        None,
        InputEvent::PointerPanZoom(PointerPanZoomEvent {
            pointer: 4,
            device: 6,
            position,
            phase: PointerPanZoomPhase::Start,
            time: incular_core::time::Instant::now(),
            synthesized: false,
        }),
        "pointer_pan_zoom(4, device=6, Start, 1.2, -3.5)",
    );
    check(
        None,
        InputEvent::TrackpadGesture(TrackpadGesture::SmartMagnify { device: 6 }),
        "trackpad(device=6, kind=SmartMagnify, phase=None)",
    );
    check(
        None,
        InputEvent::ScrollAt {
            position: Offset::ZERO,
            delta: position,
        },
        "scroll(1.2, -3.5)",
    );
    check(
        None,
        InputEvent::WindowResized {
            size: Size::new(640., 480.),
            scale_factor: 1.25,
        },
        "window_resize(640.0x480.0, scale=1.25)",
    );
    let _ = fs::remove_dir_all(directory);
}

/// Painting a retained repaint boundary needs no separate compositing-bits
/// pass first: compositor updates afterwards leave the same picture.
#[test]
fn a_retained_boundary_paints_without_an_external_compositing_bits_step() {
    let mut tree = WidgetTree::new();
    tree.mount(
        incular_widgets::RepaintBoundary::new(Widget::box_(
            incular_core::Size::new(80., 60.),
            incular_core::Color::WHITE,
        ))
        .into(),
    )
    .unwrap();
    tree.layout(Constraints::tight(incular_core::Size::new(80., 60.)))
        .unwrap();
    let before = tree.try_paint().unwrap();
    assert!(before.expanded().commands().iter().any(|command| matches!(
        command,
        incular_rendering::PaintCommand::Rect { rect, color, .. }
            if *color == incular_core::Color::WHITE
                && rect.size == incular_core::Size::new(80., 60.)
    )));
    tree.update_compositor(incular_core::time::Instant::now())
        .unwrap();
    let after = tree.try_paint().unwrap();
    assert_eq!(before.expanded().commands(), after.expanded().commands());
}
