//! The dock layout as data: its simplest form, moves, and its saved text.

use std::collections::HashSet;

use incular_config::Axis;
use incular_controls::dock::{
    DockController, DockError, DockLayout, DockNode, DockNodeKind, DockSide, DropZone,
};
use incular_core::{Offset, Rect, Size};

fn rect(x: f32, y: f32, width: f32, height: f32) -> Rect {
    Rect::from_origin_size(Offset::new(x, y), Size::new(width, height))
}

/// files | (main lib / terminal)
fn ide() -> DockLayout<&'static str> {
    DockLayout::new(DockNode::row([
        DockNode::pane("files"),
        DockNode::column([
            DockNode::tabs(["main", "lib"]).weight(3.),
            DockNode::pane("terminal"),
        ])
        .weight(4.),
    ]))
}

fn dock(layout: &mut DockLayout<&'static str>, pane: &'static str, zone: DropZone<&'static str>) {
    layout.dock(pane, zone).unwrap();
}

#[test]
fn shares_add_up_and_text_shows_the_shape() {
    assert_eq!(
        ide().to_string(),
        "row(0.2 tabs(*files),0.8 column(0.75 tabs(*main,lib),0.25 tabs(*terminal)))"
    );
}

#[test]
fn a_layout_takes_its_simplest_form() {
    let layout = DockLayout::new(DockNode::row([
        DockNode::tabs([]),
        DockNode::row([DockNode::pane("a"), DockNode::pane("b").weight(3.)]),
        DockNode::column([DockNode::row([DockNode::tabs(["c", "a"]).active(7)])]),
    ]));
    // The inner row joins the outer one with its share, the column of one
    // goes, and "a" stays at its first place.
    assert_eq!(
        layout.to_string(),
        "row(0.125 tabs(*a),0.375 tabs(*b),0.5 tabs(*c))"
    );
    assert_eq!(
        DockLayout::<&str>::new(DockNode::column([DockNode::tabs([])])),
        DockLayout::default()
    );
}

#[test]
fn closing_the_last_pane_of_a_group_gives_its_room_away() {
    let mut layout = ide();
    assert!(layout.close(&"terminal"));
    assert!(!layout.close(&"terminal"));
    assert_eq!(
        layout.to_string(),
        "row(0.2 tabs(*files),0.8 tabs(*main,lib))"
    );
    layout.close(&"files");
    assert_eq!(layout.to_string(), "tabs(*main,lib)");
    layout.close(&"main");
    layout.close(&"lib");
    assert_eq!(layout, DockLayout::default());
}

#[test]
fn closing_a_tab_shows_the_one_that_follows() {
    let tabs = |active| DockLayout::new(DockNode::tabs(["a", "b", "c"]).active(active));
    let after = |active, closed| {
        let mut layout = tabs(active);
        layout.close(&closed);
        layout.to_string()
    };
    assert_eq!(after(1, "b"), "tabs(a,*c)");
    assert_eq!(after(2, "c"), "tabs(a,*b)");
    assert_eq!(after(2, "a"), "tabs(b,*c)");
    assert_eq!(after(0, "c"), "tabs(*a,b)");
}

#[test]
fn panes_move_to_tabs_sides_and_edges() {
    let mut layout = ide();
    dock(&mut layout, "files", DropZone::TabAt("lib", 1));
    assert_eq!(
        layout.to_string(),
        "column(0.75 tabs(main,*files,lib),0.25 tabs(*terminal))"
    );
    dock(
        &mut layout,
        "lib",
        DropZone::Beside("terminal", DockSide::Left),
    );
    assert_eq!(
        layout.to_string(),
        "column(0.75 tabs(main,*files),0.25 row(0.5 tabs(*lib),0.5 tabs(*terminal)))"
    );
    dock(&mut layout, "main", DropZone::Edge(DockSide::Right));
    assert_eq!(
        layout.to_string(),
        "row(0.75 column(0.75 tabs(*files),0.25 row(0.5 tabs(*lib),0.5 tabs(*terminal))),0.25 tabs(*main))"
    );
    // A side along the row it is in joins that row.
    dock(&mut layout, "new", DropZone::Beside("main", DockSide::Left));
    assert!(
        layout
            .to_string()
            .ends_with("0.125 tabs(*new),0.125 tabs(*main))")
    );
}

#[test]
fn a_pane_splits_off_from_its_own_group() {
    let mut layout = DockLayout::new(DockNode::tabs(["a", "b"]));
    dock(&mut layout, "a", DropZone::Beside("a", DockSide::Bottom));
    assert_eq!(layout.to_string(), "column(0.5 tabs(*b),0.5 tabs(*a))");
    // Alone in its group it already is where it was asked to go.
    let before = layout.clone();
    dock(&mut layout, "a", DropZone::Beside("a", DockSide::Left));
    dock(&mut layout, "a", DropZone::Tab("a"));
    assert_eq!(layout, before);
}

#[test]
fn tabs_reorder_by_index_without_the_moving_one() {
    let mut layout = DockLayout::new(DockNode::tabs(["a", "b", "c"]));
    dock(&mut layout, "a", DropZone::TabAt("a", 1));
    assert_eq!(layout.to_string(), "tabs(b,*a,c)");
    dock(&mut layout, "a", DropZone::TabAt("c", 99));
    assert_eq!(layout.to_string(), "tabs(b,c,*a)");
}

#[test]
fn impossible_moves_change_nothing() {
    let mut layout = ide();
    let before = layout.clone();
    assert_eq!(
        layout.dock("files", DropZone::Tab("closed")),
        Err(DockError::TargetNotDocked)
    );
    assert_eq!(
        layout.dock("files", DropZone::Float(rect(0., f32::NAN, 10., 10.))),
        Err(DockError::InvalidRect)
    );
    assert_eq!(layout, before);
    // A floating pane has no group to join either.
    dock(&mut layout, "lib", DropZone::Float(rect(1., 2., 30., 40.)));
    assert_eq!(
        layout.dock("files", DropZone::Tab("lib")),
        Err(DockError::TargetNotDocked)
    );
}

#[test]
fn saved_text_reads_back() {
    let mut layout = ide();
    layout.activate(&"lib");
    dock(
        &mut layout,
        "terminal",
        DropZone::Float(rect(-120., 40., 320., 200.)),
    );
    let text = layout.to_string();
    assert_eq!(
        text,
        "row(0.2 tabs(*files),0.8 tabs(main,*lib));float(-120 40 320 200 terminal)"
    );
    let known = ["files", "main", "lib", "terminal"];
    let read =
        |text: &str| DockLayout::parse(text, |name| known.into_iter().find(|known| *known == name));
    assert_eq!(read(&text), Ok(layout));
    assert_eq!(read(""), Ok(DockLayout::default()));
}

#[test]
fn a_saved_layout_without_some_panes_closes_up() {
    let text = ide().to_string();
    let layout = DockLayout::parse(&text, |name| {
        (name != "files" && name != "main").then(|| name.to_owned())
    });
    assert_eq!(
        layout.unwrap().to_string(),
        "column(0.75 tabs(*lib),0.25 tabs(*terminal))"
    );
    // `FromStr` leaves out names the type does not parse.
    let numbers: DockLayout<u8> = "tabs(1,*300,2)".parse().unwrap();
    assert_eq!(numbers.to_string(), "tabs(*1,2)");
}

#[test]
fn names_may_hold_any_character() {
    let odd = ["*a(b),c\\", "", "tab s", "é;float(", "1.5 x"];
    let mut layout = DockLayout::new(DockNode::row([
        DockNode::tabs(odd[..3].iter().map(ToString::to_string)).active(1),
        DockNode::pane(odd[3].to_owned()),
    ]));
    layout
        .dock(odd[4].to_owned(), DropZone::Float(rect(0., 0., 50., 50.)))
        .unwrap();
    assert_eq!(layout.to_string().parse(), Ok(layout));
}

#[test]
fn other_text_is_an_error_with_its_place() {
    for (text, at) in [
        ("grid(a)", 0),
        ("tabs(a", 5),
        ("tabs(*a) ", 8),
        ("row(x tabs(a))", 4),
        ("row(1 tabs(a)", 13),
        ("tabs(a);float(1 2 3 a)", 20),
    ] {
        let error = text.parse::<DockLayout<String>>().unwrap_err();
        assert_eq!(error.at, at, "{text}");
    }
    let deep = "row(1 ".repeat(100_000);
    assert!(deep.parse::<DockLayout<String>>().is_err());
}

#[test]
fn a_controller_reopens_a_pane_where_it_was() {
    let controller = DockController::new(ide());
    let shape = || controller.layout().to_string();
    let before = shape();
    for pane in ["files", "terminal"] {
        controller.toggle(pane);
        assert!(!controller.is_open(&pane));
        controller.toggle(pane);
        assert_eq!(shape(), before, "{pane}");
    }
    // A tab returns to its index and shows.
    controller.close(&"main");
    controller.open("main");
    assert_eq!(shape(), before);
    // Floating and docking back is the same.
    controller.float("files");
    assert!(controller.layout().is_floating(&"files"));
    assert!(controller.dock_back(&"files"));
    assert!(!controller.dock_back(&"files"));
    assert_eq!(shape(), before);
    // When everything it was next to is gone, it joins what is left.
    controller.close(&"files");
    for pane in ["main", "lib", "terminal"] {
        controller.close(&pane);
    }
    controller.open("other");
    controller.open("files");
    assert_eq!(shape(), "tabs(other,*files)");
    controller.reset();
    assert_eq!(shape(), before);
}

#[test]
fn a_controller_reports_changes_until_the_subscription_drops() {
    let controller = DockController::new(ide());
    let seen = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
    let subscription = controller.on_change({
        let seen = seen.clone();
        move |layout| seen.borrow_mut().push(layout.to_string())
    });
    controller.activate(&"lib");
    controller.activate(&"lib");
    controller.close(&"nothing");
    controller.dock("files", DropZone::Tab("files")).unwrap();
    assert_eq!(seen.borrow().len(), 1, "{seen:?}");
    // The callback may change the controller's layout itself.
    drop(subscription);
    controller.close(&"lib");
    assert_eq!(seen.borrow().len(), 1);
}

/// A small generator, so that a failure repeats.
struct Random(u64);

impl Random {
    fn below(&mut self, limit: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % limit as u64) as usize
    }
}

fn check(node: &DockNode<usize>, parent: Option<Axis>) {
    match node.kind() {
        DockNodeKind::Tabs { panes, active } => {
            assert!(!panes.is_empty() && *active < panes.len());
        }
        DockNodeKind::Split { axis, children } => {
            assert!(children.len() > 1);
            assert_ne!(parent, Some(*axis));
            let total: f32 = children.iter().map(DockNode::share).sum();
            assert!((total - 1.).abs() < 1e-3, "{total}");
            for child in children {
                assert!(child.share() > 0.);
                check(child, Some(*axis));
            }
        }
    }
}

#[test]
fn any_series_of_moves_keeps_the_layout_whole() {
    for seed in 1..=60 {
        let mut random = Random(0x9E37_79B9_7F4A_7C15_u64.wrapping_mul(seed));
        let controller = DockController::new(DockLayout::new(DockNode::pane(0)));
        let mut open: HashSet<usize> = [0].into();
        for step in 0..300 {
            let pane = random.below(9);
            let target = random.below(9);
            let side = DockSide::ALL[random.below(4)];
            let zone = match random.below(9) {
                0 => DropZone::Tab(target),
                1 | 2 => DropZone::TabAt(target, random.below(5)),
                3 | 4 => DropZone::Beside(target, side),
                5 => DropZone::Edge(side),
                6 => DropZone::Float(rect(target as f32, 0., 100., 100.)),
                7 => {
                    assert_eq!(controller.close(&pane), open.remove(&pane));
                    continue;
                }
                _ => {
                    controller.open(pane);
                    open.insert(pane);
                    continue;
                }
            };
            let before = controller.layout();
            match controller.dock(pane, zone) {
                Ok(()) => {
                    // The one no-op names itself without being open.
                    open.insert(pane);
                }
                Err(_) => assert_eq!(controller.layout(), before),
            }

            let layout = controller.layout();
            let panes: Vec<usize> = layout.panes().copied().collect();
            let unique: HashSet<usize> = panes.iter().copied().collect();
            assert_eq!(panes.len(), unique.len(), "seed {seed} step {step}");
            assert_eq!(unique, open, "seed {seed} step {step} {layout}");
            if let Some(root) = layout.root() {
                check(root, None);
            }
            let text = layout.to_string();
            let read: DockLayout<usize> = text.parse().unwrap();
            assert!(read.panes().eq(layout.panes()), "{text}");
            if let Some(root) = read.root() {
                check(root, None);
            }
        }
    }
}
