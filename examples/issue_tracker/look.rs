//! The colors, the text styles and the small painted marks of the tracker.

use super::issue_data::{Issue, Status};
use incular::prelude::*;
use incular::rendering::{Border as RenderBorder, Canvas};
use std::sync::Arc;

/// The width that a row keeps free on its left for the marks and on its right
/// for the project and the avatar.
pub(super) const ROW_LEADING: f32 = 66.0;
pub(super) const ROW_HEIGHT: f32 = 44.0;
pub(super) const PROJECT_WIDTH: f32 = 82.0;
pub(super) const AVATAR: f32 = 22.0;
pub(super) const ROW_MARGIN: f32 = 16.0;

#[derive(Clone, Copy, PartialEq)]
pub(super) struct Palette {
    pub(super) surface: Color,
    pub(super) sidebar: Color,
    pub(super) hover: Color,
    pub(super) selected: Color,
    pub(super) line: Color,
    pub(super) edge: Color,
    pub(super) ink: Color,
    pub(super) muted: Color,
    pub(super) faint: Color,
    pub(super) accent: Color,
    pub(super) on_accent: Color,
    pub(super) progress: Color,
}

pub(super) const LIGHT: Palette = Palette {
    surface: Color::WHITE,
    sidebar: Color::rgba(247, 248, 250, 255),
    hover: Color::rgba(246, 247, 249, 255),
    selected: Color::rgba(235, 241, 254, 255),
    line: Color::rgba(234, 236, 240, 255),
    edge: Color::rgba(216, 220, 227, 255),
    ink: Color::rgba(24, 26, 31, 255),
    muted: Color::rgba(95, 102, 115, 255),
    faint: Color::rgba(196, 201, 210, 255),
    accent: Color::rgba(43, 98, 227, 255),
    on_accent: Color::WHITE,
    progress: Color::rgba(214, 138, 16, 255),
};

pub(super) const DARK: Palette = Palette {
    surface: Color::rgba(25, 26, 30, 255),
    sidebar: Color::rgba(18, 19, 22, 255),
    hover: Color::rgba(32, 34, 39, 255),
    selected: Color::rgba(38, 46, 69, 255),
    line: Color::rgba(38, 40, 46, 255),
    edge: Color::rgba(58, 61, 69, 255),
    ink: Color::rgba(236, 237, 240, 255),
    muted: Color::rgba(155, 161, 174, 255),
    faint: Color::rgba(80, 85, 96, 255),
    accent: Color::rgba(126, 162, 255, 255),
    on_accent: Color::rgba(12, 24, 61, 255),
    progress: Color::rgba(240, 180, 70, 255),
};

pub(super) fn text_style(size: f32, weight: FontWeight, color: Color) -> TextStyle {
    TextStyle::new()
        .font_size(size)
        .font_weight(weight)
        .line_height_absolute((size * 1.5).round())
        .color(color)
}

/// The dot beside a project's name.
pub(super) fn project_color(project: &str) -> Color {
    match project {
        "Desktop" => Color::rgba(70, 121, 240, 255),
        "Mobile" => Color::rgba(26, 160, 148, 255),
        "Platform" => Color::rgba(217, 140, 30, 255),
        _ => Color::rgba(220, 84, 128, 255),
    }
}

/// The avatar behind white initials.
pub(super) fn person_color(name: &str) -> Color {
    match name.as_bytes().first() {
        Some(b'A') => Color::rgba(43, 98, 227, 255),
        Some(b'S') => Color::rgba(13, 125, 116, 255),
        Some(b'M') => Color::rgba(168, 94, 6, 255),
        Some(b'J') => Color::rgba(200, 45, 85, 255),
        _ => Color::rgba(82, 90, 105, 255),
    }
}

pub(super) fn initials(name: &str) -> String {
    name.split_whitespace()
        .filter_map(|word| word.chars().next())
        .take(2)
        .collect()
}

fn square(center: Offset, size: f32) -> Rect {
    let half = size / 2.0;
    Rect::from_origin_size(
        Offset::new(center.x - half, center.y - half),
        Size::new(size, size),
    )
}

pub(super) fn paint_disc(canvas: &mut Canvas, center: Offset, size: f32, color: Color) {
    canvas.rrect(RRect::uniform(square(center, size), size / 2.0), color);
}

/// A ring for open work, half filled while in progress, a check when done.
pub(super) fn paint_status(canvas: &mut Canvas, center: Offset, status: Status, colors: &Palette) {
    let ring = |canvas: &mut Canvas, color| {
        let shape = RRect::uniform(square(center, 14.0), 7.0);
        canvas.border(shape, RenderBorder::new(1.75, color));
    };
    let mut path = PathBuilder::default();
    match status {
        Status::Open => ring(canvas, colors.muted),
        Status::InProgress => {
            ring(canvas, colors.progress);
            let half_turn = std::f32::consts::PI;
            path.arc_to(square(center, 7.0), -half_turn / 2.0, half_turn, true)
                .close();
            canvas.fill_path(Arc::new(path.build()), colors.progress, FillRule::NonZero);
        }
        Status::Done => {
            paint_disc(canvas, center, 14.0, colors.accent);
            path.move_to(Offset::new(center.x - 3.0, center.y + 0.3))
                .line_to(Offset::new(center.x - 0.8, center.y + 2.5))
                .line_to(Offset::new(center.x + 3.2, center.y - 2.2));
            let stroke = Stroke {
                width: 1.6,
                cap: LineCap::Round,
                join: LineJoin::Round,
                ..Stroke::default()
            };
            canvas.stroke_path(Arc::new(path.build()), colors.on_accent, stroke);
        }
    }
}

/// Three bars, of which one to three are filled.
pub(super) fn paint_priority(canvas: &mut Canvas, center: Offset, level: u8, colors: &Palette) {
    for bar in 0..3_u8 {
        let height = 4.0 + 4.0 * f32::from(bar);
        let origin = Offset::new(
            center.x - 6.5 + 5.0 * f32::from(bar),
            center.y + 6.0 - height,
        );
        let color = if bar < level {
            colors.muted
        } else {
            colors.faint
        };
        canvas.rrect(
            RRect::uniform(Rect::from_origin_size(origin, Size::new(3.0, height)), 1.0),
            color,
        );
    }
}

pub(super) fn priority_level(priority: &str) -> u8 {
    match priority {
        "High" => 3,
        "Medium" => 2,
        _ => 1,
    }
}

/// The marks of a row, painted by one painter so that a row needs no widgets
/// beyond its button and its texts.
#[derive(Clone, PartialEq)]
pub(super) struct RowMarks {
    status: Status,
    priority: u8,
    project: Option<Color>,
    person: Color,
    colors: Palette,
}

impl RowMarks {
    pub(super) fn new(issue: Issue<'_>, compact: bool, colors: Palette) -> Self {
        Self {
            status: issue.status,
            priority: priority_level(issue.priority),
            project: (!compact).then(|| project_color(issue.project)),
            person: person_color(issue.owner),
            colors,
        }
    }
}

impl CustomPainter for RowMarks {
    fn paint(&self, size: Size) -> DisplayList {
        let mut canvas = Canvas::default();
        let middle = size.height / 2.0;
        paint_priority(
            &mut canvas,
            Offset::new(23.0, middle),
            self.priority,
            &self.colors,
        );
        paint_status(
            &mut canvas,
            Offset::new(47.0, middle),
            self.status,
            &self.colors,
        );
        let avatar = size.width - ROW_MARGIN - AVATAR;
        paint_disc(
            &mut canvas,
            Offset::new(avatar + AVATAR / 2.0, middle),
            AVATAR,
            self.person,
        );
        if let Some(color) = self.project {
            let dot = Offset::new(avatar - PROJECT_WIDTH + 4.0, middle);
            paint_disc(&mut canvas, dot, 8.0, color);
        }
        let divider = Rect::from_origin_size(
            Offset::new(0.0, size.height - 1.0),
            Size::new(size.width, 1.0),
        );
        canvas.rect(divider, self.colors.line);
        canvas.finish()
    }

    fn should_repaint(&self, old: &Self) -> bool {
        self != old
    }
}

/// One of the marks as a widget, for the detail pane and the sidebar.
#[derive(Clone, PartialEq)]
pub(super) enum Mark {
    Status(Status),
    Priority(u8),
    Dot(Color),
}

struct MarkPainter(Mark, Palette);

impl CustomPainter for MarkPainter {
    fn paint(&self, size: Size) -> DisplayList {
        let mut canvas = Canvas::default();
        let center = Offset::new(size.width / 2.0, size.height / 2.0);
        match &self.0 {
            Mark::Status(status) => paint_status(&mut canvas, center, *status, &self.1),
            Mark::Priority(level) => paint_priority(&mut canvas, center, *level, &self.1),
            Mark::Dot(color) => paint_disc(&mut canvas, center, 8.0, *color),
        }
        canvas.finish()
    }

    fn should_repaint(&self, old: &Self) -> bool {
        self.0 != old.0 || self.1 != old.1
    }
}

pub(super) fn mark(mark: Mark, colors: Palette) -> Widget {
    CustomPaint::from_painter(Size::new(16.0, 16.0), MarkPainter(mark, colors)).into()
}
