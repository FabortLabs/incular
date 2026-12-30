//! The box with the values at the pointer.

use super::{
    ChartStyle,
    layout::Plot,
    legend::key,
    reading::{Reading, ReadingPoint},
};
use incular_config::{Constraints, EdgeInsets, TextDirection};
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
    let room = plot.bottom() - plot.area.origin.y - 14.0 - plot.line;
    let most = ((room / (plot.line * 1.4)) as usize).clamp(1, MOST);
    let start = (reading.active + 1).saturating_sub(most);
    let mut lines: Vec<Widget> = vec![
        Text::new(reading.label.clone())
            .text_direction(plot.directions[0])
            .style(style.label.clone())
            .max_lines(Some(1))
            .overflow(TextOverflow::Ellipsis)
            .into(),
    ];
    let shown = reading.points.iter().enumerate().skip(start).take(most);
    lines.extend(shown.map(|(index, point)| {
        let other = reading.marked && index != reading.active;
        line(point, other, plot.directions[1], style)
    }));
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
    let is_left = reading.at.x < plot.size.width / 2.0;
    let room = if is_left {
        plot.size.width - reading.at.x
    } else {
        reading.at.x
    };
    let widest = (room - AWAY).clamp(0.0, 280.0);
    let content = ConstrainedBox::new(
        Constraints::new(0.0, widest, 0.0, f32::INFINITY),
        IgnorePointer::new(content),
    );
    // The box goes to the side with more room, away from the point.
    let mut positioned = Positioned::new(content);
    positioned = if is_left {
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

/// `other` than the point the user has chosen.
fn line(point: &ReadingPoint, other: bool, direction: TextDirection, style: &ChartStyle) -> Widget {
    let value = if other { &style.label } else { &style.value };
    Row::new([
        key(point.kind, point.series, point.color, false),
        SizedBox::new().width(6.0).into(),
        Text::new(point.label.clone())
            .text_direction(direction)
            .style(value.clone())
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
