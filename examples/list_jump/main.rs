//! Jumps through a hundred thousand messages of different heights with an
//! `ItemScrollController`, and shows which of them are on screen.
use std::time::Duration;

use incular::controls::PrimaryButton;
use incular::prelude::*;

#[path = "../tests/support/mod.rs"]
pub(crate) mod example_support;
#[path = "tests/simulations.rs"]
pub(crate) mod simulations;

const MESSAGES: usize = 100_000;
const TEXT: &str = "Nobody knows how tall this message is before it is laid out. ";

fn message(index: usize) -> Padding {
    Padding::new(
        EdgeInsets::symmetric(16.0, 8.0),
        Text::new(format!("{index}. {}", TEXT.repeat(index * 7 % 5 + 1))),
    )
}

fn main() {
    let mut options = WindowOptions::new("List jump");
    options.initial_logical_size = Size::new(480.0, 640.0);
    // The list opens in the middle without building what comes before.
    let items = ItemScrollController::starting_at(ItemTarget::centered(MESSAGES / 2));
    let app = Application::new_with_options(options, move |cx| -> Widget {
        let (page, ink) = match cx.brightness() {
            Brightness::Light => (Color::WHITE, Color::rgba(24, 26, 31, 255)),
            Brightness::Dark => (
                Color::rgba(25, 26, 30, 255),
                Color::rgba(236, 237, 240, 255),
            ),
        };
        let go = |label: &str, target: ItemTarget| -> Widget {
            let items = items.clone();
            PrimaryButton::new(label)
                .on_click(move || {
                    items.animate_to(target, Duration::from_millis(400), Curve::EaseInOut);
                })
                .into()
        };
        let range = {
            let items = items.clone();
            // Only this label rebuilds when other messages come into view.
            Builder::new(move |_| {
                let visible = items.visible_items();
                Text::new(format!(
                    "{} to {}",
                    visible.start,
                    visible.end.saturating_sub(1)
                ))
                .into()
            })
        };
        let bar = Row::builder()
            .children(vec![
                go("First", ItemTarget::new(0)),
                go("Middle", ItemTarget::centered(MESSAGES / 2)),
                go("Last", ItemTarget::trailing(MESSAGES - 1)),
                range.into(),
            ])
            .spacing(8.0)
            .build();
        let content = Column::builder()
            .children(vec![
                Widget::from(Padding::new(EdgeInsets::all(12.0), bar)),
                Expanded::new(ListView::builder(MESSAGES, message).item_controller(&items)).into(),
            ])
            .build();
        let window = Container::builder()
            .color(page)
            .child(DefaultTextStyle::new(
                TextStyle::new().font_size(15.0).color(ink),
                content,
            ))
            .build();
        Directionality::new(TextDirection::Ltr, window).into()
    })
    .expect("valid application");
    example_support::spawn_if_requested(app.simulation(), simulations::run);
    incular::run(app).expect("native list jump application");
}
