//! Flutter's Material `Tooltip`: no wait, 1.5 s shown after a long press, a
//! fade, 4 px corners and, on desktop, a 24 px minimum height. Buttons show
//! their tooltips with it.

use std::{cell::Cell, rc::Rc, time::Duration};

use incular_config::{Constraints, TextDirection};
use incular_core::{
    Color, InputEvent, Offset, PRIMARY_POINTER_BUTTON, PointerDeviceKind, PointerPhase,
    PointerSampleMetadata, Size, time::Instant,
};
use incular_material::{
    FloatingActionButton, IconButton, Icons, PopupMenuButton, PopupMenuEntry, PopupMenuItem, Theme,
    ThemeData, Tooltip,
};
use incular_rendering::{Brush, DisplayList, PaintCommand};
use incular_runtime::{Application, Runtime};
use incular_widgets::{Center, Directionality, SizedBox, Text, Widget, internal::ActionSurface};

#[test]
fn durations() {
    let tooltip = Tooltip::new("Hint", Widget::box_(Size::new(10., 10.), Color::WHITE));
    assert_eq!(tooltip.wait_duration_value(), Duration::ZERO);
    assert_eq!(tooltip.show_duration_value(), Duration::from_millis(1_500));
    assert_eq!(tooltip.exit_duration_value(), Duration::from_millis(100));
}

/// A page of 400 by 400 with a mouse.
struct Page {
    runtime: Runtime,
    start: Instant,
}

fn themed(theme: ThemeData, child: impl Into<Widget>) -> Widget {
    let page = Directionality::new(TextDirection::Ltr, Center::new(child));
    Theme::new(theme, page).into()
}

impl Page {
    fn new(theme: ThemeData, child: impl Into<Widget>) -> Self {
        let mut page = Self {
            runtime: Runtime::new(themed(theme, child)).expect("mounts"),
            start: Instant::now(),
        };
        page.frame(0);
        page
    }

    fn frame(&mut self, ms: u64) -> DisplayList {
        let time = self.start + Duration::from_millis(ms);
        self.runtime
            .run_frame_at(Constraints::tight(Size::new(400., 400.)), time)
            .expect("frame")
            .0
    }

    fn hover(&mut self, position: Offset, ms: u64) {
        let _ = self.runtime.handle_input_at(
            InputEvent::PointerWithMetadata {
                pointer: 1,
                device: 1,
                kind: PointerDeviceKind::Mouse,
                buttons: 0,
                button: None,
                sample: PointerSampleMetadata::EMPTY,
                phase: PointerPhase::Move,
                position,
            },
            self.start + Duration::from_millis(ms),
        );
        self.frame(ms);
    }

    fn open(&self) -> bool {
        !self.runtime.tree().transient_surfaces().is_empty()
    }
}

const MIDDLE: Offset = Offset::new(200., 200.);

fn anchor() -> Widget {
    SizedBox::square(40.).into()
}

fn solid(brush: &Brush) -> Color {
    match brush {
        Brush::Solid(color) => *color,
        _ => panic!("{brush:?}"),
    }
}

fn popup_box(page: &mut Page) -> (f32, Color) {
    page.hover(MIDDLE, 10);
    page.frame(20);
    let list = page.frame(400).expanded();
    list.commands()
        .iter()
        .find_map(|command| match command {
            PaintCommand::RRect { rrect, brush } if rrect.radii.top_left == 4. => {
                Some((rrect.rect.size.height, solid(brush)))
            }
            _ => None,
        })
        .expect("a box with 4 px corners")
}

#[test]
fn the_box_has_the_colours_of_the_theme() {
    let mut light = Page::new(ThemeData::light(), Tooltip::new("Hint", anchor()));
    let (height, color) = popup_box(&mut light);
    assert!(height >= 24., "{height}");
    assert_eq!(color, Color::rgba(97, 97, 97, 230));
    let mut dark = Page::new(ThemeData::dark(), Tooltip::new("Hint", anchor()));
    assert_eq!(popup_box(&mut dark).1, Color::rgba(255, 255, 255, 230));
}

#[test]
fn a_mouse_over_a_button_shows_its_tooltip_until_it_leaves() {
    let buttons: [Widget; 3] = [
        IconButton::new(Icons::ADD).tooltip("Add").into(),
        FloatingActionButton::new(Icons::ADD).tooltip("Add").into(),
        PopupMenuButton::new(Vec::<PopupMenuEntry<u8>>::new).into(),
    ];
    for button in buttons {
        let mut page = Page::new(ThemeData::light(), button);
        assert!(!page.open());
        page.hover(MIDDLE, 10);
        page.frame(20);
        assert!(page.open());
        page.hover(Offset::new(5., 5.), 500);
        page.frame(610);
        page.frame(1_000);
        page.frame(1_010);
        assert!(!page.open());
    }
}

/// Opening the menu puts its barrier over the button, so the mouse is no
/// longer on it.
#[test]
fn an_open_menu_takes_the_place_of_the_tooltip_of_its_button() {
    let item = || {
        vec![PopupMenuEntry::from(
            PopupMenuItem::new(Text::new("One")).value(1_u8),
        )]
    };
    let mut page = Page::new(ThemeData::light(), PopupMenuButton::new(item));
    page.hover(MIDDLE, 10);
    page.frame(200);
    let shown = |page: &Page, label: &str| {
        let nodes = page.runtime.tree().semantics();
        let mut nodes = nodes.iter();
        nodes.any(|(_, node)| node.label.as_deref() == Some(label))
    };
    assert_eq!(page.runtime.tree().transient_surfaces().len(), 1);
    for (phase, ms) in [(PointerPhase::Down, 300), (PointerPhase::Up, 350)] {
        let event = InputEvent::PointerWithMetadata {
            pointer: 1,
            device: 1,
            kind: PointerDeviceKind::Mouse,
            buttons: u32::from(phase == PointerPhase::Down),
            button: Some(PRIMARY_POINTER_BUTTON),
            sample: PointerSampleMetadata::EMPTY,
            phase,
            position: MIDDLE,
        };
        let time = page.start + Duration::from_millis(ms);
        let _ = page.runtime.handle_input_at(event, time);
        page.frame(ms);
    }
    for ms in [400, 600, 800, 1_000, 1_020] {
        page.frame(ms);
    }
    assert!(shown(&page, "One"));
    assert_eq!(page.runtime.tree().transient_surfaces().len(), 1);
}

#[test]
fn a_rebuild_leaves_an_open_tooltip_open() {
    let mut page = Page::new(ThemeData::light(), Tooltip::new("Hint", anchor()));
    page.hover(MIDDLE, 10);
    page.frame(200);
    let root = page.runtime.tree().root().unwrap();
    let again = themed(ThemeData::light(), Tooltip::new("Hint", anchor()));
    page.runtime.schedule_update(root, again).unwrap();
    page.frame(300);
    page.frame(320);
    assert!(page.open());
}

#[test]
fn a_tooltip_leaves_its_button_to_press() {
    let hits = Rc::new(Cell::new(0));
    let mut application = Application::new({
        let hits = hits.clone();
        move |_| {
            let hits = hits.clone();
            let button = ActionSurface::new("Press me")
                .size(Size::new(120., 40.))
                .on_press(move || hits.set(hits.get() + 1));
            Directionality::new(TextDirection::Ltr, Tooltip::new("Hint", button)).into()
        }
    })
    .unwrap();
    let simulation = application.simulation();
    let click = std::thread::spawn(move || simulation.click("Press me"));
    while !click.is_finished() {
        application.process_simulation_requests();
        std::thread::sleep(Duration::from_millis(1));
    }
    assert_eq!(click.join().unwrap(), Ok(()));
    assert_eq!(hits.get(), 1);
}
