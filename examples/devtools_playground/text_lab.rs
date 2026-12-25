//! Section 6: text of several shapes for the text-cache diagnostics.
use super::theme::*;
use super::ui::{Ui, style};
use incular::prelude::*;
use incular::text::TextEditingController;

const LONG: &str = "Incular lays text out once, caches the shaped runs, and reuses them while the \
string, style and width stay the same. This paragraph is deliberately long so it wraps over \
several lines; resize the window to force new layouts and watch the text cache miss counters \
move in the DevTools Rendering view, then settle back to hits.";

#[derive(Clone)]
pub struct TextLab {
    pub single: TextEditingController,
    pub multi: TextEditingController,
    single_focus: FocusNode,
    multi_focus: FocusNode,
}

impl TextLab {
    pub fn new() -> Self {
        Self {
            single: TextEditingController::with_text("Harbor walk"),
            multi: TextEditingController::with_text("Two lines\nof notes"),
            single_focus: FocusNode::new(),
            multi_focus: FocusNode::new(),
        }
    }
}

pub fn view(ui: &Ui, lab: &TextLab) -> Widget {
    let paragraphs = ui.section(
        "Paragraphs",
        "Several short blocks.",
        ui.stack([
            ui.body("The quick brown fox jumps over the lazy dog.")
                .into(),
            ui.body("Pack my box with five dozen liquor jugs.").into(),
            ui.body("Sphinx of black quartz, judge my vow.").into(),
            ui.body("Ligatures: office, affine, waffle.").into(),
        ]),
    );
    let wrapping = ui.section(
        "Long wrapping paragraph",
        "Wraps at the width of the card.",
        ui.body(LONG),
    );
    let ink = ui.colors.on_surface;
    let sizes = ui.section(
        "Mixed font sizes",
        "Each size is its own cache entry.",
        Column::new([11., 14., 18., 24., 32., 44.].map(|size| {
            Text::new(format!("Size {size}")).style(style(size, FontWeight::W600, ink))
        }))
        .cross_axis_alignment(CrossAxisAlignment::Start),
    );
    let fields = ui.section(
        "Text fields",
        "Every key press lays out the text again.",
        ui.stack([
            Widget::from(
                ui.field(&lab.single, &lab.single_focus)
                    .placeholder("Single line"),
            )
            .accessibility_label("Playground text field"),
            Widget::from(
                ui.field(&lab.multi, &lab.multi_focus)
                    .placeholder("Multi-line")
                    .multiline(true)
                    .size(Size::new(0., 96.)),
            )
            .accessibility_label("Playground text area"),
        ]),
    );
    page(
        ui,
        "Text",
        "Shape, wrap and edit text, then read the hit rate of the text cache in Rendering.",
        vec![paragraphs, wrapping, sizes, fields],
    )
}
