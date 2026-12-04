//! Native counterpart to guarded parent writes during a child pipeline phase.
//! App state remains writable while retained render objects are not exposed
//! to a second view's layout or paint callbacks.

use std::{cell::Cell, rc::Rc};

use incular_config::Constraints;
use incular_core::{Color, Offset, Rect, Size, time::Instant};
use incular_platform::WindowOptions;
use incular_rendering::{DisplayList, PaintCommand};
use incular_runtime::{Application, Signal};
use incular_widgets::{
    CustomPaint, CustomPainter, CustomSingleChildLayout, SingleChildLayoutDelegate, Widget,
};

const BEFORE: Color = Color::rgba(41, 88, 133, 255);
const AFTER: Color = Color::rgba(149, 66, 27, 255);
const CHILD: Color = Color::rgba(16, 175, 70, 255);

#[derive(Clone, Copy, Debug)]
enum Phase {
    Layout,
    Paint,
}

#[derive(Clone)]
struct Write {
    value: Signal<Color>,
    did_write: Rc<Cell<u32>>,
}

impl Write {
    fn run(&self) {
        self.did_write.set(self.did_write.get() + 1);
        assert!(self.value.set(AFTER));
        assert!(!self.value.set(AFTER));
    }
}

struct LayoutWrite(Option<Write>);

impl SingleChildLayoutDelegate for LayoutWrite {
    fn get_size(&self, constraints: Constraints) -> Size {
        constraints.biggest()
    }

    fn get_constraints_for_child(&self, constraints: Constraints) -> Constraints {
        if let Some(write) = &self.0 {
            write.run();
        }
        constraints
    }

    fn should_relayout(&self, _: &Self) -> bool {
        false
    }
}

struct PaintWrite(Option<Write>);

impl CustomPainter for PaintWrite {
    fn paint(&self, size: Size) -> DisplayList {
        if let Some(write) = &self.0 {
            write.run();
        }
        let mut result = DisplayList::new();
        result.push(PaintCommand::Rect {
            rect: Rect::from_origin_size(Offset::ZERO, size),
            color: CHILD,
        });
        result
    }

    fn should_repaint(&self, _: &Self) -> bool {
        false
    }
}

fn contains(list: &DisplayList, wanted: Color) -> bool {
    list.expanded().commands().iter().any(|command| {
        matches!(
            command,
            PaintCommand::Rect { color, .. } if *color == wanted
        )
    })
}

fn observe(phase: Phase) {
    let value = Signal::new(BEFORE);
    let builds = Rc::new(Cell::new(0));
    let mut app = Application::new({
        let builds = builds.clone();
        let value = value.clone();
        move |_| {
            builds.set(builds.get() + 1);
            Widget::box_(Size::new(42., 26.), value.get())
        }
    })
    .unwrap();
    let main = app.primary_window();
    let bounds = Constraints::tight(Size::new(42., 26.));
    let now = Instant::now();
    let initial = app
        .run_window_frame_at(main, bounds, now)
        .unwrap()
        .unwrap()
        .0;
    assert!(contains(&initial, BEFORE));
    assert_eq!(builds.get(), 1);
    assert!(!app.frame_requested(main));

    let did_write = Rc::new(Cell::new(0));
    let write = Write {
        value,
        did_write: did_write.clone(),
    };
    let child = app
        .open_window(
            WindowOptions::default(),
            CustomSingleChildLayout::new(
                LayoutWrite(matches!(phase, Phase::Layout).then(|| write.clone())),
                CustomPaint::from_painter(
                    Size::new(42., 26.),
                    PaintWrite(matches!(phase, Phase::Paint).then_some(write)),
                ),
            )
            .into(),
        )
        .unwrap()
        .id();
    assert_eq!(did_write.get(), 0);

    let other = app
        .run_window_frame_at(child, bounds, now)
        .unwrap()
        .unwrap()
        .0;
    assert!(contains(&other, CHILD));
    assert!(!contains(&other, AFTER));
    assert_eq!(did_write.get(), 1);
    assert_eq!(
        builds.get(),
        1,
        "the second pipeline must not re-enter the first"
    );
    assert!(
        app.frame_requested(main),
        "the subscribed view must still wake"
    );

    let next = app
        .run_window_frame_at(main, bounds, now)
        .unwrap()
        .unwrap()
        .0;
    assert!(contains(&next, AFTER));
    assert!(!contains(&next, BEFORE));
    assert_eq!(builds.get(), 2);
    assert!(!app.frame_requested(main));
    assert!(!app.frame_requested(child));
    // App hosts may explicitly submit an idle frame; it must not rebuild
    // either view or turn the duplicate write into fresh demand.
    let _ = app.run_window_frame_at(main, bounds, now).unwrap();
    assert_eq!(builds.get(), 2);
    assert!(!app.frame_requested(main));
    assert!(!app.frame_requested(child));
}

#[test]
fn a_layout_state_write_wakes_the_other_view_without_reentrant_layout() {
    observe(Phase::Layout);
}

#[test]
fn a_paint_state_write_wakes_the_other_view_without_reentrant_paint() {
    observe(Phase::Paint);
}
