//! An answer in Markdown that comes in piece by piece, as from a language
//! model. Each piece builds only the last block again.
use std::{cell::Cell, rc::Rc, time::Duration};

use incular::controls::PrimaryButton;
use incular::markdown::{Block, Markdown, MarkdownDocument, MarkdownStyle};
use incular::prelude::*;

#[path = "../tests/support/mod.rs"]
pub(crate) mod example_support;
#[path = "tests/simulations.rs"]
pub(crate) mod simulations;

const ANSWER: &str = "\
# Sorting in Rust

Rust sorts in place. Use `sort` for a *stable* sort and `sort_unstable` for a
**faster** one, see [the documentation](https://doc.rust-lang.org/std/).

```rust
let mut names = vec![\"Mia\", \"Ben\", \"Zoe\"];
names.sort();
assert_eq!(names, [\"Ben\", \"Mia\", \"Zoe\"]);
```

To sort by something else:

1. `sort_by_key` takes a function that returns the key.
2. `sort_by` compares two items itself.

| Method | Stable | Allocates |
|:--|:-:|:-:|
| `sort` | yes | yes |
| `sort_unstable` | no | no |

> Floating point numbers have no total order. Use `f64::total_cmp`.
";
/// How many characters come at once.
const PIECE: usize = 6;

fn main() {
    let answer = MarkdownDocument::new();
    let sent = Signal::new(0);
    let waits = Rc::new(Cell::new(false));
    let mut options = WindowOptions::new("Markdown");
    options.initial_logical_size = Size::new(560.0, 720.0);
    let app = Application::new_with_options(options, move |cx| -> Widget {
        // Sends the rest of the answer, one piece at a time.
        if sent.get() < ANSWER.len() && !waits.replace(true) {
            let (answer, sent, waits) = (answer.clone(), sent.clone(), waits.clone());
            drop(cx.spawn_into(
                async { incular::runtime::sleep(Duration::from_millis(40)).await },
                move |_, _| {
                    waits.set(false);
                    // The answer may have started again in the meantime.
                    let from = sent.get_untracked();
                    let to = (from + PIECE).min(ANSWER.len());
                    answer.push(&ANSWER[from..to]);
                    sent.set(to);
                },
            ));
        }
        let (page, ink, panel) = match cx.brightness() {
            Brightness::Light => (
                Color::WHITE,
                Color::rgba(24, 26, 31, 255),
                Color::rgba(240, 241, 245, 255),
            ),
            Brightness::Dark => (
                Color::rgba(25, 26, 30, 255),
                Color::rgba(236, 237, 240, 255),
                Color::rgba(40, 42, 48, 255),
            ),
        };
        let again = {
            let (answer, sent) = (answer.clone(), sent.clone());
            PrimaryButton::new("Again").on_click(move || {
                answer.clear();
                sent.set(0);
            })
        };
        let text = Markdown::document(&answer)
            .style(MarkdownStyle {
                link: TextStyle::new().color(Color::rgba(70, 120, 235, 255)),
                ..MarkdownStyle::default()
            })
            .wrap(move |block, child| match block {
                Block::Code { .. } => Container::builder()
                    .decoration(
                        BoxDecoration::new()
                            .color(panel)
                            .border_radius(BorderRadius::circular(8.0)),
                    )
                    .padding(EdgeInsets::all(12.0))
                    .child(child)
                    .build()
                    .into(),
                _ => child,
            });
        let content = Column::new([Widget::from(again), text.into()])
            .cross_axis_alignment(CrossAxisAlignment::Start)
            .spacing(16.0);
        let window = Container::builder()
            .color(page)
            .child(DefaultTextStyle::new(
                TextStyle::new().font_size(15.0).color(ink),
                SingleChildScrollView::new(Padding::new(EdgeInsets::all(20.0), content)),
            ))
            .build();
        Directionality::new(TextDirection::Ltr, window).into()
    })
    .expect("valid application");
    example_support::spawn_if_requested(app.simulation(), simulations::run);
    incular::run(app).expect("native Markdown application");
}
