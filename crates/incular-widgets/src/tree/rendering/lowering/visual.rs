use super::super::super::*;
use super::super::{
    environment_text_scaler, physical_text_align, resolve_text_style, shared_text_style,
    text_field_style,
};
use crate::environment::DefaultTextParagraph;
use crate::tree::context::RuntimeLineHeightScaleFactorOverride;
pub(super) fn lower_visual(widget: &Widget, context: &DependencyContext) -> RenderKind {
    match widget.kind() {
        WidgetKind::Box { size, color } => RenderKind::Box {
            desired: *size,
            color: *color,
        },
        WidgetKind::Shape {
            path,
            fill,
            stroke,
            size,
        } => RenderKind::Shape {
            path: path.clone(),
            fill: fill.clone(),
            stroke: stroke.clone(),
            desired: size
                .unwrap_or_else(|| path.tight_bounds().map_or(Size::ZERO, |bounds| bounds.size)),
        },
        WidgetKind::CustomPaint {
            size,
            display_list,
            tight_bounds,
            painter,
            ..
        } => RenderKind::CustomPaint {
            desired: *size,
            display_list: display_list.clone(),
            tight_bounds: *tight_bounds,
            painter: painter.clone(),
        },
        WidgetKind::Colored {
            color,
            is_anti_alias,
            ..
        } => RenderKind::Colored {
            color: color.resolve().into(),
            is_anti_alias: *is_anti_alias,
        },
        WidgetKind::Decorated {
            size,
            background,
            border,
            radius,
            resolve_paint_radius,
            paint_position,
            hit_decoration,
            child,
            paint_child,
        } => RenderKind::Decorated {
            desired: *size,
            background: background.clone(),
            border: *border,
            radius: match hit_decoration {
                Some(DecorationHitGeometry::Box { decoration, .. }) if *resolve_paint_radius => {
                    let direction = context
                        .depend::<TextDirection>()
                        .unwrap_or(TextDirection::Ltr);
                    decoration
                        .effective_radius(direction)
                        .map_or(*radius, |radii| radii.to_corner_radii())
                }
                _ => *radius,
            },
            paint_position: *paint_position,
            has_content: child.is_some(),
            has_paint_child: paint_child.is_some(),
            // Only the canonical Flutter decoration path has the opaque
            // outline fill adjustment. Keep the low-level brush API intact.
            background_inset: if hit_decoration.is_some() {
                border
                    .filter(|border| border.color.alpha == 255)
                    .map_or(0., |border| border.width / 2.)
            } else {
                0.
            },
        },
        WidgetKind::Banner {
            message,
            text_direction,
            location,
            layout_direction,
            color,
            text_style,
            shadow,
            ..
        } => {
            let ambient_direction = context
                .depend::<TextDirection>()
                .unwrap_or(TextDirection::Ltr);
            RenderKind::Banner {
                message: message.clone(),
                text_direction: text_direction.unwrap_or(ambient_direction),
                location: *location,
                layout_direction: layout_direction.unwrap_or(ambient_direction),
                color: *color,
                text_style: text_style.clone(),
                shadow: *shadow,
            }
        }
        WidgetKind::Button(spec) => RenderKind::Button {
            desired: spec.size,
            color: spec.color,
            hover_color: spec.hover_color,
            pressed_color: spec.pressed_color,
            focused_color: spec.focused_color,
            disabled_color: spec.disabled_color,
            enabled: spec.enabled,
            focusable_when_disabled: spec.focusable_when_disabled,
        },
        WidgetKind::Text {
            text,
            style,
            style_source,
            align,
            text_width_basis,
            soft_wrap,
            max_lines,
            overflow,
            selection_color,
            device_pixel_ratio,
            text_direction,
            text_height_behavior,
            hyphens,
            text_scaler,
            spans,
            inline,
            strut,
            ..
        } => {
            // Unstated paragraph options inherit the nearest DefaultTextStyle.
            // Flutter: `textScaler ?? MediaQuery.textScalerOf(context)`.
            let scaler = text_scaler.unwrap_or_else(|| environment_text_scaler(context));
            let uses_ambient = *style_source == crate::tree::specs::TextStyleSource::Inherited;
            let (defaults, mut resolved_style) = if uses_ambient {
                (
                    context.depend::<DefaultTextParagraph>().unwrap_or_default(),
                    shared_text_style(style, context, Some(scaler)),
                )
            } else {
                // Raw RichText already specifies next-to-engine spans.
                // Only the higher-level Text widget applies inherited typography.
                let scaled = if scaler.scale(style.size).to_bits() == style.size.to_bits() {
                    Arc::clone(style)
                } else {
                    Arc::new(style.scaled(scaler))
                };
                (DefaultTextParagraph::default(), scaled)
            };
            if resolved_style.locale.is_none()
                && let Some(locale) =
                    crate::Localizations::maybe_locale_of(&BuildContext::new(context))
            {
                Arc::make_mut(&mut resolved_style).locale = Some(locale.to_string());
            }
            let spans = spans.as_ref().map(|runs| {
                runs.iter()
                    .map(|run| {
                        let mut style = if uses_ambient {
                            resolve_text_style(&run.style, context).scaled(scaler)
                        } else {
                            run.style.scaled(scaler)
                        };
                        if style.locale.is_none() {
                            style.locale = resolved_style.locale.clone();
                        }
                        StyledTextRun {
                            text: run.text.clone(),
                            style,
                            range: run.range.clone(),
                        }
                    })
                    .collect::<Arc<[_]>>()
            });
            let resolved_overflow = overflow
                .or_else(|| uses_ambient.then_some(resolved_style.overflow).flatten())
                .or(defaults.overflow)
                .unwrap_or(TextOverflow::Clip);
            let direction = text_direction
                .or_else(|| context.depend::<TextDirection>())
                .unwrap_or(TextDirection::Ltr);
            RenderKind::Text {
                text: text.clone(),
                style: resolved_style,
                // Start/End are direction-relative; the paragraph's resolved
                // text direction (explicit, else the ambient `Directionality`,
                // which build validation requires) makes them physical.
                align: physical_text_align(
                    align.or(defaults.align).unwrap_or(TextAlign::Start),
                    direction,
                ),
                text_direction: direction,
                width_policy: ParagraphWidthPolicy::new(
                    soft_wrap.or(defaults.soft_wrap).unwrap_or(true),
                    text_width_basis
                        .or(defaults.width_basis)
                        .unwrap_or_default(),
                ),
                max_lines: max_lines.unwrap_or(defaults.max_lines),
                overflow: resolved_overflow,
                device_pixel_ratio: device_pixel_ratio.unwrap_or_else(|| {
                    let context = crate::BuildContext::new(context);
                    context.media_query_device_pixel_ratio().unwrap_or_else(|| {
                        crate::View::maybe_of(&context)
                            .map_or(1.0, |view| view.metrics.scale_factor())
                    })
                }),
                selection_color: selection_color
                    .or_else(|| {
                        context
                            .depend::<crate::environment::DefaultSelectionData>()
                            .and_then(|style| style.selection_color)
                    })
                    .unwrap_or(crate::DefaultSelectionStyle::DEFAULT_COLOR),
                hyphens: *hyphens,
                height_behavior: text_height_behavior
                    .or(defaults.height_behavior)
                    .or_else(|| {
                        uses_ambient
                            .then(|| context.depend::<TextHeightBehavior>())
                            .flatten()
                    })
                    .unwrap_or_default(),
                spans,
                inline: inline.as_ref().map(|inline| Arc::new(inline.0.clone())),
                // TextPainter scales the strut font size with the text scaler;
                // an unset size is SkParagraph's 14.
                strut: strut.as_ref().map(|strut| {
                    let mut strut = (**strut).clone();
                    if uses_ambient
                        && let Some(height) = context
                            .depend::<crate::tree::context::RuntimeLineHeightScaleFactorOverride>()
                            .and_then(|value| value.0)
                    {
                        strut.height = Some(height);
                    }
                    strut.font_size = Some(scaler.scale(strut.font_size.unwrap_or(14.)));
                    Box::new(strut)
                }),
            }
        }
        WidgetKind::SelectableText { text, style, align } => RenderKind::SelectableText {
            text: text.clone(),
            style: shared_text_style(style, context, Some(environment_text_scaler(context))),
            align: *align,
        },
        WidgetKind::SelectionArea { .. } => RenderKind::SelectionArea,
        WidgetKind::SelectionContainer { .. } => RenderKind::SelectionContainer,
        WidgetKind::SelectionListener { .. } => RenderKind::SelectionListener,
        WidgetKind::IndexedSemantics { .. } => RenderKind::IndexedSemantics,
        WidgetKind::SemanticsDebugger {
            label_style,
            max_nodes,
            ..
        } => RenderKind::SemanticsDebugger {
            label_style: label_style.clone(),
            max_nodes: *max_nodes,
        },
        WidgetKind::Image {
            image,
            debug_image_label,
            width,
            height,
            scale,
            fit,
            repeat,
            alignment,
            sampling,
            is_anti_alias,
            blend_mode,
            center_slice,
            match_text_direction,
            source_effects,
            opacity_animation,
        } => {
            let mut source_effects = *source_effects;
            if let Some(opacity) = opacity_animation {
                use incular_animation::AnimationSource;
                opacity.changes().track();
                source_effects.opacity = incular_rendering::normalize_opacity(opacity.value());
            }
            let direction = if *match_text_direction
                || !matches!(alignment, crate::AlignmentGeometry::Physical(_))
            {
                context
                    .depend::<TextDirection>()
                    .unwrap_or(TextDirection::Ltr)
            } else {
                TextDirection::Ltr
            };
            RenderKind::Image {
                image: image.clone(),
                debug_image_label: debug_image_label.clone(),
                width: *width,
                height: *height,
                scale: *scale,
                fit: *fit,
                repeat: *repeat,
                alignment: alignment.resolve(direction),
                sampling: *sampling,
                is_anti_alias: *is_anti_alias,
                blend_mode: *blend_mode,
                center_slice: *center_slice,
                flip_horizontally: *match_text_direction && direction == TextDirection::Rtl,
                source_effects,
            }
        }
        WidgetKind::TextField(spec) => {
            let direction = spec
                .text_direction
                .or_else(|| context.depend::<TextDirection>());
            debug_assert!(
                direction.is_some(),
                "validated EditableText requires a direction"
            );
            let direction = direction.unwrap_or(TextDirection::Ltr);
            let resolved_locale = spec
                .locale
                .clone()
                .or_else(|| crate::Localizations::maybe_locale_of(&BuildContext::new(context)));
            let scaler = spec
                .text_scaler
                .unwrap_or_else(|| environment_text_scaler(context));
            let resolve_field_style = |style: &incular_text::TextStyle| {
                let (mut style, input_font_size) = text_field_style(style, context, scaler);
                if style.locale.is_none() {
                    style.locale = resolved_locale.as_ref().map(ToString::to_string);
                }
                (style, input_font_size)
            };
            let (style, input_font_size) = resolve_field_style(&spec.style);
            let strut = match spec.strut.as_deref() {
                Some(strut) if strut.font_size == Some(0.) => None,
                // Raw RenderEditable inline content uses its actual child
                // heights unless the caller explicitly requests a strut.
                None if spec.inline.is_some() => None,
                authored => {
                    let mut strut = authored.cloned().unwrap_or_else(|| {
                        incular_text::StrutStyle::new().force_strut_height(true)
                    });
                    strut.font_size = strut.font_size.map(|size| scaler.scale(size));
                    let font_size = strut.font_size.unwrap_or(style.size);
                    if let Some(height) = context
                        .depend::<RuntimeLineHeightScaleFactorOverride>()
                        .and_then(|value| value.0)
                    {
                        strut.height = Some(height);
                    } else if strut.height.is_none() {
                        strut.height = match style.line_height {
                            Some(incular_text::LineHeight::Multiplier(height)) => Some(height),
                            Some(incular_text::LineHeight::Absolute(height)) if font_size > 0. => {
                                Some(height / font_size)
                            }
                            _ => None,
                        };
                    }
                    Some(Box::new(strut))
                }
            };
            RenderKind::TextField(Box::new(TextFieldRender {
                controller: spec.controller.clone(),
                literal_spans: spec.literal_spans.clone(),
                inline: spec.inline.as_ref().map(|inline| inline.0.clone()),
                has_editable_overlays: spec.mounted_overlays.is_some(),
                desired: spec.size,
                style,
                input_font_size,
                strut,
                placeholder: spec.placeholder.clone(),
                placeholder_color: spec.placeholder_color,
                focused_border: spec.focused_border,
                focused_border_outset: spec.focused_border_outset,
                content_padding: spec.content_padding,
                clip_behavior: spec.clip_behavior,
                fixed_scroll_offset: spec.fixed_scroll_offset,
                scroll_controller: spec.scroll_controller.clone(),
                scroll_physics: spec.scroll_physics,
                allow_implicit_caret_scrolling: spec.allow_implicit_caret_scrolling,
                multiline: spec.multiline,
                center_single_line: spec.center_single_line,
                min_lines: spec.min_lines,
                max_lines: spec.max_lines,
                expands: spec.expands,
                force_line: spec.force_line,
                text_width_basis: spec.text_width_basis,
                text_height_behavior: spec
                    .text_height_behavior
                    .or_else(|| context.depend::<TextHeightBehavior>()),
                text_align: spec.text_align,
                text_direction: direction,
                enabled: spec.enabled,
                read_only: spec.read_only,
                obscure_text: spec.obscure_text,
                obscuring_character: spec.obscuring_character,
                cursor_width: spec.cursor_width,
                cursor_height: spec.cursor_height,
                cursor_radius: spec.cursor_radius,
                cursor_opacity_animates: spec.cursor_opacity_animates,
                show_cursor: spec.show_cursor,
                paint_cursor_above_text: spec.paint_cursor_above_text,
                painters: spec.painters.clone(),
                selection_handle_links: spec.selection_handle_links.clone(),
                cursor_color: spec.cursor_color,
                background_cursor_color: spec.background_cursor_color,
                selection_color: spec.selection_color,
                selection_height_style: spec.selection_height_style,
                selection_width_style: spec.selection_width_style,
                autocorrection_text_rect_color: spec.autocorrection_text_rect_color,
                spell_check_selection_color: spec
                    .spell_check
                    .as_ref()
                    .filter(|_| !spec.spell_check_suppressed)
                    .and_then(crate::SpellCheckConfiguration::suggestions_selection_color),
                misspelled_text_style: spec
                    .spell_check
                    .as_ref()
                    .filter(|_| !spec.spell_check_suppressed)
                    .and_then(crate::SpellCheckConfiguration::active_style)
                    .map(|style| resolve_field_style(style).0),
                paragraph_layout: spec.paragraph_layout,
            }))
        }
        _ => unreachable!("visual lowering received a non-visual widget"),
    }
}
