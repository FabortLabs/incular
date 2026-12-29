//! Motion on a photo grid: cards that lift under the pointer and reveal their
//! name, a staggered entry, animated removal, drag to reorder with the others
//! gliding aside, a shared element that grows into the detail view, a shuffle
//! with one bounce (`with_transition`) and a theme change that spreads from
//! its button (`view_transition`).

use incular::motion::{Group, Move, Pose, Reveal, Shadow, Stagger, Transition};
use incular::prelude::*;
use incular::widgets::StackFit;
use ui::{Ui, icons};

#[path = "../ui/mod.rs"]
mod ui;

#[derive(Clone, Copy, PartialEq, Debug)]
struct Photo {
    id: u32,
    name: &'static str,
    icon: &'static str,
    colors: (Color, Color),
}

const CARD: Group = Group::new("card");
const GAP: f32 = 16.0;

fn photos() -> Vec<Photo> {
    [
        ("Coast", icons::IMAGE, (56, 132, 214), (24, 82, 158)),
        ("Dunes", icons::SUN, (224, 142, 62), (176, 84, 34)),
        ("Forest", icons::LAYERS, (62, 158, 104), (22, 98, 76)),
        ("Harbor", icons::GLOBE, (42, 156, 164), (16, 96, 118)),
        ("Night", icons::MOON, (92, 98, 178), (44, 48, 112)),
        ("Garden", icons::HEART, (214, 88, 122), (158, 40, 84)),
        ("Rain", icons::BOLT, (118, 130, 150), (66, 76, 96)),
        ("Peak", icons::STAR, (86, 140, 176), (40, 78, 116)),
    ]
    .into_iter()
    .zip(0..)
    .map(|((name, icon, top, bottom), id)| {
        let color = |(red, green, blue)| Color::rgba(red, green, blue, 255);
        Photo {
            id,
            name,
            icon,
            colors: (color(top), color(bottom)),
        }
    })
    .collect()
}

fn main() {
    let list = Signal::new(photos());
    let selected = Signal::new(None::<u32>);
    let dark = Signal::new(None::<bool>);
    let mut options = WindowOptions::new("Motion");
    options.initial_logical_size = Size::new(800.0, 600.0);
    let app = Application::new_with_options(options, move |cx| {
        let is_dark = dark
            .get()
            .unwrap_or_else(|| ui::brightness(cx) == Brightness::Dark);
        let brightness = if is_dark {
            Brightness::Dark
        } else {
            Brightness::Light
        };
        let ui = Ui::with_brightness(cx, brightness);
        let margin = if ui.compact { 16.0 } else { 32.0 };
        let width = cx.viewport().width.min(880.0) - 2.0 * margin;
        let shown = list.get();
        let page = SingleChildScrollView::new(Align::new(
            Alignment::TOP_CENTER,
            ConstrainedBox::new(
                Constraints::new(0.0, 880.0, 0.0, f32::INFINITY),
                Padding::symmetric(
                    margin,
                    margin,
                    Column::new([
                        toolbar(&ui, &list, &dark, is_dark, cx.viewport().width),
                        grid(&shown, width, &selected, &list),
                    ])
                    .main_axis_size(MainAxisSize::Min)
                    .cross_axis_alignment(CrossAxisAlignment::Stretch)
                    .spacing(24.0),
                ),
            ),
        ));
        let mut layers = vec![Widget::from(page)];
        let open = selected.get();
        if let Some(photo) = shown.iter().find(|photo| Some(photo.id) == open) {
            layers.push(detail(*photo, width.min(400.0), &selected));
        }
        ui.app(Stack::new(layers).fit(StackFit::Expand))
    })
    .expect("valid application");
    incular::run(app).expect("run application");
}

fn toolbar(
    ui: &Ui,
    list: &Signal<Vec<Photo>>,
    dark: &Signal<Option<bool>>,
    is_dark: bool,
    width: f32,
) -> Widget {
    let shuffled = list.clone();
    let shuffle = button(ui, "Shuffle", move || {
        with_transition(Spring::bouncy(), || shuffled.update(|list| list.reverse()));
    });
    let restored = list.clone();
    let reset = button(ui, "Reset", move || {
        restored.set(photos());
    });
    let dark = dark.clone();
    let theme = button(ui, "Theme", move || {
        let _ = view_transition(|| {
            dark.set(Some(!is_dark));
        })
        .reveal(Reveal::circle_from(Offset::new(width - 60.0, 50.0)))
        .duration(ms(450));
    });
    let title = Column::new([
        ui.heading("Photos"),
        ui.muted("Hover, open, remove, or drag them into another order."),
    ])
    .main_axis_size(MainAxisSize::Min)
    .cross_axis_alignment(CrossAxisAlignment::Start)
    .spacing(4.0);
    let buttons = Row::new([shuffle, reset, theme])
        .main_axis_size(MainAxisSize::Min)
        .spacing(8.0);
    if ui.compact {
        return Column::new([title.into(), Widget::from(buttons)])
            .main_axis_size(MainAxisSize::Min)
            .cross_axis_alignment(CrossAxisAlignment::Start)
            .spacing(16.0)
            .into();
    }
    Row::new([Expanded::new(title).into(), Widget::from(buttons)]).into()
}

/// A small button whose hover and press are motion poses.
fn button(ui: &Ui, label: &str, on_tap: impl Fn() + 'static) -> Widget {
    let face = Container::new()
        .padding(EdgeInsets::symmetric(12.0, 6.0))
        .decoration(
            BoxDecoration::new()
                .color(ui.colors.surface)
                .border(Border::new(1.0, ui.colors.outline))
                .border_radius(BorderRadius::circular(8.0)),
        )
        .child(ui.strong(label));
    GestureDetector::new(face)
        .on_tap(on_tap)
        .motion(|m| m.hovered(|p| p.brightness(0.96)).pressed(|p| p.scale(0.96)))
}

fn grid(
    photos: &[Photo],
    width: f32,
    selected: &Signal<Option<u32>>,
    list: &Signal<Vec<Photo>>,
) -> Widget {
    let columns = ((width + GAP) / (150.0 + GAP)).floor().max(2.0);
    let size = ((width - GAP * (columns - 1.0)) / columns).floor();
    let reordered = list.clone();
    Wrap::new(
        photos
            .iter()
            .map(|photo| card(*photo, size, selected.clone(), list.clone())),
    )
    .spacing(GAP)
    .run_spacing(GAP)
    .reorderable(move |change: Move<u32>| {
        reordered.update(|list| change.apply(list, |photo| photo.id));
    })
    .motion(|m| m.stagger(Stagger::every(ms(30))))
}

fn card(
    photo: Photo,
    size: f32,
    selected: Signal<Option<u32>>,
    list: Signal<Vec<Photo>>,
) -> Widget {
    // Both show while the pointer is over the card or the focus inside it.
    let reveal = |child: Widget, from: f32| {
        child.motion(move |m| {
            m.rest(move |p| p.opacity(0.0).x(from))
                .when(CARD.hovered() | CARD.focus_within(), |p| {
                    p.opacity(1.0).x(0.0)
                })
        })
    };
    let name = Text::new(photo.name).style(ui::style(14.0, FontWeight::W600, Color::WHITE));
    let remove = Semantics::new(
        GestureDetector::new(Padding::all(
            10.0,
            icons::icon(icons::CLOSE, 16.0, Color::WHITE),
        ))
        .on_tap(move || list.update(|list| list.retain(|other| other.id != photo.id))),
    )
    .label(format!("Remove {}", photo.name));
    let face = Stack::new([
        picture(photo, size, 36.0),
        Positioned::new(reveal(Padding::all(12.0, name).into(), -6.0))
            .left(0.0)
            .bottom(0.0)
            .into(),
        Widget::from(
            Positioned::new(reveal(remove.into(), 6.0))
                .right(0.0)
                .top(0.0),
        ),
    ]);
    Widget::from(GestureDetector::new(face).on_tap(move || {
        selected.set(Some(photo.id));
    }))
    .with_key(u64::from(photo.id))
    .reorder_item(photo.id)
    .label(format!("Photo {}", photo.name))
    .motion(|m| {
        m.group(CARD)
            .enter(|p| p.opacity(0.0).y(12.0))
            .exit(|p| p.opacity(0.0).scale(0.95))
            .hovered(lift)
            .pressed(|p| p.scale(0.98).transition(Transition::ease(ms(80))))
            .dragging(|p| p.scale(1.06).lift(28.0))
    })
}

fn lift(pose: Pose) -> Pose {
    pose.y(-3.0).shadow(Shadow::new(
        Color::rgba(0, 0, 0, 60),
        Offset::new(0.0, 8.0),
        18.0,
    ))
}

/// The picture itself, which the grid and the detail view share.
fn picture(photo: Photo, size: f32, icon: f32) -> Widget {
    let stop = |offset, color| GradientStop { offset, color };
    let gradient = LinearGradient {
        start: Offset::ZERO,
        end: Offset::new(size * 0.4, size),
        stops: GradientStops::new(vec![stop(0.0, photo.colors.0), stop(1.0, photo.colors.1)]),
        tile_mode: Default::default(),
    };
    let face = DecoratedBox::new(Center::new(icons::icon(photo.icon, icon, Color::WHITE)))
        .background(gradient)
        .radius(12.0);
    SizedBox::new()
        .width(size)
        .height(size)
        .child(face)
        .motion(move |m| m.shared(("photo", photo.id)))
}

fn detail(photo: Photo, size: f32, selected: &Signal<Option<u32>>) -> Widget {
    let caption = Text::new(photo.name).style(ui::style(18.0, FontWeight::W600, Color::WHITE));
    let content = Column::new([picture(photo, size, 96.0), caption.into()])
        .main_axis_size(MainAxisSize::Min)
        .spacing(16.0);
    let selected = selected.clone();
    let scrim = GestureDetector::new(
        Container::new()
            .color(Color::rgba(10, 12, 16, 190))
            .child(Center::new(content)),
    )
    .on_tap(move || {
        selected.set(None);
    });
    Widget::from(scrim)
        .with_key("detail")
        .motion(|m| m.enter(|p| p.opacity(0.0)).exit(|p| p.opacity(0.0)))
}
