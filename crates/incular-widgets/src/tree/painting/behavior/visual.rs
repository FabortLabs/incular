use super::super::*;

impl WidgetTree {
    pub(super) fn paint_visual_kind(
        &mut self,
        id: RenderObjectId,
        kind: &RenderKind,
        size: Size,
        cache: &mut DisplayList,
    ) -> Option<Color> {
        let focus_ring = match &kind {
            RenderKind::Button {
                color,
                focused_color,
                enabled,
                ..
            } => (self.button_state_live(id).focused && *enabled && color.alpha == 0)
                .then_some(*focused_color)
                .flatten(),
            _ => None,
        };
        match *kind {
            RenderKind::Box { color, .. } => {
                if color.alpha > 0 {
                    cache.push(PaintCommand::Rect {
                        rect: Rect::from_origin_size(Offset::ZERO, size),
                        color,
                    });
                }
            }
            RenderKind::Shape {
                ref path,
                ref fill,
                ref stroke,
                ..
            } => {
                if let Some(brush) = fill {
                    cache.push(PaintCommand::FillPath {
                        path: path.clone(),
                        brush: brush.clone(),
                        fill_rule: FillRule::NonZero,
                    });
                }
                if let Some((brush, stroke)) = stroke.as_deref() {
                    cache.push(PaintCommand::StrokePath {
                        path: path.clone(),
                        brush: brush.clone(),
                        stroke: *stroke,
                    });
                }
            }
            RenderKind::CustomPaint {
                ref drawing,
                ref painter,
                ..
            } => {
                // Flutter paints the painter before the child. The foreground
                // painter has a picture of its own, above the child.
                if let Some(painter) = painter {
                    cache.extend_from(&painter.paint(size));
                }
                if let Some(drawing) = drawing {
                    cache.extend_from(&drawing.list);
                    cache.set_picture_cache_hints(drawing.list.picture_cache_hints());
                }
            }
            RenderKind::Colored {
                ref color,
                is_anti_alias,
            } => {
                if size.width > 0. && size.height > 0. {
                    let rect = Rect::from_origin_size(Offset::ZERO, size);
                    let color = color.current();
                    cache.push(if is_anti_alias {
                        PaintCommand::Rect { rect, color }
                    } else {
                        PaintCommand::HardEdgeRect { rect, color }
                    });
                }
            }
            RenderKind::Decorated {
                ref background,
                border,
                radius,
                background_inset,
                ..
            } => {
                let rect = Rect::from_origin_size(Offset::ZERO, size);
                let fill_width = size.width - background_inset * 2.;
                let fill_height = size.height - background_inset * 2.;
                if let Some(brush) = background
                    && (background_inset == 0. || (fill_width > 0. && fill_height > 0.))
                {
                    let fill = if background_inset == 0. {
                        rect
                    } else {
                        Rect::from_origin_size(
                            Offset::new(background_inset, background_inset),
                            Size::new(fill_width, fill_height),
                        )
                    };
                    cache.push(PaintCommand::RRect {
                        rrect: RRect::new(fill, radius),
                        brush: brush.clone(),
                    });
                }
                if let Some(border) = border {
                    cache.push(PaintCommand::Border {
                        rrect: RRect::new(rect, radius),
                        border,
                    });
                }
            }
            RenderKind::Banner {
                location,
                layout_direction,
                color,
                ref text_style,
                ..
            } => {
                let geometry = crate::utilities::banner_geometry(size, location, layout_direction);
                cache.push(PaintCommand::PushTransform {
                    transform: CoreTransform::translation(geometry.translation),
                });
                cache.push(PaintCommand::PushTransform {
                    transform: CoreTransform::rotation(geometry.rotation),
                });
                if color.alpha > 0 {
                    cache.push(PaintCommand::Rect {
                        rect: geometry.rect,
                        color,
                    });
                }
                if let Some(layout) = self
                    .render_live(id, "retained render must remain live")
                    .text_layout_cloned()
                {
                    let text_offset = Offset::new(
                        geometry.rect.origin.x,
                        geometry.rect.origin.y
                            + (geometry.rect.size.height - layout.metrics.size.height) * 0.5,
                    );
                    cache.push(PaintCommand::PushTransform {
                        transform: CoreTransform::translation(text_offset),
                    });
                    for line in layout.lines.iter() {
                        for run in line.runs.iter() {
                            cache.push(PaintCommand::GlyphRun {
                                run: run.clone(),
                                color: text_style.effective_foreground_color(),
                            });
                        }
                    }
                    cache.push(PaintCommand::PopTransform);
                }
                cache.push(PaintCommand::PopTransform);
                cache.push(PaintCommand::PopTransform);
            }
            RenderKind::Button {
                color,
                hover_color,
                pressed_color,
                focused_color,
                disabled_color,
                border_radius,
                enabled,
                ..
            } => {
                let button = self.button_state_live(id);
                // Transparent buttons are commonly used as the retained
                // hit/semantic surface for compound controls (checkboxes,
                // switches, toggles, and radios).  Treat their focused
                // color as a focus ring instead of filling the entire
                // hit surface.  Filling a label row with the accent made
                // keyboard focus look like a stuck hover highlight and
                // obscured the control's actual state.
                let state_color = if button.pressed {
                    pressed_color.or(hover_color).or(focused_color)
                } else if button.hovered {
                    hover_color
                } else if button.focused {
                    focus_ring.map(|_| Color::TRANSPARENT)
                } else {
                    None
                };
                let base = if !enabled {
                    disabled_color.or(Some(color))
                } else {
                    state_color.or(Some(color))
                }
                .unwrap_or(color);
                if base.alpha > 0 {
                    cache.push(PaintCommand::RRect {
                        rrect: RRect::new(
                            Rect::from_origin_size(Offset::ZERO, size),
                            border_radius,
                        ),
                        brush: base.into(),
                    });
                }
            }
            RenderKind::CustomLayout {
                delegate: crate::custom_layout::CustomLayoutDelegate::RenderBox(ref cell),
            } => {
                let list =
                    crate::painting_effects::custom_paint::guarded_paint(cell.type_name(), || {
                        cell.read(|render| render.paint(size)).unwrap_or_default()
                    });
                cache.extend_from(&list);
            }
            _ => unreachable!("visual paint received a non-visual render kind"),
        }
        focus_ring
    }
}
