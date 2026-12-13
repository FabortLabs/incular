//! Moving the same widget description between application-owned window trees.

use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

use incular_config::Constraints;
use incular_core::{Color, Size, time::Instant};
use incular_platform::{WindowId, WindowOptions};
use incular_rendering::{DisplayList, PaintCommand};
use incular_runtime::Application;
use incular_widgets::{ColoredBox, GlobalKey, StateSetter, StatefulBuilder, Widget, WindowScope};

const GREEN: Color = Color::rgba(0, 255, 0, 255);
const RED: Color = Color::rgba(255, 255, 0, 255);
const INK: Color = Color::rgba(0, 0, 255, 255);

#[derive(Default)]
struct Transfer {
    owner: Cell<usize>,
    mounts: Cell<u32>,
    released: RefCell<Vec<u32>>,
    built: RefCell<Vec<(WindowId, u32)>>,
    setters: [RefCell<Option<StateSetter>>; 2],
}

struct MountedProbe {
    serial: u32,
    transfer: Rc<Transfer>,
}

impl Drop for MountedProbe {
    fn drop(&mut self) {
        self.transfer.released.borrow_mut().push(self.serial);
    }
}

fn probe(transfer: &Rc<Transfer>) -> Widget {
    Widget::with_mounted_value(
        {
            let transfer = transfer.clone();
            move || {
                let serial = transfer.mounts.get() + 1;
                transfer.mounts.set(serial);
                MountedProbe {
                    serial,
                    transfer: transfer.clone(),
                }
            }
        },
        |state, context| {
            let id = WindowScope::of(context).id;
            state.transfer.built.borrow_mut().push((id, state.serial));
            Widget::box_(Size::new(35., 25.), INK)
        },
    )
    .with_key(GlobalKey::new())
}

fn window(slot: usize, color: Color, probe: Widget, transfer: &Rc<Transfer>) -> Widget {
    let transfer = transfer.clone();
    StatefulBuilder::new(move |_, state| {
        transfer.setters[slot].replace(Some(state));
        let mut surface = ColoredBox::empty(color);
        if transfer.owner.get() == slot {
            surface = surface.child(probe.clone());
        }
        surface.into()
    })
    .into()
}

fn frame(app: &mut Application, window: WindowId) -> DisplayList {
    app.run_window_frame_at(
        window,
        Constraints::tight(Size::new(100., 80.)),
        Instant::now(),
    )
    .unwrap()
    .unwrap()
    .0
}

fn contains_color(frame: &DisplayList, expected: Color) -> bool {
    frame.expanded().commands().iter().any(|command| {
        matches!(
            command,
            PaintCommand::Rect { color, .. } | PaintCommand::HardEdgeRect { color, .. }
            if *color == expected
        )
    })
}

fn transfer_fixture(from: usize, close_source: bool) {
    let to = 1 - from;
    let model = Rc::new(Transfer::default());
    model.owner.set(from);
    let widget = probe(&model);
    let green = window(0, GREEN, widget.clone(), &model);
    let red = window(1, RED, widget, &model);
    let mut app = Application::new(move |_| green.clone()).unwrap();
    let windows = [
        app.primary_window(),
        app.open_window(WindowOptions::default(), red).unwrap().id(),
    ];
    let colors = [GREEN, RED];

    for slot in 0..2 {
        let paint = frame(&mut app, windows[slot]);
        assert!(contains_color(&paint, colors[slot]));
        assert_eq!(contains_color(&paint, INK), slot == from);
    }
    assert_eq!(*model.built.borrow(), [(windows[from], 1)]);
    let old_setter = model.setters[from].borrow().clone().unwrap();
    let new_setter = model.setters[to].borrow().clone().unwrap();
    assert!(new_setter.set_state(|| model.owner.set(to)));
    if close_source {
        assert!(app.close_window(windows[from]));
        assert!(!old_setter.is_mounted());
    } else {
        assert!(old_setter.set_state(|| {}));
        let paint = frame(&mut app, windows[from]);
        assert!(contains_color(&paint, colors[from]));
        assert!(!contains_color(&paint, INK));
    }

    let paint = frame(&mut app, windows[to]);
    assert!(contains_color(&paint, colors[to]) && contains_color(&paint, INK));
    assert_eq!(
        model.mounts.get(),
        2,
        "the same GlobalKey gets a new mount in another tree"
    );
    assert_eq!(
        *model.built.borrow(),
        [(windows[from], 1), (windows[to], 2)]
    );
    assert_eq!(*model.released.borrow(), [1]);
    if close_source {
        assert_eq!(app.active_window_ids(), [windows[to]]);
        assert!(
            app.run_window_frame_at(
                windows[from],
                Constraints::tight(Size::new(100., 80.)),
                Instant::now()
            )
            .unwrap()
            .is_none()
        );
    } else {
        assert_eq!(app.active_window_ids(), windows);
        assert!(old_setter.is_mounted(), "only the moving child was retired");
    }
}

#[test]
fn moving_from_primary_to_secondary_keeps_both_windows_but_remounts_the_child() {
    transfer_fixture(0, false);
}

#[test]
fn moving_from_secondary_to_primary_keeps_both_windows_but_remounts_the_child() {
    transfer_fixture(1, false);
}

#[test]
fn removing_primary_then_rendering_the_same_child_in_secondary_retires_the_old_mount() {
    transfer_fixture(0, true);
}

#[test]
fn removing_secondary_then_rendering_the_same_child_in_primary_retires_the_old_mount() {
    transfer_fixture(1, true);
}
