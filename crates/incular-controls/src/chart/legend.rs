//! The names of the series, which also hide and show them.

use super::{ChartController, ChartStyle, Series, paint::KeyPainter, series::SeriesKind};
use incular_config::EdgeInsets;
use incular_core::{Color, Size};
use incular_semantics::{Role, SemanticActionKind, SemanticState};
use incular_widgets::{
    Builder, CrossAxisAlignment, CustomPaint, MainAxisSize, Padding, Row, SizedBox, Text, Widget,
    Wrap,
    internal::{ActionSurface, ExplicitSemantics},
};
use std::rc::Rc;

pub(super) fn legend(
    series: &Rc<[Series]>,
    controller: &ChartController,
    style: &Rc<ChartStyle>,
) -> Widget {
    Wrap::new((0..series.len()).map(|index| {
        let (series, controller, style) = (series.clone(), controller.clone(), style.clone());
        Builder::new(move |_| entry(index, &series[index], &controller, &style))
    }))
    .spacing(4.0)
    .into()
}

/// A piece of the series, as large as the letters beside it.
pub(super) fn key(kind: SeriesKind, series: usize, color: Color, hollow: bool) -> Widget {
    CustomPaint::from_painter(
        Size::new(10.0, 10.0),
        KeyPainter {
            kind,
            series,
            color,
            hollow,
        },
    )
    .into()
}

fn entry(
    index: usize,
    series: &Series,
    controller: &ChartController,
    style: &ChartStyle,
) -> Widget {
    let visible = controller.is_visible(&series.name);
    let color = series.color.unwrap_or_else(|| style.series_color(index));
    let mut text = style.label.clone();
    if visible {
        text = text.color(style.value.color);
    }
    let content = Row::new([
        key(
            series.kind,
            index,
            if visible { color } else { style.other },
            !visible,
        ),
        SizedBox::new().width(6.0).into(),
        Text::new(series.name.to_string()).style(text).into(),
    ])
    .main_axis_size(MainAxisSize::Min)
    .cross_axis_alignment(CrossAxisAlignment::Center);
    let name = series.name.clone();
    let controller = controller.clone();
    let surface: Widget =
        ActionSurface::with_child(Padding::new(EdgeInsets::symmetric(6.0, 5.0), content))
            .color(Color::TRANSPARENT)
            .on_click(move || {
                let visible = !controller.is_visible(&name);
                controller.set_visible(&name, visible);
            })
            .into();
    surface.semantics(
        ExplicitSemantics::new(Role::Button)
            .label(series.name.to_string())
            .state(SemanticState {
                focusable: true,
                checked: Some(visible.into()),
                ..SemanticState::default()
            })
            .actions(vec![
                SemanticActionKind::Focus,
                SemanticActionKind::Activate,
            ]),
    )
}
