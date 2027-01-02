//! A `Navigator` that is a widget: the runtime presents it with each frame.

use std::{cell::Cell, rc::Rc, time::Duration};

use incular_config::{Constraints, TextDirection};
use incular_core::{
    InputEvent, Offset, PRIMARY_POINTER_BUTTON, PointerDeviceKind, PointerPhase,
    PointerSampleMetadata, Size, time::Instant,
};
use incular_navigation::{
    HeroController, HeroControllerScope, ModalBarrier, Navigator, Page, PageKey, Route,
    RouteTransition,
};
use incular_rendering::PaintCommand;
use incular_runtime::{Runtime, Signal};
use incular_tests::alloc::allocations_during;
use incular_widgets::{
    Builder, Center, Directionality, Focus, FocusNode, Hero, OverlayPortal,
 OverlayPortalController, SizedBox, Stack, Text, Widget,
    internal::Key,
};

const VIEW: Size = Size {
    width: 400.,
    height: 300.,
};

struct Host {
    runtime: Runtime,
    clock: Instant,
    /// How many texts the last frame painted.
    texts: usize,
}

impl Host {
    fn show(root: impl Into<Widget>) -> Self {
        let root = Directionality::new(TextDirection::Ltr, root.into());
        let mut host = Self {
            runtime: Runtime::new(root.into()).unwrap(),
            clock: Instant::now(),
            texts: 0,
        };
        host.frame(0);
        host
    }

    /// Runs the frame that is `millis` after the last one.
    fn frame(&mut self, millis: u64) {
        self.clock += Duration::from_millis(millis);
        let constraints = Constraints::tight(VIEW);
        let frame = self.runtime.run_frame_at(constraints, self.clock);
        let list = frame.unwrap().0.expanded();
        let commands = list.commands().iter();
        self.texts = commands
            .filter(|command| matches!(command, PaintCommand::GlyphRun { .. }))
            .count();
        self.runtime.tree().verify_invariants().unwrap();
    }

    /// Runs frames until none is due, and returns how many.
    fn settle(&mut self) -> usize {
        for frames in 0..200 {
            if !self.runtime.frame_requested() {
                return frames;
            }
            self.frame(16);
        }
        panic!("frames without an end");
    }

    fn reads(&self, text: &str) -> bool {
        let semantics = self.runtime.tree().semantics();
        let mut nodes = semantics.iter().map(|(_, node)| node);
        nodes.any(|node| node.label.as_deref() == Some(text))
    }

    fn mounted(&self, key: &str) -> bool {
        let tree = self.runtime.tree();
        tree.element_with_key(&Key::from(key)).is_some()
    }

    fn tap(&mut self, position: Offset) {
        for (phase, buttons) in [
            (PointerPhase::Down, PRIMARY_POINTER_BUTTON),
            (PointerPhase::Up, 0),
        ] {
            let _ = self.runtime.handle_input(InputEvent::PointerWithMetadata {
                pointer: 1,
                device: 1,
                kind: PointerDeviceKind::Touch,
                buttons,
                button: Some(PRIMARY_POINTER_BUTTON),
                sample: PointerSampleMetadata::EMPTY,
                phase,
                position,
            });
        }
    }
}

fn text(name: &'static str) -> Widget {
    Widget::from(Text::new(name)).with_key(name)
}

fn page(name: &'static str) -> Page {
    Page::new(name, text(name))
        .key(PageKey::new(name).unwrap())
        .transition(RouteTransition::fade_upwards())
}

#[test]
fn the_first_frame_shows_the_page_at_rest() {
    let navigator = Navigator::new();
    navigator.set_pages([page("home"), page("note")]).unwrap();
    let mut host = Host::show(navigator.clone());

    assert!(host.reads("note") && !host.reads("home"));
    let note = navigator.current().unwrap();
    assert!(
        note.transition.is_settled(),
        "a first page does not slide in"
    );
    assert!(host.settle() <= 2);
    assert!(
        host.runtime.focused_element().is_some(),
        "the page has the keyboard"
    );
}

#[test]
fn a_pushed_page_moves_in_and_leaves_after_its_reverse() {
    let navigator = Navigator::new();
    navigator.set_pages([page("home")]).unwrap();
    let mut host = Host::show(navigator.clone());
    host.settle();

    navigator.set_pages([page("home"), page("note")]).unwrap();
    assert!(
        host.runtime.frame_requested(),
        "navigation asks for a frame"
    );
    host.frame(16);
    host.frame(100);
    assert_eq!(host.texts, 2, "both show while it moves");
    assert!(host.reads("note") && host.reads("home"));
    host.settle();
    assert_eq!(host.texts, 1);
    assert!(host.mounted("home"), "the page below keeps its state");

    navigator.set_pages([page("home")]).unwrap();
    host.frame(16);
    host.frame(100);
    assert!(host.mounted("note"), "it is still on its way out");
    host.settle();
    assert!(!host.mounted("note") && host.reads("home"));
}

#[test]
fn a_tap_beside_a_dialog_closes_it() {
    let navigator = Navigator::new();
    navigator.set_pages([page("home")]).unwrap();
    let mut host = Host::show(navigator.clone());
    host.settle();

    let question = incular_widgets::Center::new(SizedBox::square(50.).child(text("question")));
    let barrier = ModalBarrier {
        dismissible: true,
        ..ModalBarrier::default()
    };
    let answer = navigator.push_with_result::<u32>(Route::new("question", question).modal(barrier));
    host.settle();
    assert!(
        host.reads("question") && !host.reads("home"),
        "only the dialog is read"
    );

    host.tap(Offset::new(5., 5.));
    host.settle();
    assert!(!host.mounted("question") && host.reads("home"));
    assert!(answer.is_complete());
}

#[test]
fn a_page_at_rest_is_not_composed_again() {
    let builds = Rc::new(Cell::new(0));
    let counted = builds.clone();
    let navigator = Navigator::new();
    navigator.push(Route::new(
        "home",
        Builder::new(move |_| {
            counted.set(counted.get() + 1);
            text("home")
        }),
    ));
    let mut host = Host::show(navigator.clone());
    host.settle();
    let before = host.runtime.tree().diagnostics();
    for _ in 0..10 {
        host.frame(16);
    }
    assert_eq!(builds.get(), 1);
    let after = host.runtime.tree().diagnostics();
    assert_eq!(
        (after.rebuilds, after.layouts),
        (before.rebuilds, before.layouts)
    );
    assert!(!host.runtime.frame_requested());
}

#[test]
fn frames_that_do_not_concern_it_cost_a_navigator_nothing() {
    let cost = |pages: usize, is_nested: bool| {
        let navigator = Navigator::new();
        let names = (0..pages).map(|page| format!("page {page}"));
        let pages = names.map(|name| {
            Page::new(name.as_str(), text("page"))
                .key(PageKey::new(name.as_str()).unwrap())
                .transition(RouteTransition::fade_upwards())
        });
        navigator.set_pages(pages).unwrap();
        let root = if is_nested {
            let outer = Navigator::new();
            outer.push(Route::new("outer", navigator.clone()));
            outer
        } else {
            navigator.clone()
        };
        let mut host = Host::show(root);
        host.settle();
        // A page that got its focus back keeps a record of it.
        navigator.push(Route::new("note", text("note")));
        host.frame(16);
        host.settle();
        navigator.pop();
        host.frame(16);
        host.settle();
        let (runtime, clock) = (&mut host.runtime, host.clock);
        let mut frames = || {
            for frame in 1..=20 {
                let clock = clock + Duration::from_millis(16 * frame);
                let frame = runtime.run_frame_at(Constraints::tight(VIEW), clock);
                drop(frame.unwrap());
            }
        };
        frames();
        allocations_during(frames)
    };
    assert_eq!(cost(1, false), 0);
    assert_eq!(cost(100, false), 0);
    assert_eq!(cost(1, true), cost(100, true));
}

#[test]
fn a_warm_up_frame_shows_the_page_too() {
    for split in [false, true] {
        let navigator = Navigator::new();
        let instant = |name| Page::new(name, text(name)).key(PageKey::new(name).unwrap());
        navigator.set_pages([instant("home")]).unwrap();
        let mut host = Host::show(navigator.clone());
        host.settle();
        navigator.set_pages([instant("note")]).unwrap();
        assert!(host.runtime.schedule_warm_up_frame());
        if split {
            assert!(host.runtime.begin_warm_up_frame_at(host.clock));
            let frame = host.runtime.draw_warm_up_frame(Constraints::tight(VIEW));
            assert!(frame.unwrap().is_some());
        } else {
            host.frame(16);
        }
        assert!(host.reads("note") && !host.reads("home"), "{split}");
        host.settle();
        assert!(!host.mounted("home"), "{split}");
    }
}

#[test]
fn a_frame_that_fails_leaves_the_page_to_the_next() {
    let navigator = Navigator::new();
    navigator.push(Route::new("home", text("home")));
    // Beside the navigator, so that the frame fails after composing its page.
    let fails = Signal::new(false);
    let beside = {
        let fails = fails.clone();
        Builder::new(move |_| {
            let shared = OverlayPortalController::new();
            let portals = (0..if fails.get() { 2 } else { 1 }).map(|_| {
                OverlayPortal::new(SizedBox::shrink()).controller(shared.clone())
            });
            Stack::new(portals).into()
        })
    };
    let mut host = Host::show(Stack::new([Widget::from(navigator.clone()), beside.into()]));
    host.settle();
    navigator.push(Route::new("note", text("note")));
    fails.set(true);
    let constraints = Constraints::tight(VIEW);
    assert!(host.runtime.run_frame_at(constraints, host.clock).is_err());

    fails.set(false);
    navigator.push(Route::new("last", text("last")));
    assert!(host.runtime.frame_requested(), "navigation asks again");
    host.frame(16);
    host.settle();
    assert!(host.reads("last") && !host.reads("note"));
    navigator.pop();
    host.frame(16);
    host.settle();
    assert!(host.reads("note"));
}

#[test]
fn a_navigator_in_a_page_has_its_own_pages_and_focus() {
    let (outer, inner) = (Navigator::new(), Navigator::new());
    inner.set_pages([page("list")]).unwrap();
    let tabs = Page::new("tabs", inner.clone()).key(PageKey::new("tabs").unwrap());
    outer.set_pages([tabs.clone()]).unwrap();
    let mut host = Host::show(outer.clone());
    host.settle();
    assert!(host.reads("list"));

    inner.set_pages([page("list"), page("detail")]).unwrap();
    assert!(
        host.runtime.frame_requested(),
        "navigation inside asks for a frame"
    );
    host.frame(16);
    host.frame(100);
    assert_eq!(host.texts, 2, "both show while it moves");
    host.settle();
    assert_eq!(host.texts, 1);
    assert!(host.reads("detail") && !host.reads("list"));

    outer.set_pages([tabs.clone(), page("help")]).unwrap();
    host.settle();
    assert!(host.reads("help") && !host.reads("detail"));
    outer.set_pages([tabs]).unwrap();
    host.settle();
    assert!(host.reads("detail"), "the inner pages are where they were");

    // The system's Back goes to the innermost page that can close.
    assert!(host.runtime.handle_back_button());
    host.settle();
    assert!(host.reads("list") && !host.mounted("detail"));
}

#[test]
fn a_page_gets_its_focus_back() {
    let node = FocusNode::new();
    let navigator = Navigator::new();
    let field = Focus::new(SizedBox::square(20.))
        .node(node.clone())
        .autofocus(true);
    navigator.push(Route::new("form", field));
    let mut host = Host::show(navigator.clone());
    host.settle();
    assert!(node.has_focus());

    navigator.push(Route::new("help", text("help")));
    host.settle();
    assert!(!node.has_focus());
    navigator.pop();
    host.settle();
    assert!(node.has_focus());
}

#[test]
fn a_navigator_can_leave_the_tree_and_come_back() {
    let navigator = Navigator::new();
    navigator.set_pages([page("home"), page("note")]).unwrap();
    let shown = Signal::new(true);
    let root = {
        let (navigator, shown) = (navigator.clone(), shown.clone());
        Builder::new(move |_| {
            if shown.get() {
                navigator.clone().into()
            } else {
                text("elsewhere")
            }
        })
    };
    let mut host = Host::show(root);
    host.settle();
    shown.set(false);
    host.settle();
    assert!(host.reads("elsewhere") && !host.mounted("note"));

    // It changes while nothing shows it.
    navigator.set_pages([page("home")]).unwrap();
    shown.set(true);
    host.settle();
    assert!(host.reads("home") && !host.mounted("note"));
}

#[test]
fn a_page_mounts_once() {
    let mounts = Rc::new(Cell::new(0));
    let counted = {
        let mounts = mounts.clone();
        let page = Widget::from(SizedBox::expand());
        page.observe_retained_mount(move |mounted| {
            mounts.set(mounts.get() + u32::from(mounted));
        })
    };
    let (outer, inner) = (Navigator::new(), Navigator::new());
    inner.push_page(Page::new("list", counted));
    outer.push_page(Page::new("tabs", inner.clone()));
    let scope = HeroControllerScope::new(HeroController::new(), outer.clone());
    let mut host = Host::show(scope);
    host.settle();
    inner.push_page(page("detail"));
    outer.push_page(page("help"));
    host.settle();
    assert_eq!(mounts.get(), 1);
}

#[test]
fn a_hero_flies_both_ways() {
    let flights = Rc::new(Cell::new(0));
    let picture = |size| {
        let flights = flights.clone();
        let hero = Hero::new("picture", SizedBox::square(size));
        Center::new(hero.flight_shuttle_builder(move |_, _| {
            flights.set(flights.get() + 1);
            SizedBox::expand().into()
        }))
    };
    let navigator = Navigator::new();
    navigator.push_page(Page::new("home", picture(20.)));
    let mut host = Host::show(HeroControllerScope::new(
        HeroController::new(),
        navigator.clone(),
    ));
    let photo = Page::new("photo", picture(80.));
    navigator.push_page(photo.transition(RouteTransition::fade_upwards()));
    host.settle();
    let pushed = flights.get();
    assert!(pushed > 0);
    navigator.pop();
    host.settle();
    assert!(flights.get() > pushed);
}
