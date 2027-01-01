//! Dialogs and sheets over a page: they cover the window, take the keyboard
//! and close one at a time.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::Instant;

use incular::material_prelude::*;
use incular::testing::{Simulation as AppSimulation, SimulationError};
use incular::widgets::{TransientDismissPolicy, TransientPresentation};

const WINDOW: Size = Size {
    width: 800.,
    height: 600.,
};

struct App(Application);

impl App {
    fn new(page: impl Fn() -> Widget + 'static) -> Self {
        let mut app =
            Self(Application::new(move |_cx| MaterialApp::new(page()).into()).expect("app"));
        app.frame();
        app
    }

    fn frame(&mut self) {
        let window = self.0.primary_window();
        self.0
            .run_window_frame_at(window, Constraints::tight(WINDOW), Instant::now())
            .expect("frame");
    }

    /// Runs `input` on another thread, because simulated input waits for the
    /// app, and then lays out what it changed.
    fn drive(
        &mut self,
        input: impl FnOnce(AppSimulation) -> Result<(), SimulationError> + Send + 'static,
    ) {
        let simulation = self.0.simulation();
        let input = std::thread::spawn(move || input(simulation));
        while !input.is_finished() {
            self.0.process_simulation_requests();
        }
        input.join().unwrap().unwrap();
        self.frame();
        self.frame();
    }

    fn click(&mut self, label: &'static str) {
        self.drive(move |app| app.click(label));
    }

    fn click_corner(&mut self) {
        self.drive(|app| app.click_at(Offset::new(2., 2.)));
    }

    fn press(&mut self, code: Code) {
        self.drive(move |app| app.press(code));
    }

    fn back(&mut self) -> bool {
        let window = self.0.primary_window();
        let handled = self.0.handle_window_back_button(window);
        self.frame();
        handled
    }
}

/// A page that is one button over the whole window, and how often it was
/// pressed.
fn button_page(presses: &Rc<Cell<u32>>) -> Widget {
    let presses = presses.clone();
    SizedBox::expand()
        .child(FilledButton::new("Page").on_pressed(move || presses.set(presses.get() + 1)))
        .into()
}

#[test]
fn a_modal_covers_the_window_and_its_barrier_closes_it() {
    let asking = Signal::new(true);
    let dialog = show_dialog(Dialog::new("Handle"));
    dialog.open();
    let sheet = show_modal_bottom_sheet(|| "Sheet".into());
    type Present = Box<dyn Fn(Widget) -> Widget>;
    let kinds: [(Present, Box<dyn Fn() -> bool>); 3] = [
        (
            Box::new({
                let asking = asking.clone();
                move |page| asking.dialog(page, || AlertDialog::new().title("Signal"))
            }),
            Box::new(move || asking.get_untracked()),
        ),
        (
            Box::new({
                let dialog = dialog.clone();
                move |page| dialog.present(page)
            }),
            Box::new(move || dialog.is_open()),
        ),
        (
            Box::new({
                let sheet = sheet.clone();
                move |page| sheet.present(page)
            }),
            Box::new(move || sheet.is_open()),
        ),
    ];
    for (index, (present, is_open)) in kinds.into_iter().enumerate() {
        let presses = Rc::new(Cell::new(0));
        let mut app = App::new({
            let presses = presses.clone();
            move || present(button_page(&presses))
        });
        let window = app.0.primary_window();
        let surfaces = app.0.transient_surfaces(window);
        assert_eq!(surfaces.len(), 1);
        assert_eq!(surfaces[0].presentation, TransientPresentation::Overlay);
        assert_eq!(
            surfaces[0].content_rect,
            Rect::from_origin_size(Offset::ZERO, WINDOW),
            "modal {index}"
        );

        app.click_corner();
        assert_eq!((is_open(), presses.get()), (false, 0), "modal {index}");
        app.click_corner();
        assert_eq!(presses.get(), 1, "the page is back, modal {index}");
    }
}

#[test]
fn a_dialog_takes_the_keyboard_and_gives_it_back() {
    let asking = Signal::new(false);
    let opened = Rc::new(Cell::new(0));
    let confirmed = Rc::new(Cell::new(0));
    let mut app = App::new({
        let (asking, opened, confirmed) = (asking.clone(), opened.clone(), confirmed.clone());
        move || {
            let (open, opened) = (asking.set_to(true), opened.clone());
            let page = Column::new(widgets![
                FilledButton::new("Open").on_pressed(move || {
                    opened.set(opened.get() + 1);
                    open();
                }),
                FilledButton::new("Other").on_pressed(|| {}),
            ]);
            let (close, confirmed) = (asking.set_to(false), confirmed.clone());
            asking.dialog(page, move || {
                let (close, confirmed) = (close.clone(), confirmed.clone());
                AlertDialog::new()
                    .title("Sure?")
                    .action(TextButton::new("Yes").on_pressed(move || {
                        confirmed.set(confirmed.get() + 1);
                        close();
                    }))
            })
        }
    });

    app.press(Code::Tab);
    app.press(Code::Enter);
    assert_eq!((opened.get(), asking.get_untracked()), (1, true));
    app.press(Code::Enter);
    assert_eq!(opened.get(), 1, "Enter no longer reaches the page");
    app.press(Code::Tab);
    app.press(Code::Tab);
    app.press(Code::Enter);
    assert_eq!((opened.get(), confirmed.get()), (1, 1), "Tab stays inside");
    assert!(!asking.get_untracked());
    app.press(Code::Enter);
    assert_eq!(opened.get(), 2, "the button that opened it has the focus");
}

#[test]
fn typing_does_not_reach_the_field_behind_a_dialog() {
    let asking = Signal::new(false);
    let text = TextEditingController::new();
    let mut app = App::new({
        let (asking, text) = (asking.clone(), text.clone());
        move || {
            let field = TextField::new(text.clone()).autofocus(true);
            asking.dialog(Scaffold::new(field), || AlertDialog::new().title("Wait"))
        }
    });
    app.drive(|app| app.type_text("a"));
    asking.set(true);
    app.frame();
    app.frame();
    // Nothing takes the text, which the simulation may report as an error.
    app.drive(|app| {
        let _ = app.type_text("b");
        Ok(())
    });
    assert_eq!(text.text(), "a");
    asking.set(false);
    app.frame();
    app.frame();
    app.drive(|app| app.type_text("c"));
    assert_eq!(text.text(), "ac");
}

/// Two dialogs over one page, declared in either order.
fn two_dialogs(edit: &Signal<bool>, confirm: &Signal<bool>, edit_is_outside: bool) -> App {
    let (edit, confirm) = (edit.clone(), confirm.clone());
    App::new(move || {
        let ask = confirm.set_to(true);
        let edits = move || {
            AlertDialog::new()
                .title("Edit")
                .action(TextButton::new("Discard").on_pressed(ask.clone()))
        };
        let confirms = || AlertDialog::new().title("Discard?");
        if edit_is_outside {
            edit.dialog(confirm.dialog("page", confirms), edits)
        } else {
            confirm.dialog(edit.dialog("page", edits), confirms)
        }
    })
}

#[test]
fn escape_back_and_the_barrier_close_the_last_opened_dialog_only() {
    for edit_is_outside in [false, true] {
        let close: [fn(&mut App); 3] = [
            |app| app.press(Code::Escape),
            |app| assert!(app.back()),
            |app| app.click_corner(),
        ];
        for (index, close) in close.into_iter().enumerate() {
            let (edit, confirm) = (Signal::new(true), Signal::new(false));
            let mut app = two_dialogs(&edit, &confirm, edit_is_outside);
            app.click("Discard");
            let open = || (edit.get_untracked(), confirm.get_untracked());
            let case = (edit_is_outside, index);
            assert_eq!(open(), (true, true), "{case:?}");
            close(&mut app);
            assert_eq!(open(), (true, false), "{case:?}");
            close(&mut app);
            assert_eq!(open(), (false, false), "{case:?}");
        }
    }
}

#[test]
fn escape_closes_a_menu_before_the_dialog_it_is_in() {
    let editing = Signal::new(true);
    let canceled = Rc::new(Cell::new(0));
    let menu = MenuController::new();
    let mut app = App::new({
        let (editing, canceled, menu) = (editing.clone(), canceled.clone(), menu.clone());
        move || {
            let (canceled, menu) = (canceled.clone(), menu.clone());
            editing.dialog("page", move || {
                let canceled = canceled.clone();
                AlertDialog::new().title("Edit").content(
                    PopupMenuButton::from_items([PopupMenuItem::label("Copy").value(1)])
                        .child("More")
                        .controller(menu.clone())
                        .on_canceled(move || canceled.set(canceled.get() + 1)),
                )
            })
        }
    });
    // Not with the mouse: the button's tooltip would take the first Escape.
    menu.open();
    app.frame();
    app.frame();
    app.press(Code::Escape);
    assert_eq!((canceled.get(), editing.get_untracked()), (1, true));
    app.press(Code::Escape);
    assert_eq!((canceled.get(), editing.get_untracked()), (1, false));
}

/// A popup that fills the window, stays open when the focus moves and counts
/// the presses on it.
fn window_popup(presses: &Rc<Cell<u32>>, open: &Signal<bool>) -> Widget {
    let close = open.set_to(false);
    OverlayPortal::new("anchor")
        .show(open.get())
        .presentation(TransientPresentation::Overlay)
        .dismiss_policy(TransientDismissPolicy {
            focus_loss: false,
            ..TransientDismissPolicy::interactive()
        })
        .overlay_child(Positioned::fill(button_page(presses)))
        .on_dismiss(move |_| close())
        .into()
}

#[test]
fn a_dialog_is_above_a_popup_open_in_its_page() {
    let asking = Signal::new(true);
    let (presses, menu) = (Rc::new(Cell::new(0)), Signal::new(true));
    let deleted = Rc::new(Cell::new(0));
    let mut app = App::new({
        let (asking, presses, menu) = (asking.clone(), presses.clone(), menu.clone());
        let deleted = deleted.clone();
        move || {
            let deleted = deleted.clone();
            asking.dialog(window_popup(&presses, &menu), move || {
                let deleted = deleted.clone();
                AlertDialog::new()
                    .title("Delete?")
                    .action(TextButton::new("Delete").on_pressed(move || {
                        deleted.set(deleted.get() + 1);
                    }))
            })
        }
    });
    app.click("Delete");
    assert_eq!((deleted.get(), presses.get()), (1, 0));
    app.press(Code::Escape);
    assert_eq!(
        (asking.get_untracked(), menu.get_untracked()),
        (false, true)
    );
    app.press(Code::Escape);
    assert!(!menu.get_untracked());
}

#[test]
fn a_popup_in_a_dialog_is_below_a_dialog_opened_later() {
    // The slots that a large page frees are reused in falling order.
    let loading = Signal::new(true);
    let (edit, confirm) = (Signal::new(false), Signal::new(false));
    let (presses, menu) = (Rc::new(Cell::new(0)), Signal::new(true));
    let mut app = App::new({
        let (loading, edit, confirm) = (loading.clone(), edit.clone(), confirm.clone());
        let (presses, menu) = (presses.clone(), menu.clone());
        move || {
            if loading.get() {
                return Column::new((0..200).map(|row| Text::new(row.to_string()))).into();
            }
            let (presses, menu) = (presses.clone(), menu.clone());
            let page = confirm.dialog("page", || AlertDialog::new().title("Discard?"));
            edit.dialog(page, move || {
                AlertDialog::new().content(window_popup(&presses, &menu))
            })
        }
    });
    loading.set(false);
    app.frame();
    edit.set(true);
    app.frame();
    app.frame();
    confirm.set(true);
    app.frame();
    app.frame();
    let open = || {
        (
            edit.get_untracked(),
            menu.get_untracked(),
            confirm.get_untracked(),
        )
    };
    assert_eq!(open(), (true, true, true));
    app.press(Code::Escape);
    assert_eq!(open(), (true, true, false));
    app.press(Code::Escape);
    assert_eq!(open(), (true, false, false));
    app.press(Code::Escape);
    assert_eq!(open(), (false, false, false));
}

#[test]
fn a_dialog_that_must_be_answered_keeps_escape_from_the_one_below() {
    let editing = Signal::new(true);
    let locked = show_dialog(Dialog::new("Answer")).barrier_dismissible(false);
    let mut app = App::new({
        let (editing, locked) = (editing.clone(), locked.clone());
        move || {
            let locked = locked.clone();
            editing.dialog("page", move || {
                locked.present(AlertDialog::new().title("Edit"))
            })
        }
    });
    locked.open();
    app.frame();
    app.frame();
    app.press(Code::Escape);
    app.click_corner();
    assert!(locked.is_open() && editing.get_untracked());
    assert!(app.back(), "Back closes it, as in Flutter");
    assert!(!locked.is_open() && editing.get_untracked());
}

#[test]
fn local_state_in_a_dialog_outlives_its_rebuilds() {
    let editing = Signal::new(true);
    let title = Signal::new("One");
    let made = Rc::new(RefCell::new(Vec::<TextEditingController>::new()));
    let mut app = App::new({
        let (editing, title, made) = (editing.clone(), title.clone(), made.clone());
        move || {
            let (title, made) = (title.clone(), made.clone());
            editing.dialog("page", move || {
                let made = made.clone();
                AlertDialog::new().title(title.get()).content(local(
                    move || {
                        let text = TextEditingController::new();
                        made.borrow_mut().push(text.clone());
                        text
                    },
                    |text, _cx| TextField::new(text.clone()).autofocus(true),
                ))
            })
        }
    });
    app.drive(|app| app.type_text("a"));
    title.set("Two");
    app.frame();
    app.drive(|app| app.type_text("b"));
    let made = made.borrow();
    assert_eq!(made.len(), 1);
    assert_eq!(made[0].text(), "ab");
}
