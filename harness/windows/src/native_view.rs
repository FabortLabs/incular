//! A native view inside an Incular window. Only macOS embeds views on the
//! desktop.

use super::{CONTENT, Step, Windows, ensure, near, step};
use incular::macos::native_views::register_view_factory;
use incular::prelude::*;
use incular::widgets::AppKitView;
use objc2::{MainThreadMarker, MainThreadOnly, rc::Retained};
use objc2_app_kit::{NSResponder, NSTextField, NSView, NSWindow};
use objc2_foundation::{NSPoint, NSRect, NSSize, NSString};
use std::cell::RefCell;

const PLACE: Rect = Rect {
    origin: Offset { x: 20.0, y: 10.0 },
    size: Size {
        width: 120.0,
        height: 30.0,
    },
};

thread_local! {
    static FIELD: RefCell<Option<Retained<NSTextField>>> = const { RefCell::new(None) };
}

fn field() -> Result<Retained<NSTextField>, String> {
    FIELD
        .with_borrow(Clone::clone)
        .ok_or_else(|| "the factory was not called".to_owned())
}

fn window(field: &NSTextField) -> Result<Retained<NSWindow>, String> {
    field
        .window()
        .ok_or_else(|| "the view is in no window".to_owned())
}

/// The view a click hits, at a place counted from the top of the content.
fn hit(window: &NSWindow, x: f64, y: f64) -> Option<Retained<NSView>> {
    let content = window.contentView()?;
    let point = NSPoint::new(x, content.bounds().size.height - y);
    // SAFETY: the superview is retained by the window.
    let frame = unsafe { content.superview() }?;
    content.hitTest(frame.convertPoint_fromView(point, None))
}

fn open(windows: &mut Windows) {
    let mtm = MainThreadMarker::new().expect("steps run on the main thread");
    register_view_factory("harness field", move |_| {
        let frame = NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(0.0, 0.0));
        let field = NSTextField::initWithFrame(NSTextField::alloc(mtm), frame);
        field.setStringValue(&NSString::from_str("native"));
        FIELD.set(Some(field.clone()));
        Retained::into_super(Retained::into_super(field))
    });
    let view = SizedBox::from_size(PLACE.size).child(AppKitView::new("harness field"));
    let page = Container::new()
        .background(Color::rgba(90, 120, 200, 255))
        .padding(EdgeInsets::only(PLACE.origin.x, PLACE.origin.y, 0.0, 0.0))
        .child(Align::new(Alignment::TOP_LEFT, view));
    let window = windows
        .opener
        .open_window(
            WindowOptions {
                initial_logical_size: CONTENT,
                ..WindowOptions::new("Native view")
            },
            Directionality::new(TextDirection::Ltr, page).into(),
        )
        .expect("the window options are valid");
    let (id, closed) = (window.id(), windows.closed.clone());
    windows.opener.set_window_delegate(
        id,
        WindowDelegate::new().on_destroyed(move || closed.borrow_mut().push(id)),
    );
    windows.other = Some(window);
}

pub(super) fn steps() -> Vec<Step> {
    vec![
        step("a native view opens in its place", open, |_| {
            let field = field()?;
            let window = window(&field)?;
            let content = window.contentView().ok_or("the window has no content")?;
            let frame = field.convertRect_toView(field.bounds(), None);
            let top = content.bounds().size.height - frame.origin.y - frame.size.height;
            near(
                "the view's corner",
                [frame.origin.x as f32, top as f32],
                [PLACE.origin.x, PLACE.origin.y],
                0.5,
            )?;
            near(
                "the view's size",
                [frame.size.width as f32, frame.size.height as f32],
                [PLACE.size.width, PLACE.size.height],
                0.5,
            )?;
            ensure(!field.isHiddenOrHasHiddenAncestor(), "the view is hidden")
        }),
        step(
            "a native view gets the clicks on it and no others",
            |_| {},
            |_| {
                let field = field()?;
                let window = window(&field)?;
                let on_it = hit(&window, 60.0, 25.0);
                ensure(
                    on_it.is_some_and(|hit| hit.isDescendantOf(&field)),
                    "a click on the view goes elsewhere",
                )?;
                let beside = hit(&window, 200.0, 90.0);
                ensure(
                    beside.is_some_and(|hit| {
                        window
                            .contentView()
                            .is_some_and(|content| std::ptr::eq(&*hit, &*content))
                    }),
                    "a click beside the view does not reach Incular",
                )
            },
        ),
        step(
            "a native view takes the keyboard",
            |_| {
                if let Ok(field) = field() {
                    let responder: &NSResponder = &field;
                    let _ = window(&field)
                        .is_ok_and(|window| window.makeFirstResponder(Some(responder)));
                }
            },
            |_| {
                let field = field()?;
                ensure(field.currentEditor().is_some(), "the field is not edited")?;
                // Shown with the run in CI: nothing else tells whether the
                // view is above what Incular draws.
                let window = format!("-l{}", window(&field)?.windowNumber());
                let _ = std::process::Command::new("screencapture")
                    .args(["-x", &window, "target/native-view.png"])
                    .status();
                Ok(())
            },
        ),
        step(
            "a native view goes with its window",
            |w| {
                if let Some(window) = &w.other {
                    let _ = window.close();
                }
            },
            |w| {
                ensure(w.is_closed(&w.other), "the window is open")?;
                let field = field()?;
                ensure(window(&field).is_err(), "the view is still shown")
            },
        ),
    ]
}
