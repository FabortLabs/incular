//! Debug-only paint for explicit clipping render proxies.

use super::*;
use crate::{OvalBorder, ShapeBorder};
use incular_rendering::{
    GradientStop, GradientStops, LayerKind, LinearGradient, Path, Stroke, TileMode,
};
use incular_text::TextLayoutOptions;
use std::sync::LazyLock;

const INK: Color = Color::rgba(255, 0, 255, 255);
const LABEL_SIZE: f32 = 14.;

static OUTLINE: LazyLock<Brush> = LazyLock::new(|| {
    let mut gradient = LinearGradient::new(
        Offset::ZERO,
        Offset::new(10., 10.),
        GradientStops::new(vec![
            GradientStop {
                offset: 0.25,
                color: Color::TRANSPARENT,
            },
            GradientStop {
                offset: 0.25,
                color: INK,
            },
            GradientStop {
                offset: 0.75,
                color: INK,
            },
            GradientStop {
                offset: 0.75,
                color: Color::TRANSPARENT,
            },
        ]),
    );
    gradient.tile_mode = TileMode::Repeated;
    Brush::LinearGradient(gradient)
});

enum LabelPlacement {
    Left(f32),
    CenteredAbove(f32),
    Origin,
}

impl WidgetTree {
    pub(super) fn paint_debug_clip_shapes(&mut self, output: &mut DisplayList) {
        let mut stack: Vec<_> = self
            .root
            .and_then(|id| self.render_id(id))
            .into_iter()
            .collect();
        let mut marks = Vec::new();
        while let Some(render) = stack.pop() {
            let Some(node) = self.renders.get(render.0) else {
                continue;
            };
            if node.parked {
                continue;
            }
            stack.extend(
                node.children
                    .iter()
                    .copied()
                    .rev()
                    .filter(|&child| self.paints_child(render, child)),
            );
            if node.children.is_empty() {
                continue;
            }
            let Some(element) = self
                .element_for_render(render)
                .and_then(|id| self.elements.get(id.0))
            else {
                continue;
            };
            if !matches!(
                element.widget.kind(),
                WidgetKind::ClipRect { .. }
                    | WidgetKind::ClipRRect { .. }
                    | WidgetKind::ClipOval { .. }
                    | WidgetKind::ClipPath { .. }
            ) {
                continue;
            }
            let Some((kind, _)) = node
                .object
                .layers
                .clip()
                .and_then(|clip| self.compositor.layer(clip))
            else {
                // Clip.none has no attached clip layer.
                continue;
            };
            let (path, label) = match kind {
                LayerKind::ClipRect { rect, .. } => {
                    let mut path = Path::builder();
                    path.rounded_rect(*rect, CornerRadii::ZERO);
                    (
                        Arc::new(path.build()),
                        LabelPlacement::Left(rect.size.width / 8.),
                    )
                }
                LayerKind::ClipRRect { rrect, .. } => {
                    let mut path = Path::builder();
                    path.rounded_rect(rrect.rect, rrect.radii);
                    (
                        Arc::new(path.build()),
                        LabelPlacement::Left(rrect.radii.top_left),
                    )
                }
                LayerKind::ClipOval { rect, .. } => (
                    Arc::new(OvalBorder::new(crate::BorderSide::NONE).outer_path(*rect)),
                    LabelPlacement::CenteredAbove(rect.size.width),
                ),
                LayerKind::ClipPath { path, .. } => (path.clone(), LabelPlacement::Origin),
                _ => continue,
            };
            let world = self.render_world_transform(render);
            if world.has_drawable_area() {
                marks.push((world, path, label));
            }
        }
        if marks.is_empty() {
            return;
        }
        let style = TextStyle::new().font_size(LABEL_SIZE).color(INK);
        let text = self.text_engine.get_mut().layout_with_options(
            "✂",
            &style,
            TextLayoutOptions::new(None, incular_text::TextAlign::Start)
                .text_direction(TextDirection::Rtl),
        );
        for (world, path, label) in marks {
            output.push(PaintCommand::PushTransform { transform: world });
            output.push(PaintCommand::StrokePath {
                path,
                brush: OUTLINE.clone(),
                stroke: Stroke {
                    width: 2.,
                    ..Default::default()
                },
            });
            let origin = match label {
                LabelPlacement::Left(x) => Offset::new(x, -1.1 * LABEL_SIZE),
                LabelPlacement::CenteredAbove(width) => {
                    Offset::new((width - text.metrics.size.width) / 2., -1.1 * LABEL_SIZE)
                }
                LabelPlacement::Origin => Offset::ZERO,
            };
            output.push(PaintCommand::PushTransform {
                transform: CoreTransform::translation(origin),
            });
            for line in text.lines.iter() {
                for run in line.runs.iter() {
                    output.push(PaintCommand::GlyphRun {
                        run: run.clone(),
                        color: INK,
                    });
                }
            }
            output.push(PaintCommand::PopTransform);
            output.push(PaintCommand::PopTransform);
        }
    }
}
