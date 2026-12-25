//! A native window without the title bar and border of the system. The app
//! draws its own: a [`WindowDragRegion`] moves the window, and the buttons in
//! it still take their clicks.
//!
//! Run with `cargo run -p incular-undecorated-window-example`.
use std::{cell::RefCell, rc::Rc};

use incular::material::IconButton;
use incular::prelude::*;
use ui::{Ui, icons};

#[path = "../tests/support/mod.rs"]
pub(crate) mod example_support;
#[path = "tests/simulations.rs"]
pub(crate) mod simulations;
#[path = "../ui/mod.rs"]
mod ui;

/// The window as the title bar sees it: empty until the application exists.
type Window = Rc<RefCell<Option<WindowHandle>>>;

fn main() {
    let options = WindowOptions {
        initial_logical_size: Size::new(520.0, 300.0),
        size_policy: WindowSizePolicy::Content,
        decorations: false,
        ..WindowOptions::new("Incular Undecorated Window")
    };

    // The first build runs before the application has a window to hand out.
    // The buttons only read the handle when they are pressed.
    let window = Window::default();
    let shared = window.clone();
    let app = Application::new_with_options(options, move |cx| {
        let ui = Ui::new(cx);
        let content = Column::new([
            title_bar(&ui, &shared),
            ui.divider(),
            Expanded::new(body(&ui)).into(),
        ])
        .cross_axis_alignment(CrossAxisAlignment::Stretch);
        // Without a border from the system, the edge of the window is ours.
        let framed = Container::new()
            .width(520.0)
            .height(300.0)
            .decoration(
                BoxDecoration::new()
                    .color(ui.canvas)
                    .border(Border::new(1.0, ui.colors.outline)),
            )
            .child(Padding::all(1.0, content));
        ui.app(framed)
    })
    .expect("valid undecorated-window application");
    *window.borrow_mut() = Some(
        app.window_handle(app.primary_window())
            .expect("managed desktop window is installed"),
    );

    example_support::spawn_if_requested(app.simulation(), simulations::run);
    incular::run(app).expect("native undecorated-window application");
}

fn title_bar(ui: &Ui, window: &Window) -> Widget {
    let button = |icon, tooltip: &str, press: fn(&WindowHandle)| {
        let window = window.clone();
        let button = IconButton::with_child(icons::themed(icon).size(16.0))
            .tooltip(tooltip)
            .on_click(move || {
                if let Some(window) = window.borrow().as_ref() {
                    press(window);
                }
            });
        SizedBox::new().width(36.0).height(36.0).child(button)
    };
    let bar = Row::new([
        icons::icon(icons::LAYERS, 16.0, ui.colors.primary),
        Expanded::new(ui.strong("Custom title bar")).into(),
        button(icons::MINUS, "Minimize", |window| {
            let _ = window.set_minimized(true);
        })
        .into(),
        button(icons::CLOSE, "Close", |window| {
            let _ = window.close();
        })
        .into(),
    ])
    .spacing(8.0);
    WindowDragRegion::new(
        Container::new()
            .height(44.0)
            .padding(EdgeInsets::only(16.0, 0.0, 4.0, 0.0))
            .color(ui.colors.surface)
            .child(bar),
    )
    .into()
}

fn body(ui: &Ui) -> Widget {
    let note = |icon, text: &str| {
        Row::new([
            icons::icon(icon, 18.0, ui.colors.on_surface_variant),
            Expanded::new(ui.body(text)).into(),
        ])
        .spacing(12.0)
        .into()
    };
    SingleChildScrollView::new(Padding::all(
        24.0,
        Column::new([
            Widget::from(ui.heading("Drag the title bar")),
            ui.muted("This window has no frame from the system. Everything you see is a widget.")
                .into(),
            SizedBox::new().height(8.0).into(),
            note(icons::MOVE, "The bar hands a drag to the window manager."),
            note(icons::MINUS, "Its buttons keep their own clicks."),
            note(icons::GRID, "The window takes the size of its content."),
        ])
        .main_axis_size(MainAxisSize::Min)
        .cross_axis_alignment(CrossAxisAlignment::Stretch)
        .spacing(12.0),
    ))
    .into()
}
