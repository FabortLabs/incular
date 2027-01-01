//! The outlines of shape elements.

use std::collections::HashMap;

use incular_core::{Offset, Rect};
use incular_rendering::Path;

use crate::{
    draw::{Scope, to_rect},
    values::{Axis, length, points},
    xml::{ElementId, Tree},
};

/// The outlines read so far. `<use>` asks for the same one many times, and
/// drawing it as one path shares its mesh.
#[derive(Default)]
pub(crate) struct Shapes {
    paths: HashMap<ElementId, (Path, bool)>,
    /// How often outlines cross themselves.
    pub(crate) crossings: HashMap<ElementId, usize>,
}

impl Shapes {
    /// The outline of a shape in its own coordinates, `None` if it draws
    /// nothing, and whether its path data has a mistake.
    pub(crate) fn outline(
        &mut self,
        tree: &Tree<'_>,
        id: ElementId,
        scope: &Scope<'_>,
    ) -> (Option<Path>, bool) {
        if tree.element(id).name != "path" {
            return (simple(tree, id, scope), false);
        }
        let (path, mistaken) = self.paths.entry(id).or_insert_with(|| {
            match Path::from_svg(tree.attribute(id, "d").unwrap_or_default()) {
                Ok(path) => (path, false),
                // Browsers draw the part before the mistake.
                Err(error) => (error.into_drawn(), true),
            }
        });
        (Some(path.clone()), *mistaken)
    }
}

fn simple(tree: &Tree<'_>, id: ElementId, scope: &Scope<'_>) -> Option<Path> {
    let read = |name, axis| {
        let text = tree.attribute(id, name)?;
        length(text, axis, scope.viewport, scope.style.font_size)
    };
    let x = |name| read(name, Axis::Horizontal).unwrap_or(0.);
    let y = |name| read(name, Axis::Vertical).unwrap_or(0.);
    let area = |x: f64, y: f64, width: f64, height: f64| {
        (width > 0. && height > 0.)
            .then(|| to_rect(kurbo::Rect::new(x, y, x + width, y + height)))
            .flatten()
    };
    let mut outline = Path::builder();
    match tree.element(id).name {
        "rect" => {
            let (width, height) = (x("width"), y("height"));
            let area = area(x("x"), y("y"), width, height)?;
            // One radius stands for both.
            let radius = |name, axis| read(name, axis).filter(|radius| *radius >= 0.);
            let (rx, ry) = (radius("rx", Axis::Horizontal), radius("ry", Axis::Vertical));
            let (rx, ry) = (rx.or(ry).unwrap_or(0.), ry.or(rx).unwrap_or(0.));
            let (rx, ry) = (rx.min(width / 2.), ry.min(height / 2.));
            if rx > 0. && ry > 0. {
                return Some(Path::elliptical_rounded_rect(
                    area,
                    [[rx as f32, ry as f32]; 4],
                ));
            }
            outline.add_rect(area);
        }
        name @ ("circle" | "ellipse") => {
            let (rx, ry) = if name == "circle" {
                let radius = read("r", Axis::Diagonal)?;
                (radius, radius)
            } else {
                let rx = read("rx", Axis::Horizontal);
                let ry = read("ry", Axis::Vertical);
                (rx.or(ry)?, ry.or(rx)?)
            };
            let oval: Rect = area(x("cx") - rx, y("cy") - ry, rx * 2., ry * 2.)?;
            outline.add_oval(oval);
        }
        "line" => {
            outline
                .move_to(Offset::new(x("x1") as f32, y("y1") as f32))
                .line_to(Offset::new(x("x2") as f32, y("y2") as f32));
        }
        name @ ("polyline" | "polygon") => {
            let vertices: Vec<Offset> = points(tree.attribute(id, "points")?)
                .into_iter()
                .map(|(x, y)| Offset::new(x as f32, y as f32))
                .collect();
            if vertices.len() < 2 {
                return None;
            }
            outline.add_polygon(&vertices, name == "polygon");
        }
        _ => return None,
    }
    Some(outline.build())
}
