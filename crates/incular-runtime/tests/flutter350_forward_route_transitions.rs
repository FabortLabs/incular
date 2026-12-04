//! Real mounted frame timing for Flutter 3.50.0 page_forward_transitions_test.dart.
use std::{cell::RefCell, rc::Rc, time::Duration};

use incular_animation::{AnimationSource, DoubleAnimation};
use incular_config::{Constraints, TextDirection};
use incular_core::{Color, Size, time::Instant};
use incular_navigation::{
    HeroController, HeroControllerScope, ModalBarrier, ModalRoute, Navigator, PageRouteBuilder,
    Route,
};
use incular_rendering::{Brush, DisplayList, PaintCommand};
use incular_runtime::{RouteOutlet, Runtime};
use incular_widgets::{Builder, ColoredBox, Column, Directionality, SizedBox, Widget};

const SIZE: Size = Size {
    width: 800.,
    height: 600.,
};
const TRANSITION: Duration = Duration::from_millis(150);
const LABELS: [char; 7] = ['A', 'B', 'C', 'D', 'E', 'F', 'G'];
const YELLOW: Color = Color::rgba(255, 255, 0, 255);

fn colors(list: &DisplayList) -> Vec<Color> {
    list.expanded()
        .commands()
        .iter()
        .filter_map(|command| match command {
            PaintCommand::Rect { color, .. }
            | PaintCommand::RRect {
                brush: Brush::Solid(color),
                ..
            } => Some(*color),
            _ => None,
        })
        .collect()
}

fn label_color(letter: char) -> Color {
    Color::rgba(251, letter as u8, 173, 255)
}

fn marker(letter: char) -> Widget {
    Widget::from(ColoredBox::new(label_color(letter), SizedBox::square(15.)))
        .with_key(3_502_000 + u64::from(letter))
}

fn switched(animation: DoubleAnimation, first: char, second: char) -> Widget {
    Builder::new(move |_| {
        animation.changes().track();
        marker(if animation.value() >= 0.5 {
            second
        } else {
            first
        })
    })
    .into()
}

fn page(name: &'static str, widget: impl Into<Widget>) -> Route {
    PageRouteBuilder::new(name, widget)
        .transition_duration(TRANSITION)
        .reverse_transition_duration(TRANSITION)
        .maintain_state(false)
        .build()
}

struct Host {
    navigator: Navigator,
    outlet: Rc<RefCell<RouteOutlet>>,
    runtime: Runtime,
    time: Instant,
    display: DisplayList,
}

impl Host {
    fn new(home: Route) -> Self {
        let navigator = Navigator::new();
        navigator.push(home);
        let mut runtime =
            Runtime::new(Directionality::new(TextDirection::Ltr, SizedBox::shrink()).into())
                .unwrap();
        let outlet = Rc::new(RefCell::new(RouteOutlet::new(
            &navigator,
            &runtime.spawner().scope(),
        )));
        runtime
            .register_builder(runtime.tree().root().unwrap(), {
                let outlet = outlet.clone();
                let heroes = HeroController::new();
                move || {
                    Directionality::new(
                        TextDirection::Ltr,
                        HeroControllerScope::new(heroes.clone(), outlet.borrow().widget()),
                    )
                    .into()
                }
            })
            .unwrap();
        let time = Instant::now();
        runtime
            .run_frame_at(Constraints::tight(SIZE), time)
            .unwrap();
        RouteOutlet::attach(&outlet, &mut runtime).unwrap();
        let mut host = Self {
            navigator,
            outlet,
            runtime,
            time,
            display: DisplayList::new(),
        };
        host.pump(0);
        host
    }

    fn pump(&mut self, milliseconds: u64) {
        self.time += Duration::from_millis(milliseconds);
        self.display = RouteOutlet::present_frame_at(
            &self.outlet,
            &mut self.runtime,
            Constraints::tight(SIZE),
            self.time,
        )
        .unwrap()
        .0;
        self.runtime.tree().verify_invariants().unwrap();
    }

    fn labels(&self, mounted: bool) -> String {
        let painted = colors(&self.display);
        LABELS
            .into_iter()
            .filter(|letter| {
                if mounted {
                    self.runtime
                        .tree()
                        .element_with_key(&(3_502_000 + u64::from(*letter)).into())
                        .is_some()
                } else {
                    painted.contains(&label_color(*letter))
                }
            })
            .collect()
    }

    fn pair(&self) -> (String, String) {
        (self.labels(false), self.labels(true))
    }
}

#[test]
fn overlapping_route_transitions_switch_primary_and_secondary_at_the_expected_frames() {
    let home = Builder::new(|context| {
        let modal = ModalRoute::of(context).unwrap();
        let animation = modal.route().transition.route_animation().unwrap();
        Column::new([
            switched(animation.primary_animation(), 'A', 'B'),
            switched(
                DoubleAnimation::from(animation.secondary_animation()),
                'C',
                'D',
            ),
        ])
        .into()
    });
    let mut host = Host::new(page("/", home));
    let mut actual = vec![host.pair()];

    host.navigator.push(page("/2", marker('E')));
    actual.push(host.pair());
    for dt in [0, 60, 60, 60] {
        host.pump(dt);
        actual.push(host.pair());
    }

    host.navigator.pop().unwrap();
    actual.push(host.pair());
    host.pump(0);
    host.pump(0);
    actual.push(host.pair());
    host.pump(60);
    actual.push(host.pair());

    host.navigator.push(page("/3", marker('F')));
    actual.push(host.pair());
    for dt in [0, 60, 60] {
        host.pump(dt);
        actual.push(host.pair());
    }
    host.navigator.pop().unwrap();
    actual.push(host.pair());
    for dt in [0, 30, 60] {
        host.pump(dt);
        actual.push(host.pair());
    }

    host.navigator.push(page("/4", marker('G')));
    actual.push(host.pair());
    for dt in [0, 60, 60, 60] {
        host.pump(dt);
        actual.push(host.pair());
    }

    let reference = [
        ("BC", "BC"),
        ("BC", "BC"),
        ("BC", "BCE"),
        ("BCE", "BCE"),
        ("BDE", "BDE"),
        ("E", "E"),
        ("E", "E"),
        ("BDE", "BDE"),
        ("BDE", "BDE"),
        ("BDE", "BDE"),
        ("BDE", "BDEF"),
        ("BCEF", "BCEF"),
        ("BDF", "BDF"),
        ("BDF", "BDF"),
        ("BDF", "BDF"),
        ("BDF", "BDF"),
        ("BCF", "BCF"),
        ("BCF", "BCF"),
        ("BCF", "BCFG"),
        ("BCG", "BCG"),
        ("BDG", "BDG"),
        ("G", "G"),
    ];
    assert_eq!(
        actual,
        reference.map(|(visible, mounted)| (visible.to_owned(), mounted.to_owned()))
    );
}

#[test]
fn a_declared_native_veil_fades_from_no_ink_to_opaque_yellow() {
    let mut host = Host::new(page("/", marker('A')));
    let has_yellow = |paint: &DisplayList| {
        colors(paint)
            .iter()
            .any(|c| c.red == 255 && c.green == 255 && c.blue == 0 && c.alpha > 0)
    };
    assert!(!has_yellow(&host.display));
    host.navigator
        .push(page("/1", marker('B')).popup(Some(ModalBarrier {
            color: YELLOW,
            dismissible: false,
            label: None,
        })));
    assert!(!has_yellow(&host.display));
    host.pump(0);
    assert!(!has_yellow(&host.display));
    host.pump(60);
    let mid = colors(&host.display)
        .into_iter()
        .find(|c| c.red == 255 && c.green == 255 && c.blue == 0)
        .unwrap();
    assert_eq!(mid.alpha, 174);
    host.pump(1000);
    assert!(colors(&host.display).contains(&YELLOW));
    assert_eq!(
        host.labels(false),
        "AB",
        "an explicit native popup is not an opaque page"
    );
}

#[test]
fn opaque_pages_mount_transparent_barriers_before_inking_the_new_page_barrier() {
    let build = |name, letter| {
        PageRouteBuilder::new(name, marker(letter))
            .maintain_state(false)
            .transition_duration(TRANSITION)
            .reverse_transition_duration(TRANSITION)
    };
    let mut host = Host::new(build("/", 'A').build());
    let root = host.navigator.current().unwrap().id;
    let shown = |outlet: &Rc<RefCell<RouteOutlet>>, runtime: &Runtime, route| {
        outlet.borrow().mounted_route_barrier(runtime.tree(), route)
    };
    let yellow = |paint: &DisplayList| {
        colors(paint)
            .into_iter()
            .find(|c| c.red == 255 && c.green == 255 && c.blue == 0)
    };
    let original = shown(&host.outlet, &host.runtime, root).unwrap();
    assert!(yellow(&host.display).is_none());
    let next = host
        .navigator
        .push(build("/1", 'B').barrier_color(YELLOW).build());
    assert!(shown(&host.outlet, &host.runtime, next).is_none());
    assert_eq!(shown(&host.outlet, &host.runtime, root), Some(original));

    host.pump(0);
    assert_eq!(shown(&host.outlet, &host.runtime, root), Some(original));
    let incoming = shown(&host.outlet, &host.runtime, next).unwrap();
    assert!(yellow(&host.display).is_none());

    host.pump(60);
    assert_eq!(shown(&host.outlet, &host.runtime, next), Some(incoming));
    assert_eq!(yellow(&host.display).unwrap().alpha, 174);
    host.pump(1000);
    assert_eq!(shown(&host.outlet, &host.runtime, next), Some(incoming));
    assert!(shown(&host.outlet, &host.runtime, root).is_none());
    assert_eq!(yellow(&host.display), Some(YELLOW));
    assert_eq!(host.pair(), ("B".into(), "B".into()));
}

#[test]
fn a_transparent_page_barrier_blocks_taps_on_the_still_painted_lower_page() {
    use std::cell::Cell;

    use incular_config::Alignment;
    use incular_core::{InputEvent, Offset, PointerPhase};
    use incular_widgets::{Align, GestureDetector, HitTestBehavior, Semantics};

    let taps = Rc::new(Cell::new(0));
    let home = GestureDetector::new(SizedBox::expand().child(Align::new(
        Alignment::TOP_LEFT,
        Semantics::new(marker('A')).label("lower page"),
    )))
    .behavior(HitTestBehavior::Opaque)
    .on_tap({
        let taps = taps.clone();
        move || taps.set(taps.get() + 1)
    });
    let mut host = Host::new(page("/", home));
    let tap = |host: &mut Host| {
        for phase in [PointerPhase::Down, PointerPhase::Up] {
            let _ = host.runtime.handle_input(InputEvent::Pointer {
                phase,
                position: Offset::new(700., 500.),
            });
        }
    };
    let accessible = |host: &Host, label| {
        host.runtime
            .tree()
            .semantics()
            .iter()
            .any(|(_, node)| node.label.as_deref() == Some(label))
    };
    tap(&mut host);
    assert_eq!(taps.get(), 1);
    assert!(accessible(&host, "lower page"));

    let upper = host.navigator.push(page(
        "/1",
        Align::new(
            Alignment::TOP_LEFT,
            Semantics::new(marker('B')).label("upper page"),
        ),
    ));
    host.pump(0);
    host.pump(60);
    assert_eq!(host.labels(false), "AB");
    assert!(!accessible(&host, "lower page"));
    assert!(accessible(&host, "upper page"));
    assert!(
        host.outlet
            .borrow()
            .mounted_route_barrier(host.runtime.tree(), upper)
            .is_some()
    );
    tap(&mut host);
    assert_eq!(taps.get(), 1);
    assert_eq!(host.navigator.current().unwrap().id, upper);
}
