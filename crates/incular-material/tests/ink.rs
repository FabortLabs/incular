//! The ink of `InkWell` and of what is built on it: the theme's highlights
//! fade in, a press starts a ripple where the pointer is, and the ripple
//! outlives a rebuild by the tap itself.

use std::{cell::Cell, rc::Rc, time::Duration};

use incular_config::Constraints;
use incular_core::{Color, InputEvent, Offset, PointerPhase, Size, time::Instant};
use incular_material::{
    CheckboxListTile, ElevatedButton, FilterChip, Icons, InkResponse, InkWell, ListTile,
    NavigationBar, NavigationDestination, Theme, ThemeData,
};
use incular_rendering::{Brush, PaintCommand};
use incular_runtime::Runtime;
use incular_widgets::{
    Align, Alignment, Directionality, Icon, SizedBox, Text, TextDirection, Widget,
};

const VIEW: Size = Size {
    width: 400.,
    height: 200.,
};
/// The light theme's `hoverColor`, `splashColor` and `highlightColor`.
const HOVER: Color = Color::rgba(0, 0, 0, 10);
const SPLASH: Color = Color::rgba(200, 200, 200, 0x66);
const HIGHLIGHT: Color = Color::rgba(188, 188, 188, 0x66);

struct Page {
    runtime: Runtime,
    start: Instant,
    build: Box<dyn Fn() -> Widget>,
}

/// A box with the color of ink: its middle in the window, its size, its
/// corner radius and its alpha.
#[derive(Clone, Copy, Debug)]
struct Mark {
    middle: Offset,
    size: Size,
    radius: f32,
    alpha: u8,
}

impl Page {
    fn new(child: impl Fn() -> Widget + 'static) -> Self {
        let build = move || {
            let page = Align::new(Alignment::TOP_LEFT, child());
            Theme::new(
                ThemeData::light(),
                Directionality::new(TextDirection::Ltr, page),
            )
            .into()
        };
        let mut page = Self {
            runtime: Runtime::new(build()).expect("mounts"),
            start: Instant::now(),
            build: Box::new(build),
        };
        page.marks(0, HOVER);
        page
    }

    fn marks(&mut self, ms: u64, color: Color) -> Vec<Mark> {
        let time = self.start + Duration::from_millis(ms);
        let (list, _) = self
            .runtime
            .run_frame_at(Constraints::tight(VIEW), time)
            .expect("frame");
        let (mut origin, mut stack, mut marks) = (Offset::ZERO, Vec::new(), Vec::new());
        for command in list.expanded().commands() {
            let (rect, radius, found) = match command {
                PaintCommand::PushTransform { transform } => {
                    stack.push(origin);
                    origin = origin + transform.transform_point(Offset::ZERO);
                    continue;
                }
                PaintCommand::PopTransform => {
                    origin = stack.pop().expect("balanced");
                    continue;
                }
                PaintCommand::RRect {
                    rrect,
                    brush: Brush::Solid(found),
                } => (rrect.rect, rrect.radii.top_left, *found),
                PaintCommand::Rect { rect, color: found } => (*rect, 0., *found),
                _ => continue,
            };
            let same = |a: Color| (a.red, a.green, a.blue);
            if same(found) == same(color) && found.alpha != 0 && found.alpha <= color.alpha {
                let half = Offset::new(rect.size.width / 2., rect.size.height / 2.);
                marks.push(Mark {
                    middle: rect.origin + origin + half,
                    size: rect.size,
                    radius,
                    alpha: found.alpha,
                });
            }
        }
        marks
    }

    fn pointer(&mut self, phase: PointerPhase, position: Offset, ms: u64) {
        let time = self.start + Duration::from_millis(ms);
        let event = InputEvent::Pointer { phase, position };
        let _ = self.runtime.handle_input_at(event, time);
    }

    fn rebuild(&mut self) {
        let root = self.runtime.tree().root().expect("mounted");
        let page = (self.build)();
        self.runtime.schedule_update(root, page).expect("updates");
    }
}

const AT: Offset = Offset::new(60., 20.);

#[test]
fn a_mouse_fades_the_hover_color_over_all_of_a_tile() {
    let mut page = Page::new(|| ListTile::new(Text::new("One")).on_tap(|| {}).into());
    page.pointer(PointerPhase::Move, AT, 10);
    let first = page.marks(16, HOVER);
    let middle = page.marks(40, HOVER);
    let settled = page.marks(200, HOVER);
    assert!(
        first.iter().all(|mark| mark.alpha < HOVER.alpha),
        "{first:?}"
    );
    assert!(middle[0].alpha < HOVER.alpha, "{middle:?}");
    assert_eq!(settled.len(), 1, "{settled:?}");
    assert_eq!(settled[0].size, Size::new(400., 56.));
    assert_eq!(settled[0].alpha, HOVER.alpha);
    page.pointer(PointerPhase::Move, Offset::new(60., 150.), 210);
    page.marks(220, HOVER);
    page.marks(400, HOVER);
    assert!(page.marks(420, HOVER).is_empty(), "it fades out again");
}

#[test]
fn a_tile_without_an_action_has_no_ink() {
    let mut page = Page::new(|| ListTile::new(Text::new("One")).into());
    page.pointer(PointerPhase::Move, AT, 10);
    page.marks(20, HOVER);
    assert!(page.marks(200, HOVER).is_empty());
}

/// Taps at [`AT`] and rebuilds the page as the tap is confirmed.
fn ripple_after_a_rebuild(child: impl Fn() -> Widget + 'static, color: Color) {
    let mut page = Page::new(child);
    page.pointer(PointerPhase::Down, AT, 10);
    page.marks(20, color);
    let pressed = round(&page.marks(60, color));
    assert_eq!(pressed.len(), 1, "a press starts a ripple");
    page.pointer(PointerPhase::Up, AT, 70);
    page.rebuild();
    page.marks(80, color);
    let going = round(&page.marks(200, color));
    assert_eq!(going.len(), 1, "the ripple goes on");
    assert!(going[0].radius > pressed[0].radius, "and still grows");
    for ms in [400, 500, 600, 700, 720] {
        page.marks(ms, color);
    }
    assert!(round(&page.marks(740, color)).is_empty(), "and ends");
}

fn round(marks: &[Mark]) -> Vec<Mark> {
    let mut marks = marks.to_vec();
    marks.retain(|mark| {
        mark.size.width == mark.size.height && (mark.radius * 2. - mark.size.width).abs() < 1e-3
    });
    marks
}

#[test]
fn a_ripple_outlives_the_rebuild_of_its_own_tap() {
    ripple_after_a_rebuild(
        || ListTile::new(Text::new("One")).on_tap(|| {}).into(),
        SPLASH,
    );
    ripple_after_a_rebuild(
        || {
            CheckboxListTile::new(true, Text::new("One"))
                .on_changed(|_| {})
                .into()
        },
        SPLASH,
    );
    ripple_after_a_rebuild(
        || InkWell::new(SizedBox::square(100.)).on_tap(|| {}).into(),
        SPLASH,
    );
    ripple_after_a_rebuild(
        || {
            FilterChip::new("A long label", false)
                .on_selected(|_| {})
                .into()
        },
        SPLASH,
    );
}

#[test]
fn a_button_keeps_its_ripple_when_the_page_rebuilds() {
    let primary = ThemeData::light().core().color_scheme.primary;
    let pressed = Color {
        alpha: 26,
        ..primary
    };
    ripple_after_a_rebuild(
        || {
            ElevatedButton::with_child(SizedBox::square(60.))
                .on_click(|| {})
                .into()
        },
        pressed,
    );
}

#[test]
fn a_destination_shows_its_ink_in_the_indicator() {
    let chosen = Rc::new(Cell::new(0));
    let mut page = Page::new({
        let chosen = chosen.clone();
        move || {
            let chosen = chosen.clone();
            NavigationBar::new([
                NavigationDestination::new(Icon::new(Icons::ADD), "One"),
                NavigationDestination::new(Icon::new(Icons::ADD), "Two"),
            ])
            .on_destination_selected(move |index| chosen.set(index))
            .into()
        }
    });
    // The corner of the second destination, far from its icon.
    let corner = Offset::new(390., 75.);
    page.pointer(PointerPhase::Move, corner, 5);
    page.marks(10, HOVER);
    let hover = page.marks(100, HOVER);
    assert_eq!(hover.len(), 1, "{hover:?}");
    assert_eq!(hover[0].size, Size::new(64., 32.));
    // The ink is clipped to the indicator, so a press near it shows best.
    let near = hover[0].middle + Offset::new(20., 5.);
    page.pointer(PointerPhase::Down, near, 110);
    page.marks(120, SPLASH);
    let start = round(&page.marks(130, SPLASH))[0];
    assert!((start.middle.x - near.x).abs() < 1., "{start:?}");
    assert!((start.middle.y - near.y).abs() < 1., "{start:?}");
    page.pointer(PointerPhase::Up, near, 140);
    page.marks(150, SPLASH);
    let end = round(&page.marks(380, SPLASH))[0];
    assert!((end.middle.x - hover[0].middle.x).abs() < 0.5, "{end:?}");
    assert!((end.middle.y - hover[0].middle.y).abs() < 0.5, "{end:?}");
    assert_eq!(chosen.get(), 1);
}

#[test]
fn an_ink_response_highlights_a_circle() {
    let mut page = Page::new(|| {
        InkResponse::new(SizedBox::square(100.))
            .on_tap(|| {})
            .into()
    });
    page.pointer(PointerPhase::Down, AT, 10);
    page.marks(20, HIGHLIGHT);
    let marks = page.marks(300, HIGHLIGHT);
    assert_eq!(marks.len(), 1, "{marks:?}");
    assert_eq!((marks[0].size, marks[0].radius), (Size::new(70., 70.), 35.));
    assert_eq!(marks[0].middle, Offset::new(50., 50.));
}
