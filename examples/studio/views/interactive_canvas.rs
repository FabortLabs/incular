//! A vector drawing that scales with the zoom level: the stages of a frame,
//! painted with the canvas API under ordinary text widgets.

use super::super::{commands::StudioCommand, icons, theme::StudioTheme};
use super::components::View;
use incular::prelude::*;
use incular::rendering::{Border as RenderBorder, Canvas, DisplayList, RRect};
use incular::widgets::internal::CustomPaint;

const STAGES: [(&str, &str); 5] = [
    ("State", "Signals"),
    ("Build", "Widgets"),
    ("Layout", "Sizes"),
    ("Paint", "Commands"),
    ("Present", "GPU frame"),
];
const NODE_WIDTH: f32 = 104.0;
const NODE_HEIGHT: f32 = 56.0;
const GAP: f32 = 32.0;
const MARGIN: f32 = 16.0;

#[must_use]
pub fn build(view: &View) -> Widget {
    let zoom = view.state.zoom_level.get();
    let theme = &view.theme;
    let count = STAGES.len() as f32;
    let size = Size::new(
        (count * (NODE_WIDTH + GAP) - GAP + 2.0 * MARGIN) * zoom,
        (NODE_HEIGHT + 2.0 * MARGIN) * zoom,
    );
    let labels = STAGES.iter().enumerate().map(|(index, (title, detail))| {
        let rect = node(index, zoom);
        let line = |text: &str, size: f32, color| {
            Widget::from(
                Text::new(text).style(TextStyle::new().font_size(size * zoom).color(color)),
            )
        };
        let label = Positioned::new(Center::new(
            Column::new([
                line(title, 13.0, theme.text_primary),
                line(detail, 11.0, theme.text_muted),
            ])
            .main_axis_size(MainAxisSize::Min)
            .spacing(2.0 * zoom),
        ))
        .left(rect.origin.x)
        .top(rect.origin.y)
        .width(rect.size.width)
        .height(rect.size.height);
        Widget::from(label)
    });
    let artwork = CustomPaint::new(size, artwork(theme, zoom));
    let scene = SizedBox::new()
        .width(size.width)
        .height(size.height)
        .child(Stack::new(std::iter::once(artwork.into()).chain(labels)));

    let tool = |icon, command: StudioCommand| {
        let state = view.state.clone();
        let label = format!("{} ({})", command.title(), command.shortcut_label());
        view.icon_button(icon, &label, false, move || state.run(command))
    };
    let tools = Row::new([
        tool(icons::MINUS, StudioCommand::ZoomOut),
        tool(icons::PLUS, StudioCommand::ZoomIn),
        tool(icons::REFRESH, StudioCommand::ResetZoom),
        view.small(format!("{:.0}%", zoom * 100.0), theme.text_muted)
            .into(),
    ])
    .spacing(4.0);
    let scroll = SingleChildScrollView::new(
        SingleChildScrollView::new(scene).scroll_direction(Axis::Horizontal),
    );
    Column::new([
        Widget::from(Padding::symmetric(12.0, 0.0, tools)),
        Expanded::new(Align::new(AlignmentDirectional::TOP_START, scroll)).into(),
    ])
    .cross_axis_alignment(CrossAxisAlignment::Stretch)
    .into()
}

/// Where the box of a stage sits.
fn node(index: usize, zoom: f32) -> Rect {
    let x = MARGIN + index as f32 * (NODE_WIDTH + GAP);
    Rect::from_origin_size(
        Offset::new(x * zoom, MARGIN * zoom),
        Size::new(NODE_WIDTH * zoom, NODE_HEIGHT * zoom),
    )
}

fn artwork(theme: &StudioTheme, zoom: f32) -> DisplayList {
    let mut canvas = Canvas::default();
    for index in 0..STAGES.len() {
        let rect = node(index, zoom);
        if index + 1 < STAGES.len() {
            let middle = (rect.origin.y + rect.origin.y + rect.size.height) / 2.0;
            let end = (rect.origin.x + rect.size.width) + GAP * zoom;
            let head = 5.0 * zoom;
            let mut arrow = PathBuilder::default();
            arrow
                .move_to(Offset::new(
                    (rect.origin.x + rect.size.width) + 6.0 * zoom,
                    middle,
                ))
                .line_to(Offset::new(end - 6.0 * zoom, middle))
                .move_to(Offset::new(end - 6.0 * zoom - head, middle - head))
                .line_to(Offset::new(end - 6.0 * zoom, middle))
                .line_to(Offset::new(end - 6.0 * zoom - head, middle + head));
            canvas.stroke_path(
                std::sync::Arc::new(arrow.build()),
                theme.text_muted,
                Stroke {
                    width: 1.5 * zoom,
                    cap: LineCap::Round,
                    join: LineJoin::Round,
                    ..Stroke::default()
                },
            );
        }
        let shape = RRect::uniform(rect, 8.0 * zoom);
        canvas.rrect(shape, theme.surface_elevated);
        let edge = if index + 1 == STAGES.len() {
            theme.accent
        } else {
            theme.border
        };
        canvas.border(shape, RenderBorder::new(1.5 * zoom, edge));
    }
    canvas.finish()
}
