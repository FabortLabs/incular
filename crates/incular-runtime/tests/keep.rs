//! `Keep` in an application whose root rebuilds: signals and hot reload reach
//! a subtree whose inputs did not change.

use std::{cell::Cell, rc::Rc, time::Instant};

use incular_config::Constraints;
use incular_core::{Color, Size};
use incular_runtime::{Application, Signal};
use incular_widgets::{Column, Keep, Widget};

struct Page {
    application: Application,
    clock: Signal<u32>,
    input: Signal<u32>,
    own: Signal<u32>,
    root_builds: Rc<Cell<u32>>,
    keep_builds: Rc<Cell<u32>>,
    shown: Rc<Cell<(u32, u32)>>,
}

impl Page {
    fn new() -> Self {
        let (clock, input, own) = (Signal::new(0), Signal::new(1), Signal::new(2));
        let (root_builds, keep_builds) = (Rc::<Cell<u32>>::default(), Rc::<Cell<u32>>::default());
        let shown = Rc::<Cell<(u32, u32)>>::default();
        let application = Application::new({
            let (clock, input, own) = (clock.clone(), input.clone(), own.clone());
            let (root_builds, keep_builds) = (root_builds.clone(), keep_builds.clone());
            let shown = shown.clone();
            move |_| {
                root_builds.set(root_builds.get() + 1);
                let (own, keep_builds, shown) = (own.clone(), keep_builds.clone(), shown.clone());
                Column::new([
                    Widget::box_(Size::new(10. + clock.get() as f32, 10.), Color::WHITE),
                    Keep::new(input.get(), move |_, input| {
                        keep_builds.set(keep_builds.get() + 1);
                        shown.set((*input, own.get()));
                        Widget::box_(Size::new(10., 10.), Color::WHITE)
                    })
                    .into(),
                ])
                .into()
            }
        })
        .expect("application");
        let mut page = Self {
            application,
            clock,
            input,
            own,
            root_builds,
            keep_builds,
            shown,
        };
        page.frame();
        page
    }

    fn frame(&mut self) {
        let window = self.application.primary_window();
        self.application
            .run_window_frame_at(
                window,
                Constraints::tight(Size::new(120., 80.)),
                Instant::now(),
            )
            .expect("frame");
    }

    fn builds(&self) -> (u32, u32) {
        (self.root_builds.get(), self.keep_builds.get())
    }
}

#[test]
fn a_signal_outside_leaves_the_subtree_alone() {
    let mut page = Page::new();
    assert_eq!(page.builds(), (1, 1));
    page.clock.set(1);
    page.frame();
    assert_eq!(page.builds(), (2, 1));
    page.input.set(7);
    page.frame();
    assert_eq!(page.builds(), (3, 2));
    assert_eq!(page.shown.get(), (7, 2));
}

#[test]
fn a_signal_read_inside_rebuilds_only_the_subtree() {
    let mut page = Page::new();
    page.own.set(5);
    page.frame();
    assert_eq!(page.builds(), (1, 2));
    // Still subscribed after a parent update it sat out.
    page.clock.set(1);
    page.frame();
    page.own.set(6);
    page.frame();
    assert_eq!(page.builds(), (2, 3));
    assert_eq!(page.shown.get(), (1, 6));
}

#[cfg(feature = "hot-reload")]
#[test]
fn a_hot_reload_runs_the_new_code_despite_equal_inputs() {
    let mut page = Page::new();
    page.application.reassemble();
    page.frame();
    assert_eq!(page.builds(), (2, 2));
    page.clock.set(1);
    page.frame();
    assert_eq!(page.builds(), (3, 2), "and only once");
}
