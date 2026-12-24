//! Flutter-style debug overlays for render boxes that overflow.

use std::sync::OnceLock;

use incular_rendering::{GradientStop, GradientStops, LinearGradient, TileMode};
use incular_text::FontWeight;

use super::flex_overflow::overflow_pixels_text;
use super::*;

const FRACTION: f32 = 0.1;
const FONT_SIZE: f32 = 7.5;
const LABEL_PADDING: f32 = 1.0;

#[derive(Clone, Copy)]
enum Side {
    Left,
    Right,
    Top,
    Bottom,
}

impl Side {
    fn label(self) -> &'static str {
        match self {
            Self::Left => "LEFT",
            Self::Right => "RIGHT",
            Self::Top => "TOP",
            Self::Bottom => "BOTTOM",
        }
    }

    fn marker(self, size: Size) -> (Rect, Offset, f32) {
        let stripe_width = size.width * FRACTION;
        let stripe_height = size.height * FRACTION;
        let label_inset = FONT_SIZE + LABEL_PADDING;
        let (origin, stripe, label, angle) = match self {
            Self::Left => (
                Offset::ZERO,
                Size::new(stripe_width, size.height),
                Offset::new(label_inset, size.height * 0.5),
                std::f32::consts::FRAC_PI_2,
            ),
            Self::Right => (
                Offset::new(size.width * (1. - FRACTION), 0.),
                Size::new(stripe_width, size.height),
                Offset::new(size.width - label_inset, size.height * 0.5),
                -std::f32::consts::FRAC_PI_2,
            ),
            Self::Top => (
                Offset::ZERO,
                Size::new(size.width, stripe_height),
                Offset::new(size.width * 0.5, LABEL_PADDING),
                0.,
            ),
            Self::Bottom => (
                Offset::new(0., size.height * (1. - FRACTION)),
                Size::new(size.width, stripe_height),
                Offset::new(size.width * 0.5, size.height - label_inset),
                0.,
            ),
        };
        (Rect::from_origin_size(origin, stripe), label, angle)
    }
}

fn stripe_phase(x: f64, y: f64) -> f32 {
    // The projection onto (10, 10) advances one period when x+y adds 20.
    // Keep even a huge layout offset bounded before constructing the brush.
    let sum = x + y;
    if sum.is_finite() {
        sum.rem_euclid(20.) as f32
    } else {
        0.
    }
}

fn stripe_brush(phase: f32, marker: Rect) -> Brush {
    static GRADIENT: OnceLock<LinearGradient> = OnceLock::new();
    let mut gradient = GRADIENT
        .get_or_init(|| {
            let black = Color::rgba(0, 0, 0, 191);
            let yellow = Color::rgba(255, 255, 0, 191);
            let stops = GradientStops::new(vec![
                GradientStop {
                    offset: 0.25,
                    color: black,
                },
                GradientStop {
                    offset: 0.25,
                    color: yellow,
                },
                GradientStop {
                    offset: 0.75,
                    color: yellow,
                },
                GradientStop {
                    offset: 0.75,
                    color: black,
                },
            ]);
            let mut gradient = LinearGradient::new(Offset::ZERO, Offset::new(10., 10.), stops);
            gradient.tile_mode = TileMode::Repeated;
            gradient
        })
        .clone();
    // Flutter evaluates this gradient in paint-canvas coordinates. The
    // public Incular rect brush is rectangle-local, so shift only this brush.
    let offset = stripe_phase(
        f64::from(phase) + f64::from(marker.origin.x),
        f64::from(marker.origin.y),
    ) * 0.5;
    let origin = Offset::new(offset, offset);
    gradient.start = gradient.start - origin;
    gradient.end = gradient.end - origin;
    Brush::from(gradient)
}

impl WidgetTree {
    fn overflow_canvas_phase(&self, mut id: RenderObjectId) -> f32 {
        let mut x = 0.0_f64;
        let mut y = 0.0_f64;
        while let Some(node) = self.renders.get(id.0) {
            if super::painting::is_repaint_boundary(node.object.kind()) {
                break;
            }
            x += f64::from(node.offset.x);
            y += f64::from(node.offset.y);
            let Some(parent) = node.parent else { break };
            if !super::painting::is_repaint_boundary(
                self.render_live(parent, "paint parent is live")
                    .object
                    .kind(),
            ) && let Some(transform) = self.content_transform(parent)
                && transform.is_translation()
            {
                let offset = transform.translation_offset();
                x += f64::from(offset.x);
                y += f64::from(offset.y);
            }
            id = parent;
        }
        stripe_phase(x, y)
    }

    /// A pure placement change can reuse the row itself. Re-record only
    /// active debug markers when their canvas phase changes.
    pub(super) fn refresh_debug_overflow_phases(&mut self) {
        let Some(state) = self.flex_overflow_diagnostics.as_ref() else {
            return;
        };
        let changed: Vec<_> = state
            .indicator_phases
            .iter()
            .filter_map(|(&id, &phase)| (self.overflow_canvas_phase(id) != phase).then_some(id))
            .collect();
        for id in changed {
            self.mark_render_paint(id);
        }
    }

    fn set_debug_overflow_phase(&mut self, id: RenderObjectId, phase: Option<f32>) {
        if let Some(phase) = phase {
            self.flex_overflow_diagnostics
                .get_or_insert_with(Default::default)
                .indicator_phases
                .insert(id, phase);
        } else if let Some(state) = &mut self.flex_overflow_diagnostics {
            state.indicator_phases.remove(&id);
        }
    }

    /// Flutter paints diagnostics above the overflowing children. Record
    /// the exact physical sides; no marker should exist on a zero-area box.
    pub(super) fn paint_debug_overflow_indicator(
        &mut self,
        id: RenderObjectId,
        kind: &RenderKind,
        size: Size,
        out: &mut DisplayList,
    ) {
        if size.width <= 0. || size.height <= 0. {
            self.set_debug_overflow_phase(id, None);
            return;
        }
        self.set_debug_overflow_phase(id, None);
        match kind {
            RenderKind::Flex { .. } => {
                if let Some(overflow) = self.active_flex_overflow(id) {
                    let side = if overflow.axis.is_horizontal() {
                        Side::Right
                    } else {
                        Side::Bottom
                    };
                    let phase = self.overflow_canvas_phase(id);
                    self.set_debug_overflow_phase(id, Some(phase));
                    self.paint_overflow_side(side, overflow.pixels, size, phase, out);
                    self.publish_flex_overflow_on_paint(id, size);
                }
            }
            RenderKind::Unconstrained {
                clip_behavior: Clip::None,
                ..
            } => {
                let Some(child) = self
                    .renders
                    .get(id.0)
                    .and_then(|node| node.children.first())
                    .and_then(|child| self.renders.get(child.0))
                else {
                    return;
                };
                let left = f64::from(-child.offset.x).max(0.);
                let top = f64::from(-child.offset.y).max(0.);
                let right = (f64::from(child.offset.x) + f64::from(child.size.width)
                    - f64::from(size.width))
                .max(0.);
                let bottom = (f64::from(child.offset.y) + f64::from(child.size.height)
                    - f64::from(size.height))
                .max(0.);
                let sides = [
                    (Side::Left, left),
                    (Side::Right, right),
                    (Side::Top, top),
                    (Side::Bottom, bottom),
                ];
                if sides.iter().any(|(_, pixels)| *pixels > 0.) {
                    let phase = self.overflow_canvas_phase(id);
                    self.set_debug_overflow_phase(id, Some(phase));
                    for (side, pixels) in sides.into_iter().filter(|(_, pixels)| *pixels > 0.) {
                        self.paint_overflow_side(side, pixels, size, phase, out);
                    }
                    self.publish_constraint_overflow(
                        ConstraintOverflowDiagnostic {
                            render: id,
                            left,
                            top,
                            bottom,
                            right,
                        },
                        size,
                    );
                }
            }
            _ => {}
        }
    }

    fn paint_overflow_side(
        &mut self,
        side: Side,
        pixels: f64,
        size: Size,
        phase: f32,
        out: &mut DisplayList,
    ) {
        let (marker, label_offset, rotation) = side.marker(size);
        out.push(PaintCommand::RRect {
            rrect: RRect::uniform(marker, 0.),
            brush: stripe_brush(phase, marker),
        });
        let label = format!(
            "{} OVERFLOWED BY {} PIXELS",
            side.label(),
            overflow_pixels_text(pixels)
        );
        let color = Color::rgba(144, 0, 0, 255);
        let style = TextStyle::new()
            .size(FONT_SIZE)
            .font_weight(FontWeight::W800)
            .color(color);
        let layout = self.text_engine.get_mut().layout_with_options(
            &label,
            &style,
            TextLayoutOptions::new(None, TextAlign::Left),
        );
        let origin = Offset::new(-layout.metrics.size.width * 0.5, 0.);
        // A label is centered in its own local coordinates before it is
        // rotated around the marker's anchor. `then` applies its argument
        // first; reversing this order moves vertical labels off the canvas.
        let transform = CoreTransform::translation(label_offset)
            .then(CoreTransform::rotation(rotation))
            .then(CoreTransform::translation(origin));
        out.push(PaintCommand::PushTransform { transform });
        out.push(PaintCommand::Rect {
            rect: Rect::from_origin_size(Offset::ZERO, layout.metrics.size),
            color: Color::WHITE,
        });
        for line in layout.lines.iter() {
            for run in line.runs.iter() {
                out.push(PaintCommand::GlyphRun {
                    run: run.clone(),
                    color,
                });
            }
        }
        out.push(PaintCommand::PopTransform);
    }
}
