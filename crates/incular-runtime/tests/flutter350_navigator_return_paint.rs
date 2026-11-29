use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    time::Duration,
};

use incular_config::Constraints;
use incular_core::{Color, Offset, Rect, Size, time::Instant};
use incular_navigation::{Navigator, PageRouteBuilder};
use incular_rendering::{DisplayList, PaintCommand};
use incular_runtime::{RouteOutlet, Runtime};
use incular_widgets::{
    CustomPaint, CustomPainter, RepaintBoundary, SizedBox, Stack, Widget, internal::Key,
};

struct Probe {
    name: &'static str,
    color: Color,
    log: Rc<RefCell<Vec<&'static str>>>,
}

impl CustomPainter for Probe {
    fn paint(&self, size: Size) -> DisplayList {
        self.log.borrow_mut().push(self.name);
        let mut list = DisplayList::new();
        list.push(PaintCommand::Rect {
            rect: Rect::from_origin_size(Offset::ZERO, size),
            color: self.color,
        });
        list
    }

    fn should_repaint(&self, old: &Self) -> bool {
        self.name != old.name || !Rc::ptr_eq(&self.log, &old.log)
    }
}

fn paints(list: &DisplayList, color: Color) -> bool {
    list.commands().iter().any(|command| {
        matches!(
            command, PaintCommand::Rect { color: actual, .. } if *actual == color
        )
    })
}

fn verify_return_paint(pump_while_covered: bool) {
    let left = Color::rgba(244, 21, 40, 255);
    let right = Color::rgba(12, 197, 46, 255);
    let size = Size::new(200., 150.);
    let constraints = Constraints::tight(size);
    let start = Instant::now();
    let log = Rc::new(RefCell::new(Vec::new()));
    let revision = Rc::new(Cell::new(0));
    let body = Widget::stateful_builder(revision.clone(), {
        let revision = revision.clone();
        let log = log.clone();
        move |_| {
            let (name, color) = if revision.get() & 1 == 0 {
                ("left", left)
            } else {
                ("right", right)
            };
            CustomPaint::from_painter(
                size,
                Probe {
                    name,
                    color,
                    log: log.clone(),
                },
            )
            .into()
        }
    })
    .with_key("persistent flip");
    let home = RepaintBoundary::new(RepaintBoundary::new(body));
    let navigator = Navigator::new();
    let home_route = navigator.push(PageRouteBuilder::new("/", home).build());
    let mut runtime = Runtime::new(Stack::new(Vec::<Widget>::new()).into()).unwrap();
    let outlet = Rc::new(RefCell::new(RouteOutlet::new(
        &navigator,
        &runtime.spawner().scope(),
    )));
    let mount = runtime.tree().root().unwrap();
    runtime
        .register_builder(mount, {
            let outlet = outlet.clone();
            move || Stack::new([outlet.borrow().widget()]).into()
        })
        .unwrap();
    let present = |runtime: &mut Runtime, millis| {
        RouteOutlet::present_frame_at(
            &outlet,
            runtime,
            constraints,
            start + Duration::from_millis(millis),
        )
        .unwrap()
        .0
    };

    log.borrow_mut().push("0");
    let initial = runtime.run_frame_at(constraints, start).unwrap().0;
    assert!(paints(&initial, left));
    RouteOutlet::attach(&outlet, &mut runtime).unwrap();
    let key = Key::from("persistent flip");
    let mounted = runtime.tree().element_with_key(&key).unwrap();

    log.borrow_mut().push("1");
    let second = PageRouteBuilder::new("/second", SizedBox::expand()).build();
    let animation = second.transition.animation().unwrap();
    navigator.push(second);
    log.borrow_mut().push("2");
    present(&mut runtime, 16);
    let covered = present(&mut runtime, 60_016);
    assert!(animation.is_completed());
    assert!(!paints(&covered, left) && !paints(&covered, right));
    assert_eq!(runtime.tree().element_with_key(&key), Some(mounted));

    log.borrow_mut().push("3");
    revision.set(1);
    if pump_while_covered {
        let hidden = present(&mut runtime, 60_024);
        assert!(!paints(&hidden, left) && !paints(&hidden, right));
        assert_eq!(runtime.tree().element_with_key(&key), Some(mounted));
    }
    log.borrow_mut().push("4");
    navigator.pop().unwrap();
    log.borrow_mut().push("5");
    present(&mut runtime, 60_032);
    let restored = present(&mut runtime, 120_032);
    assert!(animation.is_dismissed());
    assert_eq!(navigator.current().unwrap().id, home_route);
    assert_eq!(runtime.tree().element_with_key(&key), Some(mounted));
    assert!(paints(&restored, right) && !paints(&restored, left));

    log.borrow_mut().push("6");
    revision.set(2);
    let toggled = present(&mut runtime, 120_048);
    assert!(paints(&toggled, left) && !paints(&toggled, right));
    log.borrow_mut().push("7");
    assert_eq!(
        *log.borrow(),
        [
            "0", "left", "1", "2", "3", "4", "5", "right", "6", "left", "7"
        ]
    );
}

#[test]
fn returning_to_a_covered_route_paints_the_latest_child_once() {
    verify_return_paint(false);
}

#[test]
fn flushing_a_hidden_rebuild_does_not_paint_or_consume_its_reveal() {
    verify_return_paint(true);
}
