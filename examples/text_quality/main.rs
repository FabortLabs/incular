//! Text at every size from 5 to 384 pixels, to judge how glyphs are rendered:
//! small sizes, curves and diagonals, positions between two pixels, and
//! letters too large for the glyph atlas. The samples keep the plain default
//! style; only the page around them is designed.

use incular::prelude::*;
use ui::Ui;

#[path = "../tests/support/mod.rs"]
pub(crate) mod example_support;
#[path = "tests/simulations.rs"]
pub(crate) mod simulations;
#[path = "../ui/mod.rs"]
mod ui;

const LETTERS: &str =
    "H E F I L T   O C G S Q   A V W M N X   m n r a e s   0123456789   .,:;!?()[]{}";
const PANGRAM: &str = "The quick brown fox jumps over the lazy dog.  0123456789  HAMBURGEFONS";
const CURVES: &str =
    "AVWXYZ  / \\  X M N   OCGSQ  aceos  03689   minimum  renderer  settings  typography";
const SCRIPTS: &str = "Latin  العربية  नमस्ते  日本語  Ελληνικά  Кириллица";
const CONTROLS: &str = "Settings  Cancel  Continue  Save changes  1234567890";

fn main() {
    let mut options = WindowOptions::new("Text quality");
    options.initial_logical_size = Size::new(900.0, 760.0);
    let app = Application::new_with_options(options, |cx| {
        let ui = Ui::new(cx);
        let sizes = |text: &'static str, sizes: &[f32]| {
            let rows = sizes
                .iter()
                .map(|&size| row(&ui, format!("{size:.0}"), sample(&ui, size, text)));
            ui.stack(rows.collect::<Vec<_>>())
        };
        ui.page(
            "Text quality",
            "The same letters at many sizes. The numbers on the left are logical pixels.",
            [
                ui.section(
                    "Small",
                    "Stems, bowls and punctuation at the limit of what can be read.",
                    sizes(LETTERS, &[5.0, 6.0, 7.0, 8.0, 9.0, 10.0, 11.0, 12.0]),
                ),
                ui.section(
                    "Interface and reading sizes",
                    "Labels, paragraphs and headings.",
                    sizes(PANGRAM, &[13.0, 14.0, 16.0, 18.0, 20.0, 24.0, 32.0]),
                ),
                ui.section(
                    "Curves and diagonals",
                    "Shapes that show uneven weight first.",
                    sizes(CURVES, &[10.0, 12.0, 14.0, 16.0, 18.0, 20.0, 24.0, 32.0]),
                ),
                ui.section(
                    "Scripts",
                    "Shaped from whichever installed font has the letters.",
                    sizes(SCRIPTS, &[14.0, 18.0, 24.0]),
                ),
                ui.section(
                    "Between pixels",
                    "The same line moved right by a quarter of a pixel each time.",
                    ui.stack([0.0, 0.25, 0.5, 0.75].map(|shift| {
                        let line = sample(&ui, 12.0, CONTROLS);
                        let shifted = Padding::new(EdgeInsets::only(shift, 0.0, 0.0, 0.0), line);
                        row(&ui, format!("{shift:.2}"), shifted.into())
                    })),
                ),
                ui.section(
                    "Large",
                    "Cut off at the edge of the card.",
                    ui.stack([48.0, 64.0, 96.0, 128.0, 192.0, 256.0, 384.0].map(|size| {
                        let line = Text::new("Ag Ov Wa 0123456789")
                            .style(plain(&ui, size))
                            .soft_wrap(false)
                            .max_lines(Some(1));
                        row(&ui, format!("{size:.0}"), ClipRect::new(line).into())
                    })),
                ),
            ],
        )
    })
    .expect("valid text-quality application");
    example_support::spawn_if_requested(app.simulation(), simulations::run);
    incular::run(app).expect("native text-quality application");
}

/// The default text style: only the size and the color are set.
fn plain(ui: &Ui, size: f32) -> TextStyle {
    TextStyle {
        inherit: false,
        size,
        color: ui.colors.on_surface,
        ..TextStyle::default()
    }
}

fn sample(ui: &Ui, size: f32, text: &str) -> Widget {
    Text::new(text).style(plain(ui, size)).into()
}

fn row(ui: &Ui, label: String, sample: Widget) -> Widget {
    Row::new([
        SizedBox::new().width(36.0).child(ui.label(label)).into(),
        Widget::from(Expanded::new(sample)),
    ])
    .into()
}
