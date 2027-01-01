//! Reads what a picture paints at a point, for pictures without layers.

use incular_core::{Color, Offset};
use incular_rendering::{Brush, DisplayList, FillRule, PaintCommand, expand_pictures};
use incular_svg::{SvgColors, SvgPicture};

pub(super) const RED: Color = Color::rgba(255, 0, 0, 255);
pub(super) const LIME: Color = Color::rgba(0, 255, 0, 255);
pub(super) const BLUE: Color = Color::rgba(0, 0, 255, 255);

/// A picture 100 units wide and high with `content`.
pub(super) fn picture(content: &str) -> SvgPicture {
    SvgPicture::parse(&format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 100 100">{content}</svg>"#
    ))
    .expect("an SVG picture")
}

/// The commands at the natural size and in the default colors.
pub(super) fn commands(picture: &SvgPicture) -> Vec<PaintCommand> {
    let list = picture.draw(1., SvgColors::default());
    expand_pictures(list.commands()).cloned().collect()
}

/// The brush seen at a point of `content`, `None` for nothing.
pub(super) fn brush_at(list: &DisplayList, x: f32, y: f32) -> Option<Brush> {
    let point = Offset::new(x, y);
    let mut inside = vec![true];
    let mut seen = None;
    for command in expand_pictures(list.commands()) {
        let (hit, brush) = match command {
            PaintCommand::FillPath {
                path,
                brush,
                fill_rule,
            } => (path.contains(point, *fill_rule), brush),
            PaintCommand::StrokePath {
                path,
                brush,
                stroke,
            } => (
                path.stroked(*stroke).contains(point, FillRule::NonZero),
                brush,
            ),
            PaintCommand::PushClipRRect { rrect, .. } => {
                let within = inside[inside.len() - 1] && rrect.rect.contains(point);
                inside.push(within);
                continue;
            }
            PaintCommand::PopClip => {
                inside.pop();
                continue;
            }
            other => panic!("{other:?} needs a renderer"),
        };
        if hit && inside[inside.len() - 1] {
            seen = Some(brush.clone());
        }
    }
    seen
}

/// The color seen at each point of `content`.
pub(super) fn colors_at<const N: usize>(
    content: &str,
    points: [(f32, f32); N],
) -> [Option<Color>; N] {
    let list = picture(content).draw(1., SvgColors::default());
    points.map(|(x, y)| {
        brush_at(&list, x, y).map(|brush| match brush {
            Brush::Solid(color) => color,
            other => panic!("{other:?} is no plain color"),
        })
    })
}

pub(super) fn color_at(content: &str, x: f32, y: f32) -> Option<Color> {
    colors_at(content, [(x, y)])[0]
}
