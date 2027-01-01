//! `Chart` driven through a runtime, with the input a user would give it.
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    time::Duration,
};

use incular_config::{Constraints, TextDirection};
use incular_controls::chart::{
    Chart, ChartAxis, ChartController, ChartData, ChartHit, ChartStyle, LegendPlacement, Series,
};
use incular_controls::theme::ControlTheme;
use incular_core::{
    Code, InputEvent, KeyboardEvent, KeyboardKey, NamedKey, Offset, PRIMARY_POINTER_BUTTON,
    PointerDeviceKind, PointerPhase, Rect, Size, time::Instant,
};
use incular_rendering::PaintCommand;
use incular_runtime::Runtime;
use incular_semantics::{Role, SemanticAction, SemanticNode, SemanticNodeId};
use incular_widgets::{Directionality, StateSetter, StatefulBuilder, Widget};

const VIEW: Size = Size {
    width: 400.0,
    height: 300.0,
};

struct Rig {
    runtime: Runtime,
    start: Instant,
    millis: u64,
}

impl Rig {
    fn new(chart: Chart) -> Self {
        Self::mount(chart.animation(Duration::ZERO).into())
    }

    fn mount(widget: Widget) -> Self {
        let root = Directionality::new(TextDirection::Ltr, widget);
        let mut rig = Self {
            runtime: Runtime::new(root.into()).unwrap(),
            start: Instant::now(),
            millis: 0,
        };
        rig.frame();
        rig
    }

    fn now(&self) -> Instant {
        self.start + Duration::from_millis(self.millis)
    }

    fn step(&mut self, millis: u64) {
        self.millis += millis;
        let now = self.now();
        self.runtime
            .run_frame_at(Constraints::tight(VIEW), now)
            .unwrap();
    }

    fn frame(&mut self) {
        // A focus request is granted in one frame and reported in the next.
        for _ in 0..3 {
            self.step(16);
        }
    }

    fn press(&mut self, key: NamedKey) {
        let code = match key {
            NamedKey::ArrowUp => Code::ArrowUp,
            NamedKey::ArrowDown => Code::ArrowDown,
            NamedKey::ArrowLeft => Code::ArrowLeft,
            NamedKey::ArrowRight => Code::ArrowRight,
            NamedKey::Home => Code::Home,
            NamedKey::End => Code::End,
            NamedKey::PageDown => Code::PageDown,
            NamedKey::PageUp => Code::PageUp,
            NamedKey::Enter => Code::Enter,
            NamedKey::Escape => Code::Escape,
            NamedKey::Tab => Code::Tab,
            other => panic!("no code for {other:?}"),
        };
        let key = KeyboardKey::Named(key);
        for event in [
            KeyboardEvent::key_down(key.clone(), code),
            KeyboardEvent::key_up(key, code),
        ] {
            let now = self.now();
            self.runtime.handle_input_at(InputEvent::Key(event), now);
        }
        self.frame();
    }

    fn pointer(&mut self, kind: PointerDeviceKind, phase: PointerPhase, position: Offset) {
        let held = phase == PointerPhase::Down
            || phase == PointerPhase::Move && kind == PointerDeviceKind::Touch;
        let now = self.now();
        self.runtime.handle_input_at(
            InputEvent::PointerWithMetadata {
                pointer: 1,
                device: 1,
                kind,
                phase,
                position,
                buttons: if held { PRIMARY_POINTER_BUTTON } else { 0 },
                button: (phase != PointerPhase::Move).then_some(PRIMARY_POINTER_BUTTON),
                sample: Default::default(),
            },
            now,
        );
        self.frame();
    }

    fn hover(&mut self, position: Offset) {
        self.pointer(PointerDeviceKind::Mouse, PointerPhase::Move, position);
    }

    fn click(&mut self, position: Offset) {
        self.hover(position);
        self.pointer(PointerDeviceKind::Mouse, PointerPhase::Down, position);
        self.pointer(PointerDeviceKind::Mouse, PointerPhase::Up, position);
    }

    fn node(&mut self, role: Role, label: &str) -> (SemanticNodeId, SemanticNode) {
        self.runtime.tree_mut().update_semantics();
        self.runtime
            .tree()
            .semantics()
            .iter()
            .find(|(_, node)| node.role == role && node.label.as_deref() == Some(label))
            .map(|(id, node)| (id, node.clone()))
            .unwrap_or_else(|| panic!("no {role:?} named {label}"))
    }

    /// What screen readers say of the point the user is on.
    fn value(&mut self, label: &str) -> String {
        self.node(Role::Image, label).1.value.unwrap_or_default()
    }

    fn painted(&mut self) -> Vec<PaintCommand> {
        self.runtime
            .tree_mut()
            .paint()
            .expanded()
            .commands()
            .to_vec()
    }

    /// The rounded rectangles in the first color of the light palette.
    fn bars(&mut self) -> Vec<Rect> {
        let blue = incular_core::Color::rgba(0x25, 0x7d, 0xe0, 255);
        self.painted()
            .into_iter()
            .filter_map(|command| match command {
                PaintCommand::RRect { rrect, brush }
                    if brush == incular_rendering::Brush::Solid(blue) =>
                {
                    Some(rrect.rect)
                }
                _ => None,
            })
            .collect()
    }
}

fn months() -> ChartAxis {
    ChartAxis::categories(["Jan", "Feb", "Mar"])
}

#[test]
fn the_keyboard_walks_along_the_points() {
    let mut rig = Rig::new(
        Chart::new([
            Series::bar("Sales", [Some(1200), None, Some(34)]),
            Series::line("Goal", [0.5, 1.25, 1000000.0]),
        ])
        .x_axis(months())
        .legend(LegendPlacement::None),
    );
    let label = "Sales, Goal";
    assert_eq!(rig.value(label), "");
    rig.press(NamedKey::Tab);
    assert_eq!(rig.value(label), "Jan: Sales 1,200, Goal 0.5");
    assert!(rig.node(Role::Image, label).1.state.focused);
    rig.press(NamedKey::ArrowRight);
    // The gap has no value to say.
    assert_eq!(rig.value(label), "Feb: Goal 1.25");
    rig.press(NamedKey::End);
    assert_eq!(rig.value(label), "Mar: Sales 34, Goal 1,000,000");
    rig.press(NamedKey::ArrowRight);
    assert_eq!(rig.value(label), "Mar: Sales 34, Goal 1,000,000");
    rig.press(NamedKey::ArrowLeft);
    rig.press(NamedKey::ArrowLeft);
    assert_eq!(rig.value(label), "Jan: Sales 1,200, Goal 0.5");
    rig.press(NamedKey::Escape);
    assert_eq!(rig.value(label), "");
}

#[test]
fn screen_readers_can_step_through_the_points() {
    let mut rig = Rig::new(
        Chart::new([Series::line("Load", [(10.0, 1.0), (20.0, 2.0)])])
            .semantic_label("Server load"),
    );
    for (action, value) in [
        (SemanticAction::Increment, "10: Load 1"),
        (SemanticAction::Increment, "20: Load 2"),
        (SemanticAction::Decrement, "10: Load 1"),
    ] {
        let (id, _) = rig.node(Role::Image, "Server load");
        assert!(rig.runtime.dispatch_semantic_action(id, action));
        rig.frame();
        assert_eq!(rig.value("Server load"), value);
        // Said aloud, unlike the values under a moving pointer.
        assert!(rig.node(Role::Image, "Server load").1.state.live_region);
    }
}

#[test]
fn the_pointer_shows_the_nearest_values_until_it_leaves() {
    let mut rig = Rig::new(Chart::new([Series::line("Load", [(0, 1), (1, 2), (2, 9)])]));
    rig.hover(Offset::new(380.0, 40.0));
    assert_eq!(rig.value("Load"), "2: Load 9");
    assert!(!rig.node(Role::Image, "Load").1.state.live_region);
    rig.hover(Offset::new(210.0, 250.0));
    assert_eq!(rig.value("Load"), "1: Load 2");
    rig.hover(Offset::new(900.0, 900.0));
    assert_eq!(rig.value("Load"), "");

    // A touch leaves the values to be read, and a second one hides them.
    let at = Offset::new(210.0, 250.0);
    for shown in ["1: Load 2", ""] {
        rig.pointer(PointerDeviceKind::Touch, PointerPhase::Down, at);
        rig.pointer(PointerDeviceKind::Touch, PointerPhase::Up, at);
        assert_eq!(rig.value("Load"), shown);
    }
}

#[test]
fn choosing_a_point_tells_where_it_was_in_the_data() {
    let hits: Rc<RefCell<Vec<ChartHit>>> = Rc::default();
    let told = hits.clone();
    // Not in the order of `x`, and one point that cannot be placed.
    let points = [(3.0, 30.0), (f64::NAN, 5.0), (1.0, 10.0), (2.0, 20.0)];
    let mut rig = Rig::new(
        Chart::new([
            Series::scatter("Trips", points),
            Series::scatter("Others", [(1.0, 28.0)]),
        ])
        .legend(LegendPlacement::None)
        .on_select(move |hit| told.borrow_mut().push(hit.clone())),
    );
    let label = "Trips, Others";
    rig.press(NamedKey::Tab);
    assert_eq!(rig.value(label), "1: Trips 10");
    rig.press(NamedKey::ArrowDown);
    assert_eq!(rig.value(label), "1: Others 28");
    rig.press(NamedKey::ArrowRight);
    rig.press(NamedKey::ArrowRight);
    assert_eq!(rig.value(label), "3: Trips 30");
    rig.press(NamedKey::Enter);
    let hit = hits.borrow_mut().remove(0);
    assert_eq!((hit.series, &*hit.name, hit.index), (0, "Trips", 0));
    assert_eq!((hit.x, hit.y), (3.0, 30.0));

    // Nothing is near the pointer, then something is.
    rig.click(Offset::new(300.0, 250.0));
    assert!(hits.borrow().is_empty());
    assert_eq!(rig.value(label), "");
    let bar = Rig::new(Chart::new([Series::bar("Sales", [5, 8])]).on_select({
        let hits = hits.clone();
        move |hit| hits.borrow_mut().push(hit.clone())
    }));
    let mut rig = bar;
    let bars = rig.bars();
    rig.click(bars[1].origin + Offset::new(4.0, 4.0));
    let hit = hits.borrow_mut().remove(0);
    assert_eq!((hit.index, hit.y), (1, 8.0));
}

#[test]
fn the_legend_hides_and_shows_series() {
    let controller = ChartController::new();
    let mut rig = Rig::new(
        Chart::new([
            Series::bar("Sales", [100, 200]),
            Series::bar("Returns", [1, 2]),
        ])
        .controller(controller.clone()),
    );
    assert_eq!(rig.bars().len(), 2 + 1, "two bars and the key");
    let (id, node) = rig.node(Role::Button, "Sales");
    assert_eq!(node.state.checked, Some(true.into()));
    assert!(
        rig.runtime
            .dispatch_semantic_action(id, SemanticAction::Activate)
    );
    rig.frame();
    assert!(!controller.is_visible("Sales"));
    assert_eq!(rig.bars().len(), 0);
    let (_, node) = rig.node(Role::Button, "Sales");
    assert_eq!(node.state.checked, Some(false.into()));
    controller.highlight(Some(0.0));
    rig.frame();
    assert_eq!(rig.value("Sales, Returns"), "0: Returns 1");
    controller.set_visible("Sales", true);
    rig.frame();
    assert_eq!(rig.value("Sales, Returns"), "0: Sales 100, Returns 1");
}

#[test]
fn charts_with_one_controller_show_the_same_place() {
    let controller = ChartController::new();
    let chart = |name: &str, points: [(f64, f64); 2]| {
        incular_widgets::Expanded::new(
            Chart::new([Series::line(name, points)])
                .animation(Duration::ZERO)
                .controller(controller.clone()),
        )
    };
    let row = incular_widgets::Row::new([
        chart("Left", [(0.0, 1.0), (10.0, 2.0)]),
        chart("Right", [(0.0, 3.0), (9.0, 4.0)]),
    ]);
    let mut rig = Rig::mount(row.into());
    rig.hover(Offset::new(180.0, 100.0));
    assert_eq!(rig.value("Left"), "10: Left 2");
    // The other axis ends before 10.
    assert_eq!(rig.value("Right"), "");
    controller.highlight(Some(6.0));
    rig.frame();
    assert_eq!(rig.value("Left"), "10: Left 2");
    assert_eq!(rig.value("Right"), "9: Right 4");
    // Only the chart that has the keyboard reads its values aloud.
    rig.press(NamedKey::Tab);
    rig.press(NamedKey::ArrowLeft);
    assert_eq!(rig.value("Right"), "0: Right 3");
    let live = |rig: &mut Rig, label| rig.node(Role::Image, label).1.state.live_region;
    assert!(live(&mut rig, "Left") && !live(&mut rig, "Right"));
}

#[test]
fn tab_goes_through_one_chart_before_the_next() {
    let chart = |label: &str| {
        incular_widgets::Expanded::new(
            Chart::new([Series::line("A", [1, 2]), Series::line("B", [2, 1])])
                .semantic_label(label),
        )
    };
    let mut rig = Rig::mount(incular_widgets::Row::new([chart("Left"), chart("Right")]).into());
    let focused = |rig: &mut Rig, label| rig.node(Role::Image, label).1.state.focused;
    for _ in 0..3 {
        rig.press(NamedKey::Tab);
    }
    assert!(focused(&mut rig, "Left") && !focused(&mut rig, "Right"));
    for _ in 0..3 {
        rig.press(NamedKey::Tab);
    }
    assert!(!focused(&mut rig, "Left") && focused(&mut rig, "Right"));
}

#[test]
fn stacked_bars_stand_on_each_other_and_keep_their_own_values() {
    let chart = |stacked| {
        Chart::new([
            Series::bar("A", [30.0, 10.0]),
            Series::bar("B", [(0.0, 20.0), (1.0, -5.0)]),
        ])
        .stacked(stacked)
        .legend(LegendPlacement::None)
    };
    let mut rig = Rig::new(chart(false));
    let beside = rig.bars();
    let mut rig = Rig::new(chart(true));
    let on_top = rig.bars();
    // 30 of 50 is lower than 30 of 30.
    assert!(on_top[0].size.height < beside[0].size.height);
    rig.press(NamedKey::Tab);
    assert_eq!(rig.value("A, B"), "0: A 30, B 20");
}

#[test]
fn moments_are_written_as_dates() {
    // 2026-02-28 23:00 and an hour later, in UTC.
    let points = [(1_772_319_600.0, 1), (1_772_323_200.0, 2)];
    let chart = |axis| Chart::new([Series::line("Load", points)]).x_axis(axis);
    let mut rig = Rig::new(chart(ChartAxis::time()));
    rig.press(NamedKey::Tab);
    assert_eq!(rig.value("Load"), "2026-02-28 23:00: Load 1");
    rig.press(NamedKey::ArrowRight);
    assert_eq!(rig.value("Load"), "2026-03-01: Load 2");
    let mut rig = Rig::new(chart(ChartAxis::time().utc_offset(330)));
    rig.press(NamedKey::Tab);
    assert_eq!(rig.value("Load"), "2026-03-01 04:30: Load 1");
}

/// The corners of the longest line in the picture.
fn line_points(rig: &mut Rig) -> Vec<Offset> {
    rig.painted()
        .iter()
        .filter_map(|command| match command {
            PaintCommand::StrokePath { path, .. } => Some(path),
            _ => None,
        })
        .map(|path| {
            path.bez_path()
                .elements()
                .iter()
                .filter_map(|element| element.end_point())
                .map(|at| Offset::new(at.x as f32, at.y as f32))
                .collect::<Vec<_>>()
        })
        .max_by_key(Vec::len)
        .unwrap()
}

#[test]
fn a_long_line_costs_as_much_as_the_chart_is_wide_and_keeps_its_extremes() {
    let spike = 654_321;
    let data: ChartData = (0..1_000_000)
        .map(|index| {
            if index == spike {
                1000.0
            } else {
                f64::from(index % 10)
            }
        })
        .collect();
    let mut rig = Rig::new(Chart::new([Series::line("Load", &data)]));
    let points = line_points(&mut rig);
    assert!(points.len() <= 4 * VIEW.width as usize, "{}", points.len());
    let top = points.iter().map(|at| at.y).fold(f32::INFINITY, f32::min);
    let bottom = points.iter().map(|at| at.y).fold(0.0, f32::max);
    let at = points.iter().find(|at| at.y == top).unwrap();
    // 1000 is at the top of the axis and 0 at its foot.
    assert!(bottom - top > 200.0);
    let part = (at.x - points[0].x) / (points[points.len() - 1].x - points[0].x);
    assert!((part - 0.654_321).abs() < 0.01, "{part}");

    // The vertical axis follows the part that is shown.
    let mut rig = Rig::new(
        Chart::new([Series::line("Load", &data)]).x_axis(ChartAxis::new().min(100.0).max(120.0)),
    );
    let points = line_points(&mut rig);
    let top = points.iter().map(|at| at.y).fold(f32::INFINITY, f32::min);
    assert!(top < 60.0, "{top}");
    rig.press(NamedKey::Tab);
    assert_eq!(rig.value("Load"), "100: Load 0");
    rig.press(NamedKey::End);
    assert_eq!(rig.value("Load"), "120: Load 0");
}

#[test]
fn the_keyboard_goes_on_by_pixels_where_points_are_dense() {
    let data: ChartData = (0..1_000_000).map(|index| index % 7).collect();
    let mut rig = Rig::new(Chart::new([Series::line("Load", data)]));
    let controller = |rig: &mut Rig| {
        let value = rig.value("Load");
        let x = value.split(':').next().unwrap().replace(',', "");
        x.parse::<f64>().unwrap()
    };
    rig.press(NamedKey::Tab);
    rig.press(NamedKey::ArrowRight);
    let step = controller(&mut rig);
    assert!((2000.0..4000.0).contains(&step), "{step}");
    rig.press(NamedKey::PageDown);
    assert!(controller(&mut rig) > 100_000.0);
}

#[test]
fn bars_grow_and_then_move_to_new_values() {
    let value = Rc::new(Cell::new(100.0));
    let setter: Rc<RefCell<Option<StateSetter>>> = Rc::default();
    let (shown, slot) = (value.clone(), setter.clone());
    let widget = StatefulBuilder::new(move |_, set: StateSetter| {
        slot.replace(Some(set));
        Chart::new([Series::bar("Sales", [shown.get(), 100.0])])
            .animation(Duration::from_millis(400))
            .into()
    });
    let mut rig = Rig::mount(widget.into());
    let height = |rig: &mut Rig| rig.bars().first().map_or(0.0, |bar| bar.size.height);
    let early = height(&mut rig);
    rig.step(100);
    let later = height(&mut rig);
    rig.step(400);
    let full = height(&mut rig);
    assert!(early < later && later < full, "{early} {later} {full}");
    rig.step(400);
    assert_eq!(height(&mut rig), full);

    let set = |rig: &mut Rig, to| {
        assert!(
            setter
                .borrow()
                .as_ref()
                .unwrap()
                .set_state(|| value.set(to))
        );
        rig.step(16);
    };
    set(&mut rig, 50.0);
    rig.step(100);
    let between = height(&mut rig);
    assert!(between < full && between > full / 2.0, "{between}");
    rig.step(400);
    let half = height(&mut rig);
    assert!((half - full / 2.0).abs() < 1.0);
    // The same values again are no reason to move.
    set(&mut rig, 50.0);
    rig.step(50);
    assert_eq!(height(&mut rig), half);
}

#[test]
fn odd_data_does_not_panic() {
    let none: [f64; 0] = [];
    for series in [
        vec![],
        vec![Series::line("Empty", none)],
        vec![Series::area("Gaps", [None::<f64>, None])],
        vec![Series::bar("One", [7])],
        vec![Series::line(
            "Infinite",
            [f64::INFINITY, 1.0, f64::NEG_INFINITY],
        )],
        vec![Series::scatter("Huge", [(1e300, -1e300), (-1e300, 1e300)])],
        vec![Series::line("Tiny", [(0.0, 1e-300), (1e-300, 0.0)])],
        vec![Series::line("Same", [(5, 5), (5, 5), (5, 6)])],
        vec![Series::line("Gap first", [(5, None), (5, Some(1))])],
        vec![Series::bar(
            "Widest",
            [(f64::MIN, f64::MIN), (f64::MAX, f64::MAX)],
        )],
    ] {
        for stacked in [false, true] {
            let mut rig = Rig::new(Chart::new(series.clone()).stacked(stacked));
            rig.hover(Offset::new(200.0, 150.0));
            for key in [
                NamedKey::Tab,
                NamedKey::ArrowRight,
                NamedKey::PageUp,
                NamedKey::End,
            ] {
                rig.press(key);
            }
        }
    }
    for never in [8e23, f64::MAX] {
        let mut rig = Rig::new(
            Chart::new([Series::line("Until", [(0.0, 1), (never, 2)])]).x_axis(ChartAxis::time()),
        );
        rig.press(NamedKey::Tab);
        rig.press(NamedKey::End);
    }
    let mut rig = Rig::new(
        Chart::new([Series::bar("Sales", [1, 2])])
            .y_axis(ChartAxis::new().min(5.0).max(-5.0))
            .x_axis(ChartAxis::categories(Vec::<String>::new())),
    );
    rig.frame();
}

#[test]
fn a_gap_does_not_hide_a_value_at_the_same_place() {
    let mut rig = Rig::new(Chart::new([Series::line(
        "Load",
        [(5.0, None), (5.0, Some(1.0))],
    )]));
    rig.hover(Offset::new(200.0, 150.0));
    assert_eq!(rig.value("Load"), "5: Load 1");
}

#[test]
fn a_time_axis_can_be_shorter_than_a_second() {
    let start = 1_767_225_600.0;
    for length in [1.0, 0.01] {
        let points = [(start, 1), (start + length, 2)];
        let mut rig =
            Rig::new(Chart::new([Series::line("Load", points)]).x_axis(ChartAxis::time()));
        let line = line_points(&mut rig);
        assert!(line[1].x - line[0].x > 300.0, "{line:?}");
        rig.press(NamedKey::Tab);
        assert_eq!(rig.value("Load"), "2026-01-01: Load 1");
        rig.press(NamedKey::End);
        let last = rig.value("Load");
        if length == 1.0 {
            assert!(last.starts_with("2026-01-01 00:00:01.0"), "{last}");
        } else {
            assert!(last.starts_with("2026-01-01 00:00:00.0100"), "{last}");
        }
    }
    // A single moment gets a minute, not years.
    let mut rig =
        Rig::new(Chart::new([Series::bar("Load", [(start, 1)])]).x_axis(ChartAxis::time()));
    rig.press(NamedKey::Tab);
    assert_eq!(rig.value("Load"), "2026-01-01: Load 1");
    assert!(rig.bars()[0].size.width > 10.0);
}

#[test]
fn steps_go_on_after_the_axis_has_moved() {
    let from = Rc::new(Cell::new(0.0));
    let setter: Rc<RefCell<Option<StateSetter>>> = Rc::default();
    let (shown, slot) = (from.clone(), setter.clone());
    let data: ChartData = (0..100).collect();
    let mut rig = Rig::mount(
        StatefulBuilder::new(move |_, set: StateSetter| {
            slot.replace(Some(set));
            Chart::new([Series::line("Load", &data)])
                .animation(Duration::ZERO)
                .x_axis(ChartAxis::new().min(shown.get()).max(shown.get() + 10.0))
                .into()
        })
        .into(),
    );
    let step = |rig: &mut Rig, action| {
        let (id, _) = rig.node(Role::Image, "Load");
        assert!(rig.runtime.dispatch_semantic_action(id, action));
        rig.frame();
        rig.value("Load")
    };
    let go = |rig: &mut Rig, to| {
        let set = setter.borrow().clone().unwrap();
        assert!(set.set_state(|| from.set(to)));
        rig.frame();
    };
    assert_eq!(step(&mut rig, SemanticAction::Increment), "0: Load 0");
    assert_eq!(step(&mut rig, SemanticAction::Increment), "1: Load 1");
    go(&mut rig, 50.0);
    assert_eq!(rig.value("Load"), "");
    assert_eq!(step(&mut rig, SemanticAction::Increment), "50: Load 50");
    go(&mut rig, 20.0);
    assert_eq!(step(&mut rig, SemanticAction::Increment), "30: Load 30");
    assert_eq!(step(&mut rig, SemanticAction::Decrement), "29: Load 29");
}

#[test]
fn the_chosen_series_is_said_first_and_marked() {
    let mut rig = Rig::new(Chart::new([
        Series::bar("Sales", [1, 2]),
        Series::bar("Costs", [3, 4]),
    ]));
    let label = "Sales, Costs";
    let borders = |rig: &mut Rig| {
        let painted = rig.painted();
        let is_border = |command: &&PaintCommand| matches!(command, PaintCommand::Border { .. });
        painted.iter().filter(is_border).count()
    };
    for _ in 0..3 {
        rig.press(NamedKey::Tab);
    }
    assert_eq!(rig.value(label), "0: Sales 1, Costs 3");
    let before = borders(&mut rig);
    rig.press(NamedKey::ArrowDown);
    assert_eq!(rig.value(label), "0: Costs 3, Sales 1");
    assert_eq!(borders(&mut rig), before + 1);
    rig.press(NamedKey::End);
    assert_eq!(rig.value(label), "1: Costs 4, Sales 2");
    rig.press(NamedKey::ArrowUp);
    assert_eq!(rig.value(label), "1: Sales 2, Costs 4");
}

#[test]
fn bars_stay_visible_beside_two_almost_equal_places() {
    for third in [0.3, 0.1 + 0.2] {
        let points = [(0.0, 5), (0.3, 7), (third, 6), (0.6, 4), (0.9, 4)];
        let mut rig = Rig::new(Chart::new([Series::bar("Sales", points)]));
        assert!(rig.bars().iter().all(|bar| bar.size.width > 15.0));
    }
    // Three hundred bars side by side, too thin for a pixel each.
    let values = || (0..300).map(|_| 5);
    let mut rig = Rig::new(Chart::new([
        Series::bar("A", ChartData::new(values())),
        Series::bar("B", ChartData::new(values().map(|y| y * 2))),
    ]));
    assert!(rig.bars().iter().all(|bar| bar.size.width >= 1.0));
}

#[test]
fn a_click_chooses_the_bar_it_is_on() {
    let hits: Rc<RefCell<Vec<ChartHit>>> = Rc::default();
    let told = hits.clone();
    let style = ChartStyle {
        max_bar_width: 60.0,
        ..ChartStyle::from_theme(&ControlTheme::light())
    };
    let blue = incular_core::Color::rgba(0x25, 0x7d, 0xe0, 255);
    let mut rig = Rig::new(
        Chart::new(["A", "B", "C"].map(|name| Series::bar(name, [5]).color(blue)))
            .legend(LegendPlacement::None)
            .style(style)
            .on_select(move |hit| told.borrow_mut().push(hit.clone())),
    );
    let bars = rig.bars();
    assert_eq!(bars.len(), 3);
    for (series, bar) in bars.iter().enumerate() {
        for x in [2.0, bar.size.width - 2.0] {
            rig.click(bar.origin + Offset::new(x, 20.0));
            assert_eq!(hits.borrow_mut().remove(0).series, series);
        }
    }
}

#[test]
fn dense_bars_of_two_series_both_show() {
    let low = ChartData::new((0..2000).map(|_| 1));
    let high = ChartData::new((0..2000).map(|_| 9));
    let fills = |series: [Series; 2]| {
        let mut rig = Rig::new(Chart::new(series));
        let painted = rig.painted();
        let fills = painted.iter().filter_map(|command| match command {
            PaintCommand::FillPath { path, .. } => Some(path.bounds().unwrap().size.height),
            _ => None,
        });
        fills.collect::<Vec<f32>>()
    };
    for series in [
        [Series::bar("A", &low), Series::bar("B", &high)],
        [Series::bar("A", &high), Series::bar("B", &low)],
    ] {
        let heights = fills(series);
        assert_eq!(heights.len(), 2);
        assert!(heights[0] > heights[1], "{heights:?}");
    }
}

#[test]
fn stacked_areas_go_straight_on_between_their_points() {
    let area = |series: [Series; 2]| {
        let mut rig = Rig::new(Chart::new(series).stacked(true));
        let painted = rig.painted();
        // The surface line on top of each area.
        let lines = painted.iter().filter_map(|command| match command {
            PaintCommand::StrokePath { path, .. } => {
                let points = path.bez_path().elements().iter();
                Some(points.map(|at| at.end_point().unwrap().y).collect())
            }
            _ => None,
        });
        lines.collect::<Vec<Vec<f64>>>()
    };
    // The same flat areas, once with points in different places.
    let lines = area([
        Series::area("A", [(0, 2), (2, 2), (4, 2)]),
        Series::area("B", [(0, 2), (1, 2), (3, 2), (4, 2)]),
    ]);
    assert_eq!(lines.len(), 2);
    for line in &lines {
        assert_eq!(line.len(), 5);
        assert!(line.iter().all(|y| (y - line[0]).abs() < 0.01), "{line:?}");
    }
    // The area with a gap is not drawn there, and the other does not fall.
    let lines = area([
        Series::area("A", [Some(2), Some(2), None, Some(2), Some(2)]),
        Series::area("B", [2, 2, 2, 2, 2]),
    ]);
    assert_eq!(lines[0].len(), 4);
    assert_eq!(lines[1].len(), 5);
    assert!(lines[1].iter().all(|y| (y - lines[1][0]).abs() < 0.01));
}

#[test]
fn a_finger_that_scrolls_the_page_leaves_no_values_behind() {
    let mut rig = Rig::new(Chart::new([Series::line("Load", [1, 2, 3])]));
    let touch = PointerDeviceKind::Touch;
    let at = Offset::new(200.0, 150.0);
    rig.pointer(touch, PointerPhase::Down, at);
    assert_ne!(rig.value("Load"), "");
    rig.pointer(touch, PointerPhase::Move, at - Offset::new(5.0, 40.0));
    assert_eq!(rig.value("Load"), "");
    rig.pointer(touch, PointerPhase::Up, at - Offset::new(5.0, 40.0));
    assert_eq!(rig.value("Load"), "");
    // One that goes along the chart reads it.
    rig.pointer(touch, PointerPhase::Down, at);
    rig.pointer(touch, PointerPhase::Move, at + Offset::new(140.0, 30.0));
    rig.pointer(touch, PointerPhase::Up, at + Offset::new(140.0, 30.0));
    assert_eq!(rig.value("Load"), "2: Load 3");
}

#[test]
fn arrows_start_from_the_mark_that_is_shown() {
    let controller = ChartController::new();
    let points: Vec<(i32, i32)> = (0..10).map(|x| (x * 10, x)).collect();
    let mut rig =
        Rig::new(Chart::new([Series::scatter("Trips", points)]).controller(controller.clone()));
    controller.highlight(Some(52.0));
    rig.press(NamedKey::Tab);
    assert_eq!(rig.value("Trips"), "50: Trips 5");
    rig.press(NamedKey::ArrowRight);
    assert_eq!(rig.value("Trips"), "60: Trips 6");
}

#[test]
fn the_vertical_axis_follows_a_line_between_two_points() {
    let mut rig = Rig::new(
        Chart::new([Series::line("Load", [(0, 1000), (100, 2000)])])
            .x_axis(ChartAxis::new().min(40.0).max(60.0)),
    );
    let line = line_points(&mut rig);
    let slope = (line[0].y - line[1].y) / (line[1].x - line[0].x);
    // 200 of the values over the width of the chart fill most of its height.
    assert!(slope * 350.0 > 100.0, "{line:?}");
}

#[test]
fn very_small_numbers_are_not_written_as_zero() {
    let mut rig = Rig::new(Chart::new([Series::line("Charge", [4e-13, 2.5e-13])]));
    rig.press(NamedKey::Tab);
    assert_eq!(rig.value("Charge"), "0: Charge 4e-13");
}

#[test]
fn a_long_gap_leaves_the_axis_alone() {
    let data: ChartData = (0..100_000)
        .map(|index| (!(20_000..60_000).contains(&index)).then_some(index % 10))
        .collect();
    let mut rig = Rig::new(Chart::new([Series::line("Load", data)]));
    let line = line_points(&mut rig);
    let top = line.iter().map(|at| at.y).fold(f32::INFINITY, f32::min);
    let bottom = line.iter().map(|at| at.y).fold(0.0, f32::max);
    assert!(bottom - top > 150.0, "{top} {bottom}");
}

#[test]
fn negative_numbers_keep_their_sign_in_front_in_right_to_left_text() {
    let mut glyphs = [TextDirection::Ltr, TextDirection::Rtl].map(|direction| {
        let chart = Chart::new([Series::line("Profit", [-5, -10])]).animation(Duration::ZERO);
        let mut rig = Rig::mount(Directionality::new(direction, chart).into());
        rig.hover(Offset::new(60.0, 100.0));
        let runs = rig
            .painted()
            .into_iter()
            .filter_map(|command| match command {
                PaintCommand::GlyphRun { run, .. } => {
                    Some(run.glyphs.iter().map(|glyph| glyph.id).collect::<Vec<_>>())
                }
                _ => None,
            });
        // Only what belongs to numbers: a name has more glyphs.
        let mut runs: Vec<_> = runs.filter(|run| run.len() <= 3).collect();
        runs.sort();
        runs
    });
    let right_to_left = glyphs[1].split_off(0);
    assert!(glyphs[0].len() > 4);
    assert_eq!(glyphs[0], right_to_left);
}
