//! Reassembling re-runs the retained root builder of every window without a
//! signal write, which is what makes freshly patched code visible.
#![cfg(feature = "hot-reload")]

use incular_config::Constraints;
use incular_core::Size;
use incular_platform::{WindowId, WindowOptions};
use incular_runtime::{Application, BuildContext, Signal};
use incular_widgets::{Text, Widget};
use std::{cell::Cell, rc::Rc, time::Instant};

fn frame(application: &mut Application, window: WindowId) {
    application
        .run_window_frame_at(
            window,
            Constraints::tight(Size::new(120.0, 80.0)),
            Instant::now(),
        )
        .expect("frame");
}

fn counting_root(builds: &Rc<Cell<u32>>) -> impl FnMut(&mut BuildContext) -> Widget + 'static {
    let builds = builds.clone();
    move |_| {
        builds.set(builds.get() + 1);
        Text::new("root")
            .text_direction(incular_widgets::TextDirection::Ltr)
            .into()
    }
}

#[test]
fn reassemble_rebuilds_every_window_root_once() {
    let primary_builds = Rc::new(Cell::new(0));
    let secondary_builds = Rc::new(Cell::new(0));
    let mut application = Application::new(counting_root(&primary_builds)).expect("application");
    let primary = application.primary_window();
    let secondary = application
        .open_window_with(WindowOptions::default(), counting_root(&secondary_builds))
        .expect("secondary window")
        .id();
    frame(&mut application, primary);
    frame(&mut application, secondary);
    let (primary_before, secondary_before) = (primary_builds.get(), secondary_builds.get());

    // Without demand a frame does not rebuild.
    frame(&mut application, primary);
    assert_eq!(primary_builds.get(), primary_before);

    application.reassemble();
    assert!(application.frame_requested(primary));
    assert!(application.frame_requested(secondary));
    assert_eq!(
        (primary_builds.get(), secondary_builds.get()),
        (primary_before, secondary_before)
    );
    frame(&mut application, primary);
    assert!(!application.frame_requested(primary));
    assert!(application.frame_requested(secondary));
    assert_eq!(secondary_builds.get(), secondary_before);
    frame(&mut application, secondary);
    assert!(!application.frame_requested(secondary));
    assert_eq!(primary_builds.get(), primary_before + 1);
    assert_eq!(secondary_builds.get(), secondary_before + 1);

    frame(&mut application, primary);
    assert_eq!(primary_builds.get(), primary_before + 1);
}

#[test]
fn reassemble_keeps_signal_state_and_dependencies() {
    let count = Signal::new(3_u32);
    let seen = Rc::new(Cell::new(0_u32));
    let (root_count, root_seen) = (count.clone(), seen.clone());
    let mut application = Application::new(move |_| {
        root_seen.set(root_count.get());
        Text::new("root")
            .text_direction(incular_widgets::TextDirection::Ltr)
            .into()
    })
    .expect("application");
    let window = application.primary_window();
    frame(&mut application, window);

    application.reassemble();
    frame(&mut application, window);
    assert_eq!(seen.get(), 3);

    // The rebuilt root is still subscribed to the signal it read.
    count.set(4);
    frame(&mut application, window);
    assert_eq!(seen.get(), 4);
}

#[test]
fn pointer_events_wait_until_the_reassembled_root_is_drawn() {
    use incular_core::{Color, InputEvent, Offset, PointerPhase};
    use incular_platform::{PlatformEvent, WindowEvent};
    use incular_widgets::GestureDetector;
    use std::cell::RefCell;

    let generation = Rc::new(Cell::new("before"));
    let log = Rc::new(RefCell::new(Vec::new()));
    let mut application = Application::new({
        let generation = generation.clone();
        let log = log.clone();
        move |_| {
            let label = generation.get();
            let tapped = log.clone();
            GestureDetector::new(Widget::box_(Size::new(120., 80.), Color::WHITE))
                .on_tap(move || tapped.borrow_mut().push(label))
                .into()
        }
    })
    .unwrap();
    let primary = application.primary_window();
    frame(&mut application, primary);
    let tap = |application: &mut Application| {
        for phase in [PointerPhase::Down, PointerPhase::Up] {
            application.handle_window_event(WindowEvent::platform(
                primary,
                PlatformEvent::Input(InputEvent::Pointer {
                    phase,
                    position: Offset::new(40., 40.),
                }),
            ));
        }
    };

    tap(&mut application);
    assert_eq!(*log.borrow(), ["before"]);
    generation.set("after");
    application.reassemble();
    tap(&mut application);
    tap(&mut application);
    assert_eq!(
        *log.borrow(),
        ["before"],
        "old callbacks must not see queued taps"
    );

    frame(&mut application, primary);
    assert_eq!(*log.borrow(), ["before", "after", "after"]);
    tap(&mut application);
    assert_eq!(*log.borrow(), ["before", "after", "after", "after"]);
}

#[test]
fn reassemble_retries_failed_preview_without_replacing_its_descriptor() {
    use incular_config::TextDirection;
    use incular_widgets::{
        Builder, Directionality, EditableText, Row, SizedBox, TextEditingController,
        widget_previews::{Preview, PreviewGallery, PreviewGalleryEntry},
    };
    let fixed = Rc::new(Cell::new(false));
    let preview = Builder::new({
        let fixed = fixed.clone();
        let text = TextEditingController::with_text("Recovered editor");
        move |_| {
            let editor = EditableText::new(text.clone());
            if fixed.get() {
                SizedBox::new().width(200.).child(editor).into()
            } else {
                Row::new([editor]).into()
            }
        }
    });
    let gallery = Widget::from(Directionality::new(
        TextDirection::Ltr,
        PreviewGallery::new(
            [PreviewGalleryEntry::new(Preview::default(), preview)],
            "https://flutter.dev",
        ),
    ));
    let mut application = Application::new(move |_| gallery.clone()).unwrap();
    let primary = application.primary_window();
    let secondary_builds = Rc::new(Cell::new(0));
    let secondary = application
        .open_window_with(WindowOptions::default(), counting_root(&secondary_builds))
        .unwrap()
        .id();
    application.set_semantics_enabled(primary, true);

    frame(&mut application, primary);
    assert!(
        !application
            .debug_dump_semantics()
            .contains("unconstrained dimensions")
    );
    assert!(application.frame_requested(primary));
    // A different window's next frame cannot consume the preview's request.
    frame(&mut application, secondary);
    assert!(application.frame_requested(primary));
    frame(&mut application, primary);
    assert!(
        application
            .debug_dump_semantics()
            .contains("unconstrained dimensions")
    );

    fixed.set(true);
    application.reassemble();
    frame(&mut application, primary);
    let semantics = application.debug_dump_semantics();
    assert!(!semantics.contains("unconstrained dimensions"));
    assert!(semantics.contains("Recovered editor"), "{semantics}");
}

#[test]
fn two_reassemblies_leave_a_never_laid_out_overlay_builder_valid() {
    use incular_navigation::{Overlay, OverlayEntry};
    use incular_widgets::{
        Directionality, LayoutBuilder, Placeholder, SizedBox, TextDirection, UnconstrainedBox,
    };

    let layout_builds = Rc::new(Cell::new(0));
    let overlay = Overlay::new();
    let behind = OverlayEntry::new(LayoutBuilder::new({
        let layout_builds = layout_builds.clone();
        move |_, _| {
            layout_builds.set(layout_builds.get() + 1);
            Placeholder::new().into()
        }
    }));
    behind.set_maintain_state(true);
    overlay.insert(behind.clone());
    let cover = OverlayEntry::new(SizedBox::new());
    cover.set_opaque(true);
    cover.set_can_size_overlay(true);
    overlay.insert(cover.clone());

    let roots = Rc::new(Cell::new(0));
    let mut app = Application::new({
        let roots = roots.clone();
        move |_| {
            roots.set(roots.get() + 1);
            Directionality::new(TextDirection::Ltr, UnconstrainedBox::new(overlay.host())).into()
        }
    })
    .unwrap();
    let window = app.primary_window();
    let pump = |app: &mut Application| {
        app.run_window_frame_at(
            window,
            Constraints::tight(Size::new(800., 600.)),
            Instant::now(),
        )
        .unwrap();
    };
    pump(&mut app);
    assert!(behind.mounted());
    assert_eq!(layout_builds.get(), 0);
    let before = roots.get();
    for round in 1..=2 {
        app.reassemble();
        assert!(app.frame_requested(window));
        pump(&mut app);
        assert_eq!(roots.get(), before + round);
        assert!(behind.mounted());
        assert_eq!(layout_builds.get(), 0);
    }

    // Positive control: the callback was deferred, not removed from
    // the tree. Let it size the unbounded overlay once it is visible.
    behind.set_can_size_overlay(true);
    cover.try_remove().unwrap();
    cover.try_dispose().unwrap();
    pump(&mut app);
    assert!(behind.mounted());
    assert_eq!(layout_builds.get(), 1);
    behind.try_remove().unwrap();
    behind.try_dispose().unwrap();
}
