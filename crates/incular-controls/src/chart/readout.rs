//! The box with the values at the pointer.

use super::{
    ChartStyle,
    layout::Plot,
    legend::key,
    reading::{Reading, ReadingPoint},
};
use incular_config::{Constraints, EdgeInsets};
use incular_widgets::{
    BorderRadius, BorderSide, BoxBorder, BoxDecoration, Column, ConstrainedBox, Container,
    CrossAxisAlignment, Flexible, IgnorePointer, MainAxisSize, Positioned, Row, SizedBox, Text,
    TextOverflow, Widget,
};

/// How far the box stays from the point.
const AWAY: f32 = 14.0;
/// More series than this would cover the chart. The legend can hide some.
const MOST: usize = 10;

pub(super) fn readout(plot: &Plot, reading: &Reading, style: &ChartStyle) -> Widget {
    // Keep the point the user is on, whatever else is left out.
    let start = (reading.active + 1).saturating_sub(MOST);
    let mut lines: Vec<Widget> = vec![
        Text::new(reading.label.clone())
            .style(style.label.clone())
            .max_lines(Some(1))
            .overflow(TextOverflow::Ellipsis)
            .into(),
    ];
    let shown = reading.points.iter().skip(start).take(MOST);
    lines.extend(shown.map(|point| line(point, style)));
    let content = Container::new()
        .padding(EdgeInsets::symmetric(10.0, 7.0))
        .decoration(
            BoxDecoration::new()
                .color(style.readout_background)
                .border(BoxBorder::all(BorderSide::solid(style.readout_border, 1.0)))
                .border_radius(BorderRadius::circular(6.0)),
        )
        .child(
            Column::new(lines)
                .main_axis_size(MainAxisSize::Min)
                .cross_axis_alignment(CrossAxisAlignment::Start),
        );
    let widest = (plot.size.width * 0.6).clamp(60.0, 280.0);
    let content = ConstrainedBox::new(
        Constraints::new(0.0, widest, 0.0, f32::INFINITY),
        IgnorePointer::new(content),
    );
    // The box goes to the side with more room, away from the point.
    let mut positioned = Positioned::new(content);
    positioned = if reading.at.x < plot.size.width / 2.0 {
        positioned.left(reading.at.x + AWAY)
    } else {
        positioned.right(plot.size.width - reading.at.x + AWAY)
    };
    if !plot.is_scatter() {
        positioned.top(plot.area.origin.y).into()
    } else if reading.at.y < plot.size.height / 2.0 {
        positioned.top(reading.at.y + AWAY).into()
    } else {
        positioned
            .bottom(plot.size.height - reading.at.y + AWAY)
            .into()
    }
}

fn line(point: &ReadingPoint, style: &ChartStyle) -> Widget {
    Row::new([
        key(point.kind, point.series, point.color, false),
        SizedBox::new().width(6.0).into(),
        Text::new(point.label.clone())
            .style(style.value.clone())
            .max_lines(Some(1))
            .into(),
        SizedBox::new().width(6.0).into(),
        Flexible::new(
            Text::new(point.name.to_string())
                .style(style.label.clone())
                .max_lines(Some(1))
                .overflow(TextOverflow::Ellipsis),
        )
        .into(),
    ])
    .main_axis_size(MainAxisSize::Min)
    .cross_axis_alignment(CrossAxisAlignment::Center)
    .into()
}
