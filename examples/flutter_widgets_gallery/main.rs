//! The widgets Flutter's `widgets.dart` also has, without Material or the
//! controls: layout, clipping, inherited text styles, a lazy list, pages and
//! transitions.

use incular::prelude::*;
use plain::{Plain, style};
use std::time::Duration;

#[path = "../tests/support/mod.rs"]
pub(crate) mod example_support;
#[path = "../ui/plain.rs"]
mod plain;
#[path = "tests/simulations.rs"]
pub(crate) mod simulations;

const PAGES: usize = 4;

fn main() {
    let pages = PageController::new();
    let page = Signal::new(0_usize);
    let app =
        Application::new_with_options(WindowOptions::new("Incular Widgets gallery"), move |cx| {
            let look = Plain::new(cx);
            let shown = page.clone();
            let view = PageView::new([
                Align::new(Alignment::TOP_LEFT, layout(look)).into(),
                Align::new(Alignment::TOP_LEFT, text(look)).into(),
                scrolling(look),
                Widget::from(Align::new(Alignment::TOP_LEFT, transition(look))),
            ])
            .scroll_direction(Axis::Horizontal)
            .controller(pages.clone())
            .on_page_changed(move |index| {
                shown.set(index);
            });
            let header = [
                Widget::from(look.heading("Widgets")),
                look.note("Swipe sideways, or use the arrows. No Material, no controls.")
                    .into(),
            ];
            look.app(Padding::new(
                look.margins(),
                Column::new([
                    Row::new([
                        Expanded::new(
                            Column::new(header)
                                .main_axis_size(MainAxisSize::Min)
                                .cross_axis_alignment(CrossAxisAlignment::Start)
                                .spacing(4.0),
                        )
                        .into(),
                        pager(look, &pages, page.get()),
                    ])
                    .into(),
                    Widget::from(Expanded::new(view)),
                ])
                .cross_axis_alignment(CrossAxisAlignment::Stretch)
                .spacing(24.0),
            ))
        })
        .expect("valid widgets gallery application");
    example_support::spawn_if_requested(app.simulation(), simulations::run);
    incular::run(app).expect("native widgets gallery application");
}

/// The arrows around the number of the page.
fn pager(look: Plain, pages: &PageController, page: usize) -> Widget {
    let arrow = |label: &str, name: &str, target: Option<usize>| -> Widget {
        let face = look.button_face(label, false);
        let Some(target) = target else {
            return Opacity::new(0.4, face).into();
        };
        let pages = pages.clone();
        Semantics::new(GestureDetector::new(face).on_tap(move || {
            pages.animate_to_page(target, Duration::from_millis(280), Curve::EaseOut);
        }))
        .label(name)
        .into()
    };
    Row::new([
        arrow("‹", "Previous page", page.checked_sub(1)),
        look.note(format!("{} / {PAGES}", page + 1)).into(),
        arrow("›", "Next page", (page + 1 < PAGES).then_some(page + 1)),
    ])
    .main_axis_size(MainAxisSize::Min)
    .spacing(10.0)
    .into()
}

/// An accent block with a label in its middle.
fn block(look: Plain, label: &str) -> Container {
    Container::new()
        .color(look.accent)
        .alignment(Alignment::CENTER)
        .child(Text::new(label).style(style(15.0, FontWeight::W600, look.on_accent)))
}

/// A quiet block of a row.
fn tile(look: Plain, label: &str) -> Container {
    Container::new()
        .height(48.0)
        .alignment(Alignment::CENTER)
        .decoration(
            BoxDecoration::new()
                .color(look.fill)
                .border_radius(BorderRadius::circular(8.0)),
        )
        .child(look.body(label))
}

fn stack(children: Vec<Widget>) -> Widget {
    Column::new(children)
        .main_axis_size(MainAxisSize::Min)
        .cross_axis_alignment(CrossAxisAlignment::Stretch)
        .spacing(12.0)
        .into()
}

fn layout(look: Plain) -> Widget {
    look.section(
        "Layout and clipping",
        "Expanded takes what the fixed box leaves; ClipRRect rounds the corners.",
        stack(vec![
            Row::new([
                Expanded::new(tile(look, "Expanded")).into(),
                Widget::from(SizedBox::new().width(120.0).child(tile(look, "120 px"))),
            ])
            .spacing(12.0)
            .into(),
            ClipRRect::new(24.0, block(look, "ClipRRect").height(120.0)).into(),
        ]),
    )
}

fn text(look: Plain) -> Widget {
    look.section(
        "Text and transforms",
        "The lines inherit their style from the DefaultTextStyle above them.",
        DefaultTextStyle::new(
            style(18.0, FontWeight::W500, look.ink),
            Column::new([
                Text::new("Inherited style").into(),
                Transform::rotation(0.04, Text::new("Turned by 0.04 radians")).into(),
                Widget::from(Opacity::new(0.65, Text::new("65% opaque"))),
            ])
            .main_axis_size(MainAxisSize::Min)
            .cross_axis_alignment(CrossAxisAlignment::Start)
            .spacing(20.0),
        ),
    )
}

fn scrolling(look: Plain) -> Widget {
    let row = move |index: usize| {
        let fill = if index.is_multiple_of(2) {
            look.fill
        } else {
            look.surface
        };
        Container::new()
            .height(36.0)
            .padding(EdgeInsets::symmetric(12.0, 0.0))
            .alignment(Alignment::CENTER_LEFT)
            .decoration(
                BoxDecoration::new()
                    .color(fill)
                    .border_radius(BorderRadius::circular(6.0)),
            )
            .child(look.body(format!("Line {} of 2,000", index + 1)))
    };
    look.card(
        Column::new([
            Widget::from(look.title("Lazy list")),
            look.note("Only the lines in view exist.").into(),
            SizedBox::new().height(8.0).into(),
            Expanded::new(ListView::builder(2_000, row).cache_extent(240.0)).into(),
        ])
        .cross_axis_alignment(CrossAxisAlignment::Stretch)
        .spacing(4.0),
    )
}

fn transition(look: Plain) -> Widget {
    look.section(
        "Transition",
        "SizeTransition at 85% shows that much of its child's height.",
        SizeTransition::new(0.85, block(look, "SizeTransition").height(120.0)),
    )
}
