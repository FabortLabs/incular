//! Catalog components that move: expansion and the time picker's dial.

use std::{
    cell::Cell,
    rc::Rc,
    time::{Duration, Instant},
};

use incular_config::{Constraints, TextDirection};
use incular_core::{InputEvent, Offset, PointerPhase, Size};
use incular_material::{
    ExpansionPanel, ExpansionPanelList, ExpansionTile, ExpansionTileController,
    NavigationBar, NavigationDestination, Theme, ThemeData,
    TimeOfDay, TimePickerDialog,
};
use incular_rendering::{Brush, PaintCommand};
use incular_runtime::Runtime;
use incular_semantics::SemanticAction;
use incular_widgets::{
    Column, CrossAxisAlignment, Directionality, SizedBox, Text, Widget,
    internal::{ElementId, WidgetTree},
};

fn themed(widget: impl Into<Widget>) -> Widget {
    Directionality::new(
        TextDirection::Ltr,
        Theme::new(ThemeData::light(), widget.into()),
    )
    .into()
}

/// A tree whose frames come at chosen times.
struct Clocked {
    tree: WidgetTree,
    root: ElementId,
    start: Instant,
}

impl Clocked {
    fn new(widget: impl Into<Widget>) -> Self {
        let mut tree = WidgetTree::new();
        let root = tree.mount(themed(widget)).expect("mount");
        let mut clocked = Self {
            tree,
            root,
            start: Instant::now(),
        };
        clocked.height_at(0);
        clocked
    }

    /// The height of the widget `millis` after the start.
    fn height_at(&mut self, millis: u64) -> f32 {
        self.tree
            .update_compositor(self.start + Duration::from_millis(millis))
            .expect("compositor");
        self.tree
            .layout(Constraints::loose(Size::new(400., 900.)))
            .expect("layout");
        self.tree
            .element_bounds(self.root)
            .expect("bounds")
            .size
            .height
    }
}

fn near(a: f32, b: f32) -> bool {
    (a - b).abs() < 0.5
}

#[test]
fn an_expansion_tile_grows_and_shrinks_with_flutters_curve() {
    let controller = ExpansionTileController::new();
    let mut clocked = Clocked::new(
        ExpansionTile::text("More")
            .children([SizedBox::square(100.)])
            .controller(controller.clone()),
    );
    let closed = clocked.height_at(0);
    controller.expand();
    // One frame builds the tile and the next starts the clock.
    clocked.height_at(0);
    assert!(near(clocked.height_at(16), closed));
    let halfway = clocked.height_at(116) - closed;
    // `Curves.easeIn` at 0.5.
    assert!(near(halfway, 31.5), "{halfway}");
    assert!(near(clocked.height_at(300), closed + 100.));
    controller.collapse();
    clocked.height_at(300);
    clocked.height_at(316);
    let shrinking = clocked.height_at(416) - closed;
    assert!(near(shrinking, 31.5), "{shrinking}");
    assert!(near(clocked.height_at(600), closed));
}

#[test]
fn an_expansion_tile_stays_open_when_the_page_rebuilds() {
    let tile = || {
        ExpansionTile::text("More")
            .initially_expanded(true)
            .children([SizedBox::square(100.)])
    };
    let mut clocked = Clocked::new(tile());
    let open = clocked.height_at(0);
    let root = clocked.root;
    clocked
        .tree
        .update(root, themed(tile().initially_expanded(false)))
        .expect("update");
    assert!(near(clocked.height_at(1_000), open));
}

#[test]
fn an_expansion_panel_grows_to_its_body_and_moves_apart() {
    let list = |open: bool| {
        ExpansionPanelList::new([
            ExpansionPanel::new(|_| Text::new("One").into(), SizedBox::square(100.))
                .is_expanded(open),
            ExpansionPanel::new(|_| Text::new("Two").into(), SizedBox::square(100.)),
        ])
        .expanded_header_padding(incular_config::EdgeInsets::zero())
    };
    let mut clocked = Clocked::new(list(false));
    let closed = clocked.height_at(0);
    let root = clocked.root;
    clocked
        .tree
        .update(root, themed(list(true)))
        .expect("update");
    clocked.height_at(0);
    clocked.height_at(16);
    let halfway = clocked.height_at(116) - closed;
    assert!(halfway > 20. && halfway < 114., "{halfway}");
    clocked.height_at(400);
    // The body, and a gap of 16 in place of the 1 px divider.
    let open = clocked.height_at(600) - closed;
    assert!(near(open, 115.), "{open}");
}

/// A time picker at the top left of a window, with the time it confirmed.
struct Picker {
    runtime: Runtime,
    confirmed: Rc<Cell<Option<TimeOfDay>>>,
}

impl Picker {
    /// The middle of the dial: 24 + 16 + 20 of help text, 80 of fields and
    /// 36 of space above a disc of 256 in a dialog 328 wide.
    const CENTER: Offset = Offset::new(164., 304.);

    fn new(dialog: TimePickerDialog) -> Self {
        let confirmed = Rc::new(Cell::new(None));
        let dialog = dialog.on_confirm({
            let confirmed = confirmed.clone();
            move |time| confirmed.set(Some(time))
        });
        let page = Column::new([dialog]).cross_axis_alignment(CrossAxisAlignment::Start);
        let mut picker = Self {
            runtime: Runtime::new(themed(page)).expect("mount"),
            confirmed,
        };
        picker.frame();
        picker
    }

    fn frame(&mut self) {
        self.runtime
            .run_frame(Constraints::tight(Size::new(400., 900.)))
            .expect("frame");
    }

    /// Presses at a time on a clock's face of twelve hours, `radius` from its
    /// middle, passes the others and lets go.
    fn drag(&mut self, hours: &[f32], radius: f32) {
        let at = |hour: f32| {
            let (sin, cos) = (hour / 12. * std::f32::consts::TAU).sin_cos();
            Self::CENTER + Offset::new(radius * sin, -radius * cos)
        };
        let mut send = |phase, hour| {
            let _ = self.runtime.handle_input(InputEvent::Pointer {
                phase,
                position: at(hour),
            });
            self.runtime
                .run_frame(Constraints::tight(Size::new(400., 900.)))
                .expect("frame");
        };
        send(PointerPhase::Down, hours[0]);
        for hour in &hours[1..] {
            send(PointerPhase::Move, *hour);
        }
        send(PointerPhase::Up, *hours.last().expect("a place to press"));
    }

    fn activate(&mut self, label: &str) {
        let node = self
            .runtime
            .tree()
            .semantics()
            .iter()
            .find_map(|(id, node)| (node.label.as_deref() == Some(label)).then_some(id))
            .unwrap_or_else(|| panic!("no {label}"));
        assert!(
            self.runtime
                .dispatch_semantic_action(node, SemanticAction::Activate)
        );
        self.frame();
    }

    fn confirm(&mut self) -> TimeOfDay {
        self.activate("OK");
        self.confirmed.get().expect("a time")
    }
}

#[test]
fn the_dial_takes_an_hour_and_then_any_minute() {
    let mut picker = Picker::new(TimePickerDialog::new(TimeOfDay::new(14, 0)));
    picker.drag(&[5.1], 100.);
    // The minutes: a tap finds the nearest label, a drag every minute.
    picker.drag(&[3.1], 100.);
    assert_eq!(picker.confirm(), TimeOfDay::new(17, 15));
    picker.drag(&[3., 5., 6.6], 60.);
    assert_eq!(picker.confirm(), TimeOfDay::new(17, 33));
}

#[test]
fn a_24_hour_dial_has_the_afternoon_on_an_inner_ring() {
    let picker =
        || Picker::new(TimePickerDialog::new(TimeOfDay::new(9, 0)).always_use_24_hour_format(true));
    let mut outer = picker();
    outer.drag(&[4.], 100.);
    assert_eq!(outer.confirm(), TimeOfDay::new(4, 0));
    let mut inner = picker();
    inner.drag(&[4.], 72.);
    assert_eq!(inner.confirm(), TimeOfDay::new(16, 0));
}

#[test]
fn the_labels_of_the_dial_are_buttons_to_a_screen_reader() {
    let mut picker = Picker::new(TimePickerDialog::new(TimeOfDay::new(9, 30)));
    picker.activate("4");
    picker.activate("55");
    assert_eq!(picker.confirm(), TimeOfDay::new(4, 55));
}

#[test]
fn a_press_beside_a_destination_moves_the_pill_there() {
    let size = Size::new(400., 80.);
    let selected = Rc::new(Cell::new(0));
    let changed = Rc::new(Cell::new(0));
    let bar = Widget::stateful_builder(changed.clone(), {
        let selected = selected.clone();
        move |_| {
            let (selected, changed) = (selected.clone(), changed.clone());
            NavigationBar::new(
                ["Home", "Saved"].map(|label| NavigationDestination::new(Text::new("+"), label)),
            )
            .selected_index(selected.get())
            .on_destination_selected(move |index| {
                selected.set(index);
                changed.set(changed.get() + 1);
            })
            .into()
        }
    });
    let mut runtime = Runtime::new(themed(bar)).expect("mount");
    let start = Instant::now();
    let pill = ThemeData::light().core().color_scheme.secondary_container;
    // How wide the pill of either destination is drawn.
    let widths = |runtime: &mut Runtime, millis| {
        runtime
            .run_frame_at(
                Constraints::tight(size),
                start + Duration::from_millis(millis),
            )
            .expect("frame");
        let mut scales = vec![1.];
        let mut widths = Vec::new();
        for command in runtime.tree_mut().paint().expanded().commands() {
            match command {
                PaintCommand::PushTransform { transform } => {
                    let along = transform.transform_point(Offset::new(1., 0.))
                        - transform.transform_point(Offset::ZERO);
                    scales.push(along.x * scales.last().expect("a scale"));
                }
                PaintCommand::PopTransform => drop(scales.pop()),
                PaintCommand::RRect { rrect, brush } if *brush == Brush::Solid(pill) => {
                    widths.push(rrect.rect.size.width * scales.last().expect("a scale"));
                }
                _ => {}
            }
        }
        widths
    };
    assert_eq!(widths(&mut runtime, 0), [64.]);
    // The far corner of the second half, away from its icon and label.
    for phase in [PointerPhase::Down, PointerPhase::Up] {
        let position = Offset::new(395., 75.);
        let _ = runtime.handle_input(InputEvent::Pointer { phase, position });
    }
    assert_eq!(selected.get(), 1);
    widths(&mut runtime, 10);
    widths(&mut runtime, 20);
    let halfway = widths(&mut runtime, 120);
    let growing = *halfway.last().expect("the new pill");
    assert!(growing > 0.4 * 64. && growing < 64., "{halfway:?}");
    widths(&mut runtime, 700);
    assert_eq!(widths(&mut runtime, 1_300), [64.]);
}
