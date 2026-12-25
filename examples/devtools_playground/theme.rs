//! Small helpers shared by every section, on top of the examples' look.
use super::ui::{Ui, style};
use incular::prelude::*;
use std::cell::Cell;
use std::rc::Rc;

/// Pages with at least this much room show the cards in two columns.
const TWO_COLUMNS: f32 = 700.;

/// A solid, fixed-size swatch used as a recognisable inspector target.
pub fn swatch(width: f32, height: f32, color: Color) -> Widget {
    Container::new()
        .width(width)
        .height(height)
        .color(color)
        .radius(6.)
        .into()
}

/// White text on one of the tones.
pub fn on_tone(value: impl Into<String>) -> Widget {
    Text::new(value)
        .style(style(13., FontWeight::W600, Color::WHITE))
        .into()
}

/// A page: heading, one-line description, then cards in one or two columns.
pub fn page(ui: &Ui, title: &str, blurb: &str, cards: Vec<Widget>) -> Widget {
    let compact = ui.compact;
    let cards = LayoutBuilder::new(move |_, space| {
        let gap = if compact { 12. } else { 16. };
        let column = |cards: Vec<Widget>| -> Widget {
            Column::new(cards)
                .main_axis_size(MainAxisSize::Min)
                .cross_axis_alignment(CrossAxisAlignment::Stretch)
                .spacing(gap)
                .into()
        };
        if space.max_width() < TWO_COLUMNS {
            return column(cards.clone());
        }
        let mut columns = [Vec::new(), Vec::new()];
        for (index, card) in cards.iter().enumerate() {
            columns[index % 2].push(card.clone());
        }
        Row::new(columns.map(|cards| Expanded::new(column(cards))))
            .cross_axis_alignment(CrossAxisAlignment::Start)
            .spacing(gap)
            .into()
    });
    SingleChildScrollView::new(ui.column(title, blurb, [cards.into()])).into()
}

/// Rebuilds `build` on every animation tick of `controller`. The controller
/// repeats forever, so the window keeps presenting frames while this is mounted.
pub fn ticking(
    controller: &AnimationController,
    reverse: bool,
    build: impl Fn(f32) -> Widget + 'static,
) -> Widget {
    let revision = Rc::new(Cell::new(0_u64));
    let reader = controller.clone();
    let body = Widget::stateful_builder(revision.clone(), move |_| build(reader.value()));
    Widget::animation_ticker_repeating_with_retarget(
        controller.clone(),
        reverse,
        revision,
        None,
        body,
    )
}

/// Blends through the tones and back to the first one as `phase` grows by 1.
pub fn cycle(phase: f32) -> Color {
    let tones = super::ui::TONES;
    let position = phase.rem_euclid(1.) * tones.len() as f32;
    let index = position as usize % tones.len();
    tones[index].lerp(&tones[(index + 1) % tones.len()], position.fract())
}
