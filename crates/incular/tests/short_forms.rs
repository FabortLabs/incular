//! The short forms that keep application code small: `widgets!`, `local`,
//! the widgets and callbacks of a `Signal`, and strings as widgets.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::Instant;

use incular::material_prelude::*;
use incular::testing::{Simulation as AppSimulation, SimulationError};

/// Runs `input` on another thread, because simulated input waits for the app.
fn drive(
    app: &mut Application,
    input: impl FnOnce(AppSimulation) -> Result<(), SimulationError> + Send + 'static,
) {
    let simulation = app.simulation();
    let input = std::thread::spawn(move || input(simulation));
    while !input.is_finished() {
        app.process_simulation_requests();
    }
    input.join().unwrap().unwrap();
}

fn frame(app: &mut Application) {
    let window = app.primary_window();
    let size = Constraints::tight(Size::new(800., 600.));
    app.run_window_frame_at(window, size, Instant::now())
        .expect("frame");
}

#[test]
fn a_widget_list_mixes_types_and_spreads_iterables() {
    let owned = String::from("owned");
    let list = widgets![
        Text::new("text"),
        "string",
        &owned,
        SizedBox::shrink(),
        ..["a", "b"],
        ..Some(Text::new("some")),
        ..None::<Text>,
        ..(0..2).map(|index| index.to_string()),
        ..false.then(Divider::new),
    ];
    assert_eq!(list.len(), 9);
    assert!(widgets![].is_empty());
}

#[test]
fn a_string_is_the_text_it_says() {
    assert_eq!(Widget::from("Privacy"), Text::new("Privacy").into());
    assert_eq!(
        Widget::from("Privacy".to_owned()),
        Text::new("Privacy").into()
    );
}

#[test]
fn a_color_reads_as_on_the_web() {
    assert_eq!(Color::hex(0x2B62E3), Color::rgba(43, 98, 227, 255));
    assert_eq!(Color::rgb(43, 98, 227), Color::hex(0x2B62E3));
}

#[test]
#[should_panic(expected = "0xRRGGBB")]
fn a_color_with_an_alpha_byte_is_refused() {
    let _ = Color::hex(0xFF2B_62E3);
}

#[test]
fn text_setters_equal_a_text_style() {
    let short = Text::new("x").font_size(20.0).bold().color(Color::BLACK);
    let long = Text::new("x").style(TextStyle::new().font_size(20.0).bold().color(Color::BLACK));
    assert_eq!(Widget::from(short), long.into());
}

#[test]
fn local_state_outlives_rebuilds_and_ends_with_its_widget() {
    let made = Rc::new(Cell::new(0));
    let kept = Rc::new(RefCell::new(None::<Signal<i32>>));
    let shown = Signal::new(true);
    let label = Signal::new("first");
    let mut app = Application::new({
        let (made, kept) = (made.clone(), kept.clone());
        let (shown, label) = (shown.clone(), label.clone());
        move |_cx| {
            let (made, kept) = (made.clone(), kept.clone());
            let title = label.get();
            let counter = shown.get().then(|| {
                local(
                    move || {
                        made.set(made.get() + 1);
                        Signal::new(0)
                    },
                    move |count, _cx| {
                        *kept.borrow_mut() = Some(count.clone());
                        Column::new(widgets![
                            title,
                            count.watch(|n| Text::new(format!("Count: {n}"))),
                            FilledButton::new("Add").on_pressed(count.update_with(|n| *n += 1)),
                            FilledButton::new("Reset").on_pressed(count.set_to(0)),
                        ])
                    },
                )
            });
            MaterialApp::new(Column::new(widgets![..counter])).into()
        }
    })
    .unwrap();
    let count = |kept: &RefCell<Option<Signal<i32>>>| {
        kept.borrow().as_ref().expect("built").get_untracked()
    };

    drive(&mut app, |app| {
        app.click("Add")?;
        app.click("Add")
    });
    assert_eq!(count(&kept), 2);
    label.set("second");
    drive(&mut app, |app| app.click("Add"));
    assert_eq!(
        (made.get(), count(&kept)),
        (1, 3),
        "a rebuild keeps the state"
    );
    drive(&mut app, |app| app.click("Reset"));
    assert_eq!(count(&kept), 0);

    shown.set(false);
    frame(&mut app);
    shown.set(true);
    drive(&mut app, |app| app.click("Add"));
    assert_eq!(
        (made.get(), count(&kept)),
        (2, 1),
        "a new mount starts over"
    );
}

#[test]
fn watch_rebuilds_only_its_own_part() {
    let count = Signal::new(0);
    let (outer, inner) = (Rc::new(Cell::new(0)), Rc::new(Cell::new(0)));
    let mut app = Application::new({
        let (count, outer, inner) = (count.clone(), outer.clone(), inner.clone());
        move |_cx| {
            outer.set(outer.get() + 1);
            let inner = inner.clone();
            let shown = count.watch(move |n| {
                inner.set(inner.get() + 1);
                n.to_string()
            });
            Directionality::new(TextDirection::Ltr, shown).into()
        }
    })
    .unwrap();
    frame(&mut app);
    let before = (outer.get(), inner.get());
    count.set(1);
    frame(&mut app);
    assert_eq!((outer.get(), inner.get()), (before.0, before.1 + 1));
}

#[test]
fn setter_takes_the_value_of_a_control() {
    let on = Signal::new(false);
    let mut app = Application::new({
        let on = on.clone();
        move |_cx| {
            MaterialApp::new(Scaffold::new(
                SwitchListTile::new(on.get(), "Sounds").on_changed(on.setter()),
            ))
            .into()
        }
    })
    .unwrap();
    drive(&mut app, |app| app.click("Sounds"));
    assert!(on.get_untracked());
}

#[test]
fn a_dialog_opens_over_its_page_and_closes() {
    let asking = Signal::new(false);
    let deleted = Signal::new(false);
    let mut app = Application::new({
        let (asking, deleted) = (asking.clone(), deleted.clone());
        move |_cx| {
            let page = Scaffold::new(FilledButton::new("Open").on_pressed(asking.set_to(true)));
            let (asking_now, deleted) = (asking.clone(), deleted.clone());
            MaterialApp::new(asking.dialog(page, move || {
                let (close, delete) = (asking_now.set_to(false), deleted.set_to(true));
                AlertDialog::new()
                    .title("Delete it?")
                    .action(TextButton::new("Delete").on_pressed(move || {
                        delete();
                        close();
                    }))
            }))
            .into()
        }
    })
    .unwrap();

    drive(&mut app, |app| app.click("Open"));
    assert!(asking.get_untracked());
    frame(&mut app);
    drive(&mut app, |app| app.press(Code::Escape));
    assert!(!asking.get_untracked(), "Escape closes it");
    assert!(!deleted.get_untracked());

    frame(&mut app);
    drive(&mut app, |app| app.click("Open"));
    frame(&mut app);
    drive(&mut app, |app| app.click("Delete"));
    assert!(deleted.get_untracked());
    assert!(!asking.get_untracked());
}

#[test]
fn the_prelude_names_what_components_use() {
    // A helper takes the context that `Builder` and `local` give.
    fn title(cx: &BuildContext) -> Widget {
        Text::new("Title")
            .color(ThemeData::of(cx).color_scheme().primary)
            .into()
    }
    fn page(cx: &mut AppContext) -> Widget {
        let _ = cx.task_scope();
        MaterialApp::new(widgets_page()).into()
    }
    fn widgets_page() -> Widget {
        Column::new(widgets![
            Builder::new(title),
            local(|| (), |(), cx| title(cx))
        ])
        .into()
    }
    let mut app = Application::new(page).unwrap();
    frame(&mut app);

    let load = Action::<u32, u32, String>::new(|value| async move { Ok(value) });
    assert!(matches!(load.state(), ActionState::Idle));
}

#[test]
fn local_state_stays_when_another_builder_comes_before_it() {
    let offline = Signal::new(false);
    let made = Rc::new(Cell::new((0, 0)));
    let mut app = Application::new({
        let (offline, made) = (offline.clone(), made.clone());
        move |_cx| {
            let (banner, form) = (made.clone(), made.clone());
            // The same type of state as the form's, in a `local` of its own.
            let banner = offline.get().then(|| {
                local(
                    move || banner.set((banner.get().0 + 1, banner.get().1)),
                    |(), _cx| "Offline",
                )
            });
            let form = local(
                move || form.set((form.get().0, form.get().1 + 1)),
                |(), _cx| "Form",
            );
            let watched = offline.get().then(|| offline.watch(|_| "Watched"));
            Directionality::new(
                TextDirection::Ltr,
                Column::new(widgets![..watched, ..banner, form]),
            )
            .into()
        }
    })
    .unwrap();
    frame(&mut app);
    for banners in 1..=2 {
        offline.set(true);
        frame(&mut app);
        assert_eq!(made.get(), (banners, 1));
        offline.set(false);
        frame(&mut app);
        assert_eq!(made.get(), (banners, 1));
    }
}

#[test]
fn two_locals_that_take_turns_in_one_place_keep_nothing_of_each_other() {
    let second = Signal::new(false);
    let seen = Rc::new(RefCell::new(Vec::new()));
    let mut app = Application::new({
        let (second, seen) = (second.clone(), seen.clone());
        move |_cx| {
            let seen = seen.clone();
            if second.get() {
                local(
                    || "second",
                    move |name, _cx| {
                        seen.borrow_mut().push(*name);
                        SizedBox::shrink()
                    },
                )
            } else {
                local(
                    || "first",
                    move |name, _cx| {
                        seen.borrow_mut().push(*name);
                        SizedBox::shrink()
                    },
                )
            }
        }
    })
    .unwrap();
    for value in [false, true, false] {
        second.set(value);
        frame(&mut app);
    }
    seen.borrow_mut().dedup();
    assert_eq!(*seen.borrow(), ["first", "second", "first"]);
}

#[test]
fn two_locals_with_the_same_init_function_keep_their_own_state() {
    let billing = Signal::new(false);
    let shown = Rc::new(RefCell::new((None, None)));
    let mut app = Application::new({
        let (billing, shown) = (billing.clone(), shown.clone());
        move |_cx| {
            let (first, second) = (shown.clone(), shown.clone());
            let extra = billing.get().then(|| {
                local(TextEditingController::new, move |text, _cx| {
                    first.borrow_mut().0 = Some(text.clone());
                    SizedBox::shrink()
                })
            });
            let shipping = local(TextEditingController::new, move |text, _cx| {
                second.borrow_mut().1 = Some(text.clone());
                SizedBox::shrink()
            });
            Column::new(widgets![..extra, shipping]).into()
        }
    })
    .unwrap();
    frame(&mut app);
    shown.borrow().1.as_ref().unwrap().set_text("Main Street 1");
    billing.set(true);
    frame(&mut app);
    let shown = shown.borrow();
    assert_eq!(shown.0.as_ref().unwrap().text(), "");
    assert_eq!(shown.1.as_ref().unwrap().text(), "Main Street 1");
}
