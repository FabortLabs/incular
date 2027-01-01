use super::super::*;
use crate::tree::text::{
    CaretOrigin, editable_caret_x, editable_content_clip, editable_cursor_alpha,
    editable_cursor_rect, editable_horizontal_max_scroll, editable_vertical_max_scroll,
    reveal_horizontal_caret, text_field_caret_geometry_with_origin,
};
use incular_rendering::{Brush, ClipCoverage, ClipIsolation};
use incular_text::{
    TextDecoration, TextDecorationFontMetrics, TextDecorationStyle, TextForegroundBlend,
    TextGeometry, TextStyle,
};

impl WidgetTree {
    // Shared paragraph paint order for retained widgets and custom canvases.
    pub(crate) fn record_paragraph(
        cache: &mut DisplayList,
        layout: &TextLayout,
        text: &str,
        style: &TextStyle,
        spans: Option<&[incular_text::StyledTextRun]>,
        layered: bool,
    ) {
        push_text_backgrounds(cache, layout, style.effective_background_color());
        push_text_shadows(cache, layout, &style.shadows, layered);
        push_styled_layout_runs(cache, layout, style, spans);
        if let Some(spans) =
            spans.filter(|runs| runs.iter().any(|run| has_text_decoration(&run.style)))
        {
            let mut metrics = DecorationMetricsCache::default();
            for line in layout.lines() {
                push_line_decorations(cache, line, text, spans, &mut metrics);
            }
        }
    }

    pub(super) fn paint_content_kind(
        &mut self,
        id: RenderObjectId,
        kind: &RenderKind,
        size: Size,
        cache: &mut DisplayList,
    ) {
        match *kind {
            RenderKind::Text {
                ref text,
                ref style,
                ref spans,
                ..
            } => {
                if let Some(layout) = self
                    .render_live(id, "retained render must remain live")
                    .text_layout_cloned()
                {
                    // An active fade has its own selection picture below
                    // the mask. The glyph source must not contain it.
                    if self
                        .render_live(id, "retained paragraph remains live")
                        .object
                        .layers
                        .paragraph_selection_picture()
                        .is_none()
                    {
                        self.paint_paragraph_selection(id, &layout, cache);
                    }
                    let layered = self
                        .render_live(id, "retained render must remain live")
                        .object
                        .layers
                        .shadow()
                        .is_some();
                    Self::record_paragraph(cache, &layout, text, style, spans.as_deref(), layered);
                    if spans.is_none() && has_text_decoration(style) {
                        let mut metrics = DecorationMetricsCache::default();
                        for line in layout.lines() {
                            let end = line.decoration_end(text);
                            push_text_decoration(
                                cache,
                                &mut LineDecorations::new(line),
                                0..end,
                                style,
                                &mut metrics,
                            );
                        }
                    }
                }
            }
            RenderKind::SelectableText { ref style, .. } => {
                let selection = self
                    .element_for_render(id)
                    .and_then(|element| self.static_selection_range(element));
                if let (Some(layout), Some(selection)) = (
                    self.render_live(id, "retained render must remain live")
                        .text_layout_cloned(),
                    selection,
                ) {
                    for rect in selection_rects(&layout, selection, 0., 0., 0.) {
                        cache.push(PaintCommand::Rect {
                            rect,
                            color: Color::rgba(72, 120, 220, 150),
                        });
                    }
                    push_text_backgrounds(cache, &layout, style.effective_background_color());
                    push_text_shadows(cache, &layout, &style.shadows, false);
                    push_foreground_runs(
                        cache,
                        &layout,
                        style.effective_foreground_color(),
                        style.effective_foreground_blend(),
                    );
                } else if let Some(layout) = self
                    .render_live(id, "retained render must remain live")
                    .text_layout_cloned()
                {
                    push_text_backgrounds(cache, &layout, style.effective_background_color());
                    push_text_shadows(cache, &layout, &style.shadows, false);
                    push_foreground_runs(
                        cache,
                        &layout,
                        style.effective_foreground_color(),
                        style.effective_foreground_blend(),
                    );
                }
            }
            RenderKind::SelectionArea
            | RenderKind::SelectionContainer
            | RenderKind::SelectionListener
            | RenderKind::IndexedSemantics
            | RenderKind::SemanticsDebugger { .. } => {}
            RenderKind::Image { image: None, .. } => {}
            RenderKind::Image {
                image: Some(ref image),
                scale,
                fit,
                repeat,
                alignment,
                sampling,
                is_anti_alias,
                center_slice,
                flip_horizontally,
                source_effects,
                ..
            } => {
                let bounds = Rect::from_origin_size(Offset::ZERO, size);
                if size.width <= 0.0 || size.height <= 0.0 {
                    return;
                }
                if center_slice.is_some() || flip_horizontally {
                    cache.extend_from(&crate::painting_effects::paint_image(
                        &crate::painting_effects::ImagePaint {
                            image: image.clone(),
                            scale,
                            fit: Some(fit),
                            alignment,
                            center_slice,
                            repeat,
                            flip_horizontally,
                            sampling,
                            is_anti_alias,
                            opacity: source_effects.paint_opacity,
                        },
                        bounds,
                    ));
                    return;
                }
                let intrinsic = image.decoded();
                let source = Rect::from_origin_size(
                    Offset::ZERO,
                    Size::new(intrinsic.width() as f32, intrinsic.height() as f32),
                );
                let (source, destination) =
                    image_fit_rects_scaled(source, bounds, fit, alignment, scale);
                if repeat == ImageRepeat::NoRepeat || destination.size == bounds.size {
                    cache.push(PaintCommand::Image {
                        image: image.clone(),
                        source,
                        destination,
                        sampling,
                        is_anti_alias,
                        opacity: source_effects.paint_opacity,
                    });
                } else {
                    // The repeat clip has Canvas.clipRect's default AA
                    // even when antialiasing on each tile is disabled.
                    cache.push(PaintCommand::PushClipRRect {
                        rrect: RRect::uniform(bounds, 0.0),
                        coverage: ClipCoverage::AntiAlias,
                        isolation: None,
                    });
                    for destination in image_repeat_destinations(destination, bounds, repeat) {
                        cache.push(PaintCommand::Image {
                            image: image.clone(),
                            source,
                            destination,
                            sampling,
                            is_anti_alias,
                            opacity: source_effects.paint_opacity,
                        });
                    }
                    cache.push(PaintCommand::PopClip);
                }
            }
            RenderKind::TextField(ref field) => {
                let TextFieldRender {
                    ref controller,
                    ref style,
                    ref placeholder,
                    placeholder_color,
                    focused_border,
                    focused_border_outset,
                    content_padding,
                    multiline,
                    obscure_text,
                    obscuring_character,
                    cursor_width,
                    cursor_radius,
                    cursor_opacity_animates,
                    show_cursor,
                    paint_cursor_above_text,
                    cursor_color,
                    background_cursor_color,
                    selection_color,
                    selection_height_style,
                    selection_width_style,
                    autocorrection_text_rect_color,
                    spell_check_selection_color,
                    ..
                } = **field;
                let (
                    layout,
                    focused,
                    scroll_x,
                    scroll_y,
                    revealed,
                    decorations,
                    cursor_frame,
                    floating_cursor,
                    autocorrection_prompt,
                ) = {
                    let node = self.render_live(id, "retained render must remain live");
                    let state = self.text_field_state_live(id);
                    (
                        node.field_layout(),
                        state.focused,
                        state.scroll_x,
                        state.scroll_y,
                        state.revealed,
                        state.decorations.clone(),
                        state.cursor_frame,
                        state.floating_cursor,
                        state.autocorrection_prompt.as_ref().and_then(
                            |(owner, revision, range)| {
                                (owner == controller).then_some((*revision, *range))
                            },
                        ),
                    )
                };
                let alternate_selection_color = spell_check_selection_color.filter(|_| {
                    self.element_for_render(id)
                        .is_some_and(|element| self.text_field_spell_check_menu_visible(element))
                });
                let selection_color = alternate_selection_color.or(selection_color);
                let (value_selection, value_empty) =
                    (controller.selection(), controller.text_len() == 0);
                let reveal_key = (controller.revisions().0, value_selection, focused, size);
                // In a read-only field, mounting or simply gaining focus
                // does not reveal the pre-existing selection. A subsequent
                // change within the focused field can still reveal it.
                let reveal = field.implicit_scroll_enabled()
                    && revealed != Some(reveal_key)
                    && controller.selection_if_set().is_some()
                    && (!field.read_only || (focused && revealed.is_some_and(|old| old.2)));
                let has_layout = layout.is_some();
                let mask = obscure_text.then_some(obscuring_character);
                let shows_placeholder = value_empty
                    && with_text_field_display(controller, placeholder, mask, |display| {
                        display == placeholder.as_str()
                    });
                let initial_scroll = field.scroll_offset(scroll_x, scroll_y);
                let mut active_scroll_x = initial_scroll.x;
                let mut active_scroll_y = initial_scroll.y;
                let mut painter_recording = None;
                let mut inline_geometry = None;
                if let Some(layout) = layout {
                    let mut isolated_clip = None;
                    let (caret, caret_y, caret_height) = text_field_caret_geometry_with_origin(
                        &layout,
                        value_selection.extent,
                        controller.caret_affinity(),
                        value_empty,
                        field,
                        // The horizontal reveal uses the full caret even
                        // when its paint is intentionally disabled.
                        if (reveal && !multiline)
                            || (focused
                                && show_cursor
                                && value_selection.base == value_selection.extent)
                        {
                            CaretOrigin::Painted
                        } else {
                            CaretOrigin::Logical
                        },
                    );
                    let available = (size.width - content_padding.horizontal()).max(0.);
                    if !multiline && field.fixed_scroll_offset.is_none() {
                        if reveal {
                            active_scroll_x = reveal_horizontal_caret(
                                active_scroll_x,
                                editable_caret_x(field, size.width, caret),
                                cursor_width,
                                available,
                            );
                        }
                        if reveal || field.scroll_controller.is_none() {
                            active_scroll_x = active_scroll_x.clamp(
                                0.,
                                editable_horizontal_max_scroll(field, &layout, available),
                            );
                        }
                    }
                    let top = text_field_content_top(
                        field,
                        size.height,
                        layout.metrics().line_height,
                        content_padding,
                    );
                    if multiline && field.fixed_scroll_offset.is_none() {
                        let viewport = (size.height - content_padding.vertical()).max(0.);
                        if reveal && caret_y - active_scroll_y < 0. {
                            active_scroll_y = caret_y;
                        } else if reveal && caret_y + caret_height - active_scroll_y > viewport {
                            active_scroll_y = caret_y + caret_height - viewport;
                        }
                        if reveal || field.scroll_controller.is_none() {
                            active_scroll_y = active_scroll_y
                                .clamp(0., editable_vertical_max_scroll(&layout, viewport));
                        }
                    }
                    let clip = editable_content_clip(
                        field,
                        &layout,
                        size,
                        Offset::new(active_scroll_x, active_scroll_y),
                    );
                    if field.inline.is_some()
                        && self.renders.get(id.0).is_some_and(|node| {
                            !node.children.is_empty()
                                && node
                                    .inline_visible_children()
                                    .is_none_or(|visible| !visible.is_empty())
                        })
                    {
                        inline_geometry = Some((
                            Offset::new(
                                content_padding.left - active_scroll_x,
                                top - active_scroll_y,
                            ),
                            clip.map(|rect| (rect, field.clip_behavior)),
                        ));
                    }
                    if let Some(rect) = clip {
                        match field.clip_behavior {
                            Clip::None => unreachable!("an unclipped editor has no clip bounds"),
                            Clip::HardEdge => cache.push(PaintCommand::PushClip { rect }),
                            Clip::AntiAlias => cache.push(PaintCommand::PushClipRRect {
                                rrect: RRect::uniform(rect, 0.0),
                                coverage: ClipCoverage::AntiAlias,
                                isolation: None,
                            }),
                            Clip::AntiAliasWithSaveLayer => {
                                // The editable picture has exactly one isolated
                                // clip. Its own layer ID gives the renderer a
                                // stable cache key without isolating its border.
                                let layer = self
                                    .render_live(id, "retained editor")
                                    .object
                                    .layers
                                    .picture
                                    .expect("editor picture layer");
                                let state = self.text_field_state_live_mut(id);
                                state.clip_picture_generation =
                                    state.clip_picture_generation.wrapping_add(1);
                                isolated_clip = Some(cache.commands().len());
                                cache.push(PaintCommand::PushClipRRect {
                                    rrect: RRect::uniform(rect, 0.0),
                                    coverage: ClipCoverage::AntiAliasWithSaveLayer,
                                    isolation: Some(ClipIsolation {
                                        layer,
                                        generation: state.clip_picture_generation,
                                    }),
                                });
                            }
                        }
                    }
                    if focused
                        && let (Some(color), Some((revision, range))) =
                            (autocorrection_text_rect_color, autocorrection_prompt)
                        && revision == reveal_key.0
                        && !range.is_empty()
                    {
                        let range = TextRange::new(
                            text_field_display_offset(controller, range.start, mask, &layout),
                            text_field_display_offset(controller, range.end, mask, &layout),
                        );
                        for rect in selection_rects(
                            &layout,
                            range,
                            active_scroll_x - content_padding.left,
                            active_scroll_y,
                            top,
                        ) {
                            cache.push(PaintCommand::Rect { rect, color });
                        }
                    }
                    let selection = value_selection.range();
                    // Raw EditableText paints a valid configured selection
                    // even without focus. Focus still controls the caret,
                    // prompt, and interactive overlays.
                    if !selection.is_empty()
                        && let Some(selection_color) = selection_color
                    {
                        let selection = TextRange::new(
                            text_field_display_offset(controller, selection.start, mask, &layout),
                            text_field_display_offset(controller, selection.end, mask, &layout),
                        );
                        let paint_offset = Offset::new(
                            content_padding.left - active_scroll_x,
                            top - active_scroll_y,
                        );
                        for selection_box in layout.boxes_for_selection(
                            selection,
                            selection_height_style,
                            selection_width_style,
                        ) {
                            let rect = Rect::from_origin_size(
                                selection_box.rect.origin + paint_offset,
                                selection_box.rect.size,
                            );
                            cache.push(PaintCommand::Rect {
                                rect,
                                color: selection_color,
                            });
                        }
                    }
                    // Flutter's cursor painter only paints a valid, collapsed
                    // selection, below the glyphs by default.
                    let caret_alpha = cursor_frame.sampled_alpha().unwrap_or_else(|| {
                        editable_cursor_alpha(
                            cursor_color.alpha,
                            controller
                                .caret_opacity(incular_core::time::now(), cursor_opacity_animates),
                        )
                    });
                    let apple_view = self.editable_apple_view(id);
                    let shape_caret = |x, y, height| {
                        editable_cursor_rect(
                            field,
                            Offset::new(
                                editable_caret_x(field, size.width, x) - active_scroll_x
                                    + content_padding.left,
                                top + y - active_scroll_y,
                            ),
                            height,
                            apple_view,
                        )
                    };
                    let regular_caret = |rect: Rect, color: Color| {
                        (rect.size.width > 0.0 && rect.size.height > 0.0).then(|| {
                            if cursor_radius > 0.0 {
                                PaintCommand::RRect {
                                    rrect: RRect::uniform(rect, cursor_radius),
                                    brush: color.into(),
                                }
                            } else {
                                PaintCommand::Rect { rect, color }
                            }
                        })
                    };
                    let mut background_caret = None;
                    let mut caret_command = None;
                    if focused
                        && show_cursor
                        && selection.is_empty()
                        && controller.selection_if_set().is_some()
                    {
                        if let Some(floating) = floating_cursor {
                            if let (Some(color), Some((position, affinity))) =
                                (background_cursor_color, floating.anchor)
                            {
                                let (x, y, height) = text_field_caret_geometry_with_origin(
                                    &layout,
                                    position,
                                    affinity,
                                    value_empty,
                                    field,
                                    CaretOrigin::Painted,
                                );
                                let anchor = shape_caret(x, y, height);
                                let dx = floating.rect.origin.x - anchor.origin.x
                                    + (floating.rect.size.width - anchor.size.width) * 0.5;
                                let dy = floating.rect.origin.y - anchor.origin.y
                                    + (floating.rect.size.height - anchor.size.height) * 0.5;
                                // RenderEditable suppresses overlapping carets using
                                // their centers and a strict 15 logical pixel cutoff.
                                if dx * dx + dy * dy >= 15. * 15. {
                                    background_caret = regular_caret(anchor, color);
                                }
                            }
                            caret_command = Some(PaintCommand::RRect {
                                rrect: RRect::uniform(floating.rect, 1.),
                                brush: Color {
                                    alpha: 191,
                                    ..cursor_color
                                }
                                .into(),
                            });
                        } else if caret_alpha > 0 {
                            caret_command = regular_caret(
                                shape_caret(caret, caret_y, caret_height),
                                Color {
                                    alpha: caret_alpha,
                                    ..cursor_color
                                },
                            );
                        }
                    }
                    if !paint_cursor_above_text {
                        if let Some(command) = background_caret.take() {
                            cache.push(command);
                        }
                        if let Some(command) = caret_command.take() {
                            cache.push(command);
                        }
                    }
                    let text_origin = Offset::new(
                        content_padding.left - active_scroll_x,
                        top - active_scroll_y,
                    );
                    let painter_context =
                        field
                            .painters
                            .as_ref()
                            .map(|_| crate::EditableTextPaintContext {
                                size,
                                text_origin,
                                scroll_offset: Offset::new(active_scroll_x, active_scroll_y),
                                caret: shape_caret(caret, caret_y, caret_height),
                                selection: controller.selection_if_set(),
                                focused,
                            });
                    let background_start = cache.commands().len();
                    if let (Some(painter), Some(context)) = (
                        field.painters.as_ref().and_then(|p| p.background.as_ref()),
                        painter_context,
                    ) {
                        painter.record(context, cache);
                    }
                    let background_end = cache.commands().len();
                    cache.push(PaintCommand::PushTransform {
                        transform: CoreTransform::translation(text_origin),
                    });
                    let color = if shows_placeholder {
                        placeholder_color
                    } else {
                        // Uniform rich spans have no per-range color table.
                        // Their own foreground still wins over the field's
                        // base style in that fast path.
                        field
                            .literal_spans
                            .as_ref()
                            .filter(|spans| !field.obscure_text && spans.is_current(controller))
                            .and_then(|spans| spans.leading_foreground_color(style))
                            .unwrap_or_else(|| style.effective_foreground_color())
                    };
                    // Only lines inside the clipped viewport, padded for
                    // overhanging glyphs: a long document otherwise emits every
                    // line on each keystroke and caret blink.
                    let pad = layout.metrics().line_height.max(style.size) * 2.;
                    let visible_top = active_scroll_y - top - pad;
                    let color_runs = if shows_placeholder {
                        &[][..]
                    } else {
                        layout.color_runs()
                    };
                    let visible_bottom = visible_top + size.height + pad * 2.;
                    let lines = || {
                        if clip.is_some() {
                            layout.lines_between(visible_top, visible_bottom)
                        } else {
                            layout.lines()
                        }
                    };
                    for line in lines() {
                        if color_runs.is_empty() {
                            push_line_runs(cache, line, color);
                        } else {
                            push_colored_line_runs(cache, line, color, color_runs);
                        }
                    }
                    // Decorations paint over the glyphs, as SkParagraph's
                    // `TextLine::paint` draws them after the text.
                    if !shows_placeholder && !decorations.is_empty() {
                        let mut metrics = DecorationMetricsCache::default();
                        with_text_field_display(controller, placeholder, mask, |display| {
                            for line in lines() {
                                push_line_decorations(
                                    cache,
                                    line,
                                    display,
                                    &decorations,
                                    &mut metrics,
                                );
                            }
                        });
                    }
                    cache.push(PaintCommand::PopTransform);
                    if let Some(command) = background_caret {
                        cache.push(command);
                    }
                    if let Some(command) = caret_command {
                        cache.push(command);
                    }
                    let foreground_start = cache.commands().len();
                    if let (Some(painter), Some(context)) = (
                        field.painters.as_ref().and_then(|p| p.foreground.as_ref()),
                        painter_context,
                    ) {
                        painter.record(context, cache);
                    }
                    painter_recording = painter_context.map(|context| {
                        crate::editable_paint::EditorPaintRecording {
                            context,
                            slots: [
                                background_start..background_end,
                                foreground_start..cache.commands().len(),
                            ],
                            isolated_clip,
                            pending: 0,
                        }
                    });
                    if clip.is_some() {
                        cache.push(PaintCommand::PopClip);
                    }
                }
                if focused && let Some((border, radius)) = focused_border {
                    let outset = focused_border_outset;
                    let rect = Rect::from_origin_size(
                        Offset::new(-outset.left, -outset.top),
                        Size::new(
                            size.width + outset.left + outset.right,
                            size.height + outset.top + outset.bottom,
                        ),
                    );
                    cache.push(PaintCommand::Border {
                        rrect: RRect::uniform(rect, radius),
                        border,
                    });
                }
                if reveal
                    && has_layout
                    && let Some(scroll) = &field.scroll_controller
                {
                    let target = if multiline {
                        active_scroll_y
                    } else {
                        active_scroll_x
                    };
                    if target != scroll.offset() {
                        self.pending_editable_scroll_reveals.push((
                            id,
                            scroll.clone(),
                            scroll.revision(),
                            target,
                        ));
                    }
                }
                if let Some(node) = self.renders.get_mut(id.0)
                    && node
                        .object
                        .layers
                        .update_editable_inline_layers(&mut self.compositor, inline_geometry)
                    && let Some(element) = self.element_for_render(id)
                {
                    self.sync_render_children(element);
                }
                let state = self.text_field_state_live_mut(id);
                match (state.editable_paint.as_deref_mut(), painter_recording) {
                    (Some(slot), Some(recording)) => *slot = recording,
                    (None, Some(recording)) => state.editable_paint = Some(Box::new(recording)),
                    (_, None) => state.editable_paint = None,
                }
                state.spell_selection_visible = alternate_selection_color.is_some();
                if field.fixed_scroll_offset.is_none() {
                    state.scroll_x = active_scroll_x;
                    state.scroll_y = active_scroll_y;
                    if has_layout {
                        state.revealed = Some(reveal_key);
                    }
                }
            }
            _ => unreachable!("content paint received a non-content render kind"),
        }
    }
}

fn push_text_backgrounds(cache: &mut DisplayList, layout: &TextLayout, color: Option<Color>) {
    for background in layout.backgrounds.as_deref().unwrap_or_default() {
        if let Some(color) = background.color_override.or(color)
            && color.alpha > 0
        {
            cache.push(PaintCommand::Rect {
                rect: background.rect,
                color,
            });
        }
    }
}

fn push_layout_runs(cache: &mut DisplayList, layout: &TextLayout, color: Color) {
    for line in layout.lines.iter() {
        for run in line.runs.iter() {
            cache.push(PaintCommand::GlyphRun {
                run: run.clone(),
                color,
            });
        }
    }
}

/// Paints `shadows` beneath the text in list order, as Flutter's paragraph
/// painter does: each is the glyphs again, offset and in the shadow color.
/// When `layered`, the render's drop-shadow layer already draws the blurred
/// shadow [`crate::utilities::layered_text_shadow`] picks, so it is skipped here; any further
/// blurred shadow is drawn sharp.
fn push_text_shadows(
    cache: &mut DisplayList,
    layout: &TextLayout,
    shadows: &[incular_text::TextShadow],
    layered: bool,
) {
    let skipped = layered
        .then(|| crate::utilities::layered_text_shadow(shadows))
        .flatten();
    let mut skipped_once = false;
    for shadow in shadows {
        if shadow.color.alpha == 0 {
            continue;
        }
        if !skipped_once && Some(*shadow) == skipped {
            skipped_once = true;
            continue;
        }
        let moved = shadow.offset != Offset::ZERO;
        if moved {
            cache.push(PaintCommand::PushTransform {
                transform: CoreTransform::translation(shadow.offset),
            });
        }
        push_layout_runs(cache, layout, shadow.color);
        if moved {
            cache.push(PaintCommand::PopTransform);
        }
    }
}

/// Paints a paragraph whose spans may carry different foregrounds. A
/// change of color or coverage mode is a paint-only split in a shaped run.
fn push_styled_layout_runs(
    cache: &mut DisplayList,
    layout: &TextLayout,
    style: &TextStyle,
    spans: Option<&[incular_text::StyledTextRun]>,
) {
    if style.foreground_paint.is_some()
        || spans.is_some_and(|spans| {
            spans
                .iter()
                .any(|span| span.style.foreground_paint.is_some())
        })
    {
        push_outline_foregrounds(cache, layout, style, spans.unwrap_or_default());
        return;
    }
    if layout.color_runs.is_empty() {
        // Shaping omits the run table when every span uses the same
        // foreground. That uniform foreground can still override the
        // inherited Text widget style, including in nested WidgetSpans.
        let uniform = spans
            .and_then(|spans| spans.iter().find(|run| !run.range.is_empty()))
            .map_or(style, |run| &run.style);
        push_foreground_runs(
            cache,
            layout,
            uniform.effective_foreground_color(),
            uniform.effective_foreground_blend(),
        );
        return;
    }
    let foreground = (
        style.effective_foreground_color(),
        style.effective_foreground_blend(),
    );
    let paint_at = |byte: u32| {
        let byte = byte as usize;
        let index = layout
            .color_runs
            .partition_point(|run| run.range.start <= byte);
        index
            .checked_sub(1)
            .map(|index| &layout.color_runs[index])
            .filter(|run| byte < run.range.end)
            .map_or(foreground, |run| (run.color, run.blend))
    };
    for line in layout.lines.iter() {
        for run in line.runs.iter() {
            push_glyph_segments(cache, run, foreground, paint_at);
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
enum GlyphForeground<'a> {
    Atlas(Color, TextForegroundBlend),
    Outline(&'a incular_rendering::Paint),
}

impl<'a> GlyphForeground<'a> {
    fn from_style(style: &'a TextStyle) -> Self {
        style.foreground_paint.as_deref().map_or_else(
            || {
                Self::Atlas(
                    style.effective_foreground_color(),
                    style.effective_foreground_blend(),
                )
            },
            Self::Outline,
        )
    }
}

/// Paint explicit outlines in the paragraph's coordinates. A shader therefore
/// continues through adjacent glyphs without restarting in each glyph's box.
fn push_outline_foregrounds(
    cache: &mut DisplayList,
    layout: &TextLayout,
    style: &TextStyle,
    spans: &[incular_text::StyledTextRun],
) {
    use incular_rendering::{FillRule, PaintStyle};

    let fallback = GlyphForeground::from_style(style);
    // Uniform paragraphs may use retained hard-line composition whose glyph
    // clusters are local to each subparagraph. They require no range lookup.
    let uniform = spans
        .first()
        .map(|span| GlyphForeground::from_style(&span.style))
        .filter(|first| {
            spans
                .iter()
                .all(|span| GlyphForeground::from_style(&span.style) == *first)
        });
    let foreground_at = |offset: u32| {
        uniform.unwrap_or_else(|| {
            let offset = offset as usize;
            let i = spans.partition_point(|span| span.range.start <= offset);
            i.checked_sub(1)
                .and_then(|i| spans.get(i))
                .filter(|span| offset < span.range.end)
                .map_or(fallback, |span| GlyphForeground::from_style(&span.style))
        })
    };
    let push =
        |cache: &mut DisplayList, run: &Arc<incular_rendering::GlyphRun>, range, paint| match paint
        {
            GlyphForeground::Atlas(color, blend) => {
                push_glyph_segment(cache, run, range, (color, blend));
            }
            // A colour glyph ignores shaders and strokes, and only fades.
            GlyphForeground::Outline(paint) if run.font.has_color_glyphs() => {
                let color = match paint.brush_value() {
                    Brush::Solid(color) => *color,
                    _ => Color::BLACK,
                };
                push_glyph_segment(cache, run, range, (color, TextForegroundBlend::SrcOver));
            }
            GlyphForeground::Outline(paint) => {
                let Some(path) = incular_text::glyph_outline(run, range) else {
                    return;
                };
                let path = Arc::new(path);
                cache.push(match paint.style_value() {
                    PaintStyle::Fill => PaintCommand::FillPath {
                        path,
                        brush: paint.brush_value().clone(),
                        fill_rule: FillRule::NonZero,
                    },
                    PaintStyle::Stroke => PaintCommand::StrokePath {
                        path,
                        brush: paint.brush_value().clone(),
                        stroke: paint.stroke_value(),
                    },
                });
            }
        };
    for line in layout.lines.iter() {
        for run in line.runs.iter() {
            let Some(first) = run.glyphs.first() else {
                continue;
            };
            let mut current = foreground_at(first.cluster);
            let mut start = 0;
            for (index, glyph) in run.glyphs.iter().enumerate().skip(1) {
                let next = foreground_at(glyph.cluster);
                if current != next {
                    push(cache, run, start..index, current);
                    start = index;
                    current = next;
                }
            }
            push(cache, run, start..run.glyphs.len(), current);
        }
    }
}

fn push_foreground_runs(
    cache: &mut DisplayList,
    layout: &TextLayout,
    color: Color,
    blend: TextForegroundBlend,
) {
    if blend == TextForegroundBlend::SrcOver {
        push_layout_runs(cache, layout, color);
        return;
    }
    for line in layout.lines.iter() {
        for run in line.runs.iter() {
            cache.push(PaintCommand::ClearGlyphRun { run: run.clone() });
        }
    }
}

/// Keeps contiguous glyphs with the same resolved paint in one atlas run.
fn push_glyph_segments(
    cache: &mut DisplayList,
    run: &Arc<incular_rendering::GlyphRun>,
    mut segment: (Color, TextForegroundBlend),
    paint_at: impl Fn(u32) -> (Color, TextForegroundBlend),
) {
    let mut start = 0;
    for (index, glyph) in run.glyphs.iter().enumerate() {
        let paint = paint_at(glyph.cluster);
        if index > start && paint != segment {
            push_glyph_segment(cache, run, start..index, segment);
            start = index;
        }
        segment = paint;
    }
    if start < run.glyphs.len() {
        push_glyph_segment(cache, run, start..run.glyphs.len(), segment);
    }
}

fn push_glyph_segment(
    cache: &mut DisplayList,
    run: &Arc<incular_rendering::GlyphRun>,
    segment: std::ops::Range<usize>,
    (color, blend): (Color, TextForegroundBlend),
) {
    let run = if segment.start == 0 && segment.end == run.glyphs.len() {
        run.clone()
    } else {
        Arc::new(incular_rendering::GlyphRun {
            glyphs: run.glyphs[segment].into(),
            font: run.font.clone(),
            font_size: run.font_size,
            origin: run.origin,
        })
    };
    cache.push(match blend {
        TextForegroundBlend::SrcOver => PaintCommand::GlyphRun { run, color },
        TextForegroundBlend::Clear => PaintCommand::ClearGlyphRun { run },
    });
}

/// Paints a placed editable line in its resolved per-run color and mode.
fn push_colored_line_runs(
    cache: &mut DisplayList,
    line: incular_text::TextLineRef<'_>,
    color: Color,
    color_runs: &[incular_text::TextColorRun],
) {
    let paint_at = |byte: u32| {
        let byte = byte as usize;
        let index = color_runs.partition_point(|run| run.range.start <= byte);
        index
            .checked_sub(1)
            .map(|index| &color_runs[index])
            .filter(|run| byte < run.range.end)
            .map_or((color, TextForegroundBlend::SrcOver), |run| {
                (run.color, run.blend)
            })
    };
    let origin = line.paint_origin();
    for run in line.runs() {
        let mut placed = (**run).clone();
        placed.origin.x += origin.x;
        placed.origin.y += origin.y;
        push_glyph_segments(
            cache,
            &Arc::new(placed),
            (color, TextForegroundBlend::SrcOver),
            paint_at,
        );
    }
}

fn has_text_decoration(style: &TextStyle) -> bool {
    style.decoration.is_some_and(|flags| !flags.is_empty())
}

#[derive(Default)]
struct DecorationMetricsCache {
    // Most decorated paragraphs use one face and size. Reuse that face's
    // metrics across its lines, without collecting anything for plain text.
    last: Option<(
        incular_assets::FontHandle,
        u32,
        Option<TextDecorationFontMetrics>,
    )>,
    // Where each glyph run of the current line starts.
    run_starts: Vec<f32>,
}

impl DecorationMetricsCache {
    fn for_run(&mut self, run: &incular_rendering::GlyphRun) -> Option<TextDecorationFontMetrics> {
        let size = run.font_size.to_bits();
        if let Some((font, previous_size, metrics)) = &self.last
            && font.id() == run.font.id()
            && font.location() == run.font.location()
            && *previous_size == size
        {
            return *metrics;
        }
        let metrics = TextDecorationFontMetrics::read(run);
        self.last = Some((run.font.clone(), size, metrics));
        metrics
    }
}

fn push_line_decorations(
    cache: &mut DisplayList,
    line: incular_text::TextLineRef<'_>,
    text: &str,
    runs: &[incular_text::StyledTextRun],
    metrics: &mut DecorationMetricsCache,
) {
    let end = line.decoration_end(text);
    // Flattened spans and editable decorations are ordered by source byte,
    // even when the glyphs on a line are in a different visual order.
    let first = runs.partition_point(|run| run.range.end <= line.start());
    let mut decorated = LineDecorations::new(line);
    for run in runs[first..].iter().take_while(|run| run.range.start < end) {
        let range = run.range.start..run.range.end.min(end);
        push_text_decoration(cache, &mut decorated, range, &run.style, metrics);
    }
}

/// What the decorated ranges of one line share. A long line can have
/// thousands of them, each over a few of its clusters and glyph runs.
struct LineDecorations<'a> {
    line: incular_text::TextLineRef<'a>,
    selection: incular_text::LineSelectionReader<'a>,
    /// Whether the line has a decorated range yet, and with it the starts of
    /// its glyph runs.
    measured: bool,
    /// Whether the glyph runs start in the order they are painted in.
    ordered: bool,
}

impl<'a> LineDecorations<'a> {
    fn new(line: incular_text::TextLineRef<'a>) -> Self {
        Self {
            line,
            selection: line.selection_reader(),
            measured: false,
            ordered: false,
        }
    }

    fn measure_runs(&mut self, starts: &mut Vec<f32>) {
        if self.measured {
            return;
        }
        starts.clear();
        starts.extend(self.line.runs().iter().map(|run| {
            run.glyphs
                .iter()
                .map(|glyph| run.origin.x + glyph.offset.x)
                .fold(f32::INFINITY, f32::min)
        }));
        self.measured = true;
        self.ordered = starts.is_sorted();
    }
}

fn push_text_decoration(
    cache: &mut DisplayList,
    decorated: &mut LineDecorations<'_>,
    range: std::ops::Range<usize>,
    style: &TextStyle,
    metrics_cache: &mut DecorationMetricsCache,
) {
    let Some(decoration) = style.decoration.filter(|decoration| !decoration.is_empty()) else {
        return;
    };
    let line = decorated.line;
    let start = range.start.max(line.start());
    let end = range.end.min(line.caret_end());
    if start >= end {
        return;
    }
    decorated.measure_runs(&mut metrics_cache.run_starts);
    let spans = decorated.selection.spans(start, end);
    if line.runs().is_empty() {
        push_run_decoration(cache, line, spans, style, decoration, None);
        return;
    }
    let (Some(&(leftmost, _)), Some(&(_, rightmost))) = (spans.first(), spans.last()) else {
        return;
    };
    // Every run of glyphs, in one font and one direction, has its own lines:
    // patterns start over there and the font sets the place and thickness.
    // One reaches from its first glyph to the next run's.
    let count = line.runs().len();
    let mut index = 0;
    if decorated.ordered {
        index = metrics_cache.run_starts[1..].partition_point(|&next| next <= leftmost);
    }
    while index < count {
        let starts = &metrics_cache.run_starts;
        let from = if index == 0 {
            f32::NEG_INFINITY
        } else {
            starts[index]
        };
        let to = starts.get(index + 1).copied().unwrap_or(f32::INFINITY);
        if decorated.ordered && from >= rightmost {
            break;
        }
        let metrics = metrics_cache.for_run(&line.runs()[index]);
        for &(left, right) in spans {
            let span = (left.max(from), right.min(to));
            if span.0 < span.1 {
                push_run_decoration(cache, line, &[span], style, decoration, metrics);
            }
        }
        index += 1;
    }
}

fn push_run_decoration(
    cache: &mut DisplayList,
    line: incular_text::TextLineRef<'_>,
    spans: &[(f32, f32)],
    style: &TextStyle,
    decoration: TextDecoration,
    metrics: Option<TextDecorationFontMetrics>,
) {
    let font_size = style.size.max(0.);
    let scale = font_size / 14.;
    let thickness = metrics
        .and_then(|m| {
            let base = m.underline.filter(|&(_, width)| width > 0.);
            if decoration == TextDecoration::LINE_THROUGH {
                m.strikeout.filter(|&(_, width)| width > 0.).or(base)
            } else {
                base
            }
        })
        .map_or(scale, |(_, width)| width)
        * style.decoration_thickness.unwrap_or(1.);
    let color = style
        .decoration_color
        .unwrap_or(style.effective_foreground_color());
    let decoration_style = style.decoration_style.unwrap_or_default();
    let baseline = line.baseline();
    let mut positions = [0.0_f32; 3];
    let mut count = 0;
    if decoration.contains(TextDecoration::UNDERLINE) {
        positions[count] = baseline
            + metrics
                .and_then(|m| m.underline)
                .map(|(y, _)| y)
                .filter(|&y| y > 0.)
                .unwrap_or(thickness);
        count += 1;
    }
    if decoration.contains(TextDecoration::OVERLINE) {
        positions[count] = baseline - metrics.map_or(font_size * 0.9, |m| m.ascent);
        count += 1;
    }
    if decoration.contains(TextDecoration::LINE_THROUGH) {
        positions[count] = baseline
            + metrics
                .and_then(|m| m.strikeout)
                .map(|(y, _)| y)
                .unwrap_or_else(|| {
                    -metrics.and_then(|m| m.x_height).unwrap_or(font_size * 0.6) * 0.5
                });
        count += 1;
    }
    for &(left, right) in spans {
        let (left, right) = (left.min(right), left.max(right));
        for &y in &positions[..count] {
            push_decoration_line(
                cache,
                left,
                right,
                y,
                thickness,
                color,
                decoration_style,
                scale,
            );
        }
    }
}

/// One decoration line from `left` to `right` centred on `y`.
#[expect(
    clippy::too_many_arguments,
    reason = "a decoration line needs its extent, offset, thickness, color, style and scale"
)]
fn push_decoration_line(
    cache: &mut DisplayList,
    left: f32,
    right: f32,
    y: f32,
    thickness: f32,
    color: Color,
    style: TextDecorationStyle,
    scale: f32,
) {
    let width = right - left;
    if !(width.is_finite()
        && width > 0.
        && thickness.is_finite()
        && thickness >= 0.
        && y.is_finite())
    {
        return;
    }
    let stroke = |cache: &mut DisplayList, builder: incular_rendering::PathBuilder| {
        cache.push(PaintCommand::StrokePath {
            path: Arc::new(builder.build()),
            brush: color.into(),
            stroke: incular_rendering::Stroke {
                width: thickness,
                ..incular_rendering::Stroke::default()
            },
        });
    };
    let bar = |cache: &mut DisplayList, x: f32, to: f32, y: f32| {
        if to <= x {
            return;
        }
        if thickness == 0. {
            let mut builder = Path::builder();
            builder
                .move_to(Offset::new(x, y))
                .line_to(Offset::new(to, y));
            stroke(cache, builder);
        } else {
            cache.push(PaintCommand::Rect {
                rect: Rect::from_origin_size(
                    Offset::new(x, y - thickness * 0.5),
                    Size::new(to - x, thickness),
                ),
                color,
            });
        }
    };
    match style {
        TextDecorationStyle::Solid => bar(cache, left, right, y),
        TextDecorationStyle::Double => {
            bar(cache, left, right, y);
            bar(cache, left, right, y + 3.);
        }
        TextDecorationStyle::Dotted | TextDecorationStyle::Dashed => {
            // The dot/dash period uses the font size, not stroke thickness.
            // In particular zero thickness still paints a dotted hairline.
            let (on, off) = if style == TextDecorationStyle::Dotted {
                (scale, 1.5 * scale)
            } else {
                (4. * scale, 2. * scale)
            };
            let step = on + off;
            if !(step > 0. && step.is_finite()) {
                return;
            }
            let mut offset = 0.;
            while offset < width {
                let x = left + offset;
                bar(cache, x, (left + offset + on).min(right), y);
                let next = offset + step;
                if next <= offset {
                    break;
                }
                offset = next;
            }
        }
        TextDecorationStyle::Wavy => {
            // Below representable coverage a wave with thousands of
            // zero-length sections is less useful than the same flat stroke.
            let half_wave = thickness * 2.;
            if half_wave == 0. || width / half_wave > 8192. {
                bar(cache, left, right, y);
                return;
            }
            let mut builder = Path::builder();
            builder.move_to(Offset::new(left, y));
            let mut x = 0.;
            let mut sign = -1.;
            while x + half_wave < width {
                builder.quadratic_to(
                    Offset::new(left + x + thickness, y + sign * thickness),
                    Offset::new(left + x + half_wave, y),
                );
                x += half_wave;
                sign = -sign;
            }
            let remaining = width - x;
            if remaining > 0. {
                // Subdivide the final quadratic at the exact right edge.
                let control = remaining * 0.5;
                let end = remaining * (1. - remaining / half_wave);
                builder.quadratic_to(
                    Offset::new(left + x + control, y + sign * control),
                    Offset::new(right, y + sign * end),
                );
            }
            stroke(cache, builder);
        }
    }
}
