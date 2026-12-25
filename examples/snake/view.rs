//! Native Incular painting and overlays; no Ply, Macroquad, HTML, or images.

use incular::prelude::*;

use super::game::{Dir, GRID_CELLS, GRID_H, GRID_W, Game, Outcome};

pub const BACKGROUND: Color = Color::rgba(17, 18, 21, 255);
const BOARD_DARK: Color = Color::rgba(25, 27, 32, 255);
const BOARD_LIGHT: Color = Color::rgba(29, 31, 37, 255);
const BORDER: Color = Color::rgba(46, 49, 57, 255);
const HEAD: Color = Color::rgba(120, 226, 150, 255);
const BODY: [Color; 2] = [
    Color::rgba(86, 205, 128, 255),
    Color::rgba(52, 150, 190, 255),
];
const EYE: Color = Color::rgba(14, 38, 24, 255);
const FOOD: Color = Color::rgba(255, 107, 94, 255);
const TEXT: Color = Color::rgba(236, 237, 240, 255);
const MUTED: Color = Color::rgba(155, 161, 174, 255);
/// Segments between the two body colors.
const GRADIENT: usize = 16;
const CORNER: f32 = 12.0;
/// The widest cell, so that the board stays easy to overlook.
const MAX_CELL: f32 = 32.0;
const MARGIN: f32 = 20.0;
const HEADER: f32 = 52.0;
const FOOTER: f32 = 36.0;

pub fn root(game: Game, viewport: Size) -> Widget {
    let width = finite_extent(viewport.width, 1000.0);
    let height = finite_extent(viewport.height, 760.0);
    let cell = cell_size(width, height);
    let child: Widget = if cell > 0.0 {
        let board_width = GRID_W as f32 * cell;
        Column::new([
            row(board_width, HEADER, header(&game)),
            board(&game, cell),
            row(board_width, FOOTER, hint()),
        ])
        .main_axis_size(MainAxisSize::Min)
        .into()
    } else {
        SizedBox::shrink().into()
    };
    Container::new()
        .width(width)
        .height(height)
        .background(BACKGROUND)
        .alignment(Alignment::CENTER)
        .child(child)
        .into()
}

fn finite_extent(value: f32, fallback: f32) -> f32 {
    if value.is_finite() {
        value.max(0.0)
    } else {
        fallback
    }
}

pub(crate) fn cell_size(width: f32, height: f32) -> f32 {
    // All coordinates use logical pixels, so the native host handles DPI.
    let across = (width - 2.0 * MARGIN) / GRID_W as f32;
    let down = (height - 2.0 * MARGIN - HEADER - FOOTER) / GRID_H as f32;
    across.min(down).clamp(0.0, MAX_CELL)
}

fn row(width: f32, height: f32, child: Widget) -> Widget {
    SizedBox::from_size(Size::new(width, height))
        .child(child)
        .into()
}

fn header(game: &Game) -> Widget {
    Row::new([
        Widget::from(
            Text::new("Snake").style(text_style(20.0, TEXT).font_weight(FontWeight::W600)),
        ),
        Row::new([
            Text::new("Score").style(text_style(13.0, MUTED)),
            Text::new(game.score.to_string())
                .style(text_style(20.0, TEXT).font_weight(FontWeight::W600)),
        ])
        .main_axis_size(MainAxisSize::Min)
        .spacing(10.0)
        .into(),
    ])
    .main_axis_alignment(MainAxisAlignment::SpaceBetween)
    .into()
}

fn hint() -> Widget {
    Align::new(
        Alignment::BOTTOM_LEFT,
        Text::new("Steer with the arrow keys, WASD or a swipe").style(text_style(13.0, MUTED)),
    )
    .into()
}

fn board(game: &Game, cell: f32) -> Widget {
    let size = Size::new(GRID_W as f32 * cell, GRID_H as f32 * cell);
    let mut layers: Vec<Widget> =
        vec![RepaintBoundary::new(CustomPaint::new(size, artwork(game, cell))).into()];
    if !game.is_playing() {
        let (title, color) = match game.outcome {
            Outcome::Won => ("You win!", HEAD),
            _ => ("Game over", FOOD),
        };
        let lines = Column::new([
            Text::new(title).style(text_style(20.0, color).font_weight(FontWeight::W600)),
            Text::new("Press Space or tap to play again").style(text_style(13.0, MUTED)),
        ])
        .main_axis_size(MainAxisSize::Min)
        .spacing(6.0);
        layers.push(
            DecoratedBox::new(Padding::symmetric(24.0, 16.0, lines))
                .background(Color::rgba(17, 18, 21, 235))
                .border(Border::new(1.0, BORDER))
                .radius(12.0)
                .into(),
        );
    }
    SizedBox::from_size(size)
        .child(Stack::new(layers).alignment(Alignment::CENTER))
        .into()
}

fn text_style(size: f32, color: Color) -> TextStyle {
    TextStyle::new().font_size(size).color(color)
}

pub(crate) fn artwork(game: &Game, cell: f32) -> DisplayList {
    let size = Size::new(GRID_W as f32 * cell, GRID_H as f32 * cell);
    let bounds = Rect::from_origin_size(Offset::new(0.0, 0.0), size);
    let mut canvas = Canvas::default();
    canvas.save_clip_rrect(RRect::uniform(bounds, 10.0));
    canvas.rect(bounds, BOARD_DARK);

    // O(board area + snake length), rather than searching the snake for
    // every square.
    let corner = CORNER.min(cell * 0.45);
    let mut cells = [None; GRID_CELLS];
    for (index, &(x, y)) in game.snake.iter().enumerate() {
        cells[(y * GRID_W + x) as usize] = Some(index);
    }
    for y in 0..GRID_H {
        for x in 0..GRID_W {
            let index = cells[(y * GRID_W + x) as usize];
            let (color, radii) = match index {
                Some(0) => (HEAD, segment_corners(game, 0, corner)),
                Some(index) => (body_color(index), segment_corners(game, index, corner)),
                None if (x + y) % 2 == 0 => (BOARD_LIGHT, CornerRadii::ZERO),
                None => (BOARD_DARK, CornerRadii::ZERO),
            };
            let square = Rect::from_origin_size(
                Offset::new(x as f32 * cell, y as f32 * cell),
                Size::new(cell, cell),
            );
            canvas.rrect(RRect::new(square, radii), color);
        }
    }
    let dot = |canvas: &mut Canvas, x: f32, y: f32, radius: f32, color| {
        let square = Rect::from_origin_size(
            Offset::new((x - radius) * cell, (y - radius) * cell),
            Size::new(2.0 * radius * cell, 2.0 * radius * cell),
        );
        canvas.rrect(RRect::uniform(square, radius * cell), color);
    };
    if let Some((x, y)) = game.food {
        dot(&mut canvas, x as f32 + 0.5, y as f32 + 0.5, 0.36, FOOD);
    }
    // Two eyes, a little ahead of the middle of the head.
    let (x, y) = game.snake[0];
    let (dx, dy) = game.dir.delta();
    let (dx, dy) = (dx as f32, dy as f32);
    for side in [-0.2, 0.2] {
        let ahead = (x as f32 + 0.5 + 0.14 * dx, y as f32 + 0.5 + 0.14 * dy);
        dot(
            &mut canvas,
            ahead.0 + side * dy,
            ahead.1 + side * dx,
            0.09,
            EYE,
        );
    }
    canvas.restore();
    canvas.finish()
}

pub(crate) fn segment_corners(game: &Game, index: usize, radius: f32) -> CornerRadii {
    if index == 0 {
        return cap_corners(game.dir, radius);
    }
    if index + 1 == game.snake.len() {
        return Dir::between(game.snake[index - 1], game.snake[index])
            .map_or(CornerRadii::ZERO, |dir| cap_corners(dir, radius));
    }

    let position = game.snake[index];
    match (
        Dir::between(position, game.snake[index - 1]),
        Dir::between(position, game.snake[index + 1]),
    ) {
        (Some(Dir::Right), Some(Dir::Down)) | (Some(Dir::Down), Some(Dir::Right)) => {
            corners(radius, 0.0, 0.0, 0.0)
        }
        (Some(Dir::Left), Some(Dir::Down)) | (Some(Dir::Down), Some(Dir::Left)) => {
            corners(0.0, radius, 0.0, 0.0)
        }
        (Some(Dir::Left), Some(Dir::Up)) | (Some(Dir::Up), Some(Dir::Left)) => {
            corners(0.0, 0.0, radius, 0.0)
        }
        (Some(Dir::Right), Some(Dir::Up)) | (Some(Dir::Up), Some(Dir::Right)) => {
            corners(0.0, 0.0, 0.0, radius)
        }
        _ => CornerRadii::ZERO,
    }
}

fn cap_corners(direction: Dir, radius: f32) -> CornerRadii {
    match direction {
        Dir::Up => corners(radius, radius, 0.0, 0.0),
        Dir::Down => corners(0.0, 0.0, radius, radius),
        Dir::Left => corners(radius, 0.0, 0.0, radius),
        Dir::Right => corners(0.0, radius, radius, 0.0),
    }
}

fn corners(tl: f32, tr: f32, br: f32, bl: f32) -> CornerRadii {
    CornerRadii {
        top_left: tl,
        top_right: tr,
        bottom_right: br,
        bottom_left: bl,
    }
}

/// The body fades from one color to the other and back along its length.
pub(crate) fn body_color(index: usize) -> Color {
    let step = index.saturating_sub(1) % (2 * GRADIENT);
    let distance = step.min(2 * GRADIENT - step);
    BODY[0].lerp(&BODY[1], distance as f32 / GRADIENT as f32)
}
