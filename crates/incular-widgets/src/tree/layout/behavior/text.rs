use super::super::*;

impl WidgetTree {
    /// Measures both natural widths without replacing the editor's viewport
    /// or scroll position. Only the maximum includes the caret reservation.
    #[must_use]
    pub fn editable_intrinsic_widths(
        &mut self,
        element: ElementId,
    ) -> Option<incular_text::TextIntrinsicWidths> {
        if let Some(render) = self.render_id(element) {
            self.note_measured(render);
        }
        self.refresh_application_fonts();
        let field = self.editable_measurement_field(element)?;
        let rich = field
            .literal_spans
            .as_ref()
            .filter(|spans| !field.obscure_text && spans.is_current(&field.controller));
        let mut widths = if let Some(rich) = rich {
            let runs = rich.hits.root.flatten(&field.style);
            let (min_boxes, max_boxes) = self.editable_inline_intrinsic_boxes(element, &field)?;
            let engine = self.text_engine.get_mut();
            let mut widths = engine.intrinsic_widths_rich(
                &rich.plain,
                &field.style,
                field.text_direction,
                &runs,
                &min_boxes,
            );
            if min_boxes != max_boxes {
                widths.max = engine
                    .intrinsic_widths_rich(
                        &rich.plain,
                        &field.style,
                        field.text_direction,
                        &runs,
                        &max_boxes,
                    )
                    .max;
            }
            widths
        } else {
            with_text_field_display(
                &field.controller,
                &field.placeholder,
                field.obscure_text.then_some(field.obscuring_character),
                |display| {
                    self.text_engine.get_mut().intrinsic_widths(
                        display,
                        &field.style,
                        field.text_direction,
                    )
                },
            )
        };
        let padding = field.content_padding.horizontal();
        widths.min += padding;
        widths.max += padding + crate::tree::text::editable_caret_margin(&field);
        Some(widths)
    }

    fn editable_inline_intrinsic_boxes(
        &self,
        element: ElementId,
        field: &TextFieldRender,
    ) -> Option<(
        Vec<incular_text::TextPlaceholder>,
        Vec<incular_text::TextPlaceholder>,
    )> {
        let Some(inline) = &field.inline else {
            return Some((Vec::new(), Vec::new()));
        };
        let node = self.renders.get(self.render_id(element)?.0)?;
        let mut min_boxes = inline.placeholders.to_vec();
        let mut max_boxes = min_boxes.clone();
        for (&child, &slot) in node.children.iter().zip(inline.slots.iter()) {
            let dry = || {
                self.dry_layout_size(
                    child,
                    Constraints::loose(Size::new(f32::INFINITY, f32::INFINITY)),
                )
                .map(|size| size.width)
            };
            let min = self
                .min_intrinsic_width(child, f32::INFINITY)
                .or_else(dry)?;
            let max = self
                .max_intrinsic_width(child, f32::INFINITY)
                .or_else(dry)?;
            min_boxes.get_mut(slot)?.size.width = min;
            max_boxes.get_mut(slot)?.size.width = max;
        }
        Some((min_boxes, max_boxes))
    }

    /// Measures the editable's minimum width, without the caret gap.
    #[must_use]
    pub fn editable_min_intrinsic_width(&mut self, element: ElementId) -> Option<f32> {
        self.editable_intrinsic_widths(element)
            .map(|widths| widths.min)
    }

    /// Measures the editable's maximum width, including the caret gap.
    #[must_use]
    pub fn editable_max_intrinsic_width(&mut self, element: ElementId) -> Option<f32> {
        self.editable_intrinsic_widths(element)
            .map(|widths| widths.max)
    }

    /// The minimum and maximum intrinsic heights of an editable coincide.
    /// Measures that height for a given logical width, ignoring a tight
    /// viewport height. Pass infinity to measure without soft wrapping.
    #[must_use]
    pub fn editable_intrinsic_height(&mut self, element: ElementId, width: f32) -> Option<f32> {
        if width.is_nan() || width < 0. {
            return None;
        }
        if let Some(render) = self.render_id(element) {
            self.note_measured(render);
        }
        self.refresh_application_fonts();
        let field = self.editable_measurement_field(element)?;
        let padding = field.content_padding;
        let measure_width = (width.is_finite() && field.max_lines != Some(1)).then(|| {
            (width - padding.horizontal() - crate::tree::text::editable_caret_margin(&field))
                .max(0.)
        });
        let options = self.editable_measurement_options(&field, measure_width);
        let preferred_line_height = self
            .text_engine
            .get_mut()
            .layout_with_options(
                " ",
                &field.style,
                options.soft_wrap(false).max_lines(Some(1)),
            )
            .metrics
            .line_height;
        let min_lines = field.min_lines.or(field.max_lines).unwrap_or(0);
        let min_height = preferred_line_height * min_lines as f32;
        let height = if field
            .max_lines
            .is_some_and(|max| max > 1 && max == min_lines)
        {
            min_height
        } else {
            let content_height = with_text_field_display(
                &field.controller,
                &field.placeholder,
                field.obscure_text.then_some(field.obscuring_character),
                |display| {
                    if field.max_lines.is_none() && width.is_infinite() {
                        let lines = 1 + display
                            .chars()
                            .filter(|&ch| {
                                matches!(
                                    ch,
                                    '\n' | '\u{85}' | '\u{b}' | '\u{c}' | '\u{2028}' | '\u{2029}'
                                )
                            })
                            .count();
                        preferred_line_height * lines as f32
                    } else {
                        self.text_engine
                            .get_mut()
                            .layout_with_options(display, &field.style, options)
                            .metrics
                            .size
                            .height
                    }
                },
            );
            match field.max_lines {
                Some(1) => content_height,
                Some(max) => content_height
                    .min(preferred_line_height * max as f32)
                    .max(min_height),
                None => content_height.max(min_height),
            }
        };
        Some(height + padding.vertical())
    }

    fn editable_measurement_field(&self, element: ElementId) -> Option<Box<TextFieldRender>> {
        let render = self.render_id(element)?;
        let RenderKind::TextField(field) =
            self.render_live(render, "mounted editable").object.kind()
        else {
            return None;
        };
        Some(field.clone())
    }

    fn editable_measurement_options(
        &mut self,
        field: &TextFieldRender,
        width: Option<f32>,
    ) -> TextLayoutOptions {
        editable_paragraph_options(self.text_engine.get_mut(), field, width)
    }

    /// Publishes the editor viewport's metrics and moves its position to the
    /// incoming controller without using that controller's initial offset.
    fn sync_editable_scroll_position(
        &mut self,
        render: RenderObjectId,
        field: &TextFieldRender,
        content: f32,
        viewport: f32,
    ) -> Result<(), TreeError> {
        let Some(element) = self.element_for_render(render) else {
            return Ok(());
        };
        let multiline = field.multiline;
        let axis = if multiline {
            Axis::Vertical
        } else {
            Axis::Horizontal
        };
        let old_controller = self
            .scroll_attachments
            .get(&element)
            .and_then(|leases| leases.first())
            .map(|lease| lease.controller().clone());
        let previous = old_controller.as_ref().map_or_else(
            || {
                let state = self.text_field_state_live(render);
                if multiline {
                    state.scroll_y
                } else {
                    state.scroll_x
                }
            },
            ScrollController::offset,
        );
        if let Some(scroll) = &field.scroll_controller {
            let handoff = (old_controller.as_ref() != Some(scroll)
                && self
                    .render_live(render, "mounted editable")
                    .constraints
                    .is_some())
            .then_some(incular_scroll::ViewportPositionHandoff::Pixels(previous));
            self.claim_scroll_viewport(element, scroll, None)?;
            let physics = field.scroll_physics.unwrap_or_else(|| {
                self.elements
                    .get(element.0)
                    .and_then(|node| node.render_context.read_shared::<crate::ScrollBehavior>())
                    .map_or_else(
                        || crate::ScrollBehavior::default().get_scroll_physics(),
                        |behavior| behavior.get_scroll_physics(),
                    )
            });
            self.publish_scroll_extents(
                Some(element),
                scroll,
                ViewportMetricsUpdate::with_axis(content, viewport, axis, false, physics)
                    .with_position_handoff(handoff),
            );
        } else if old_controller.is_some() {
            self.scroll_storage.remove(&element);
            if let Some(leases) = self.scroll_attachments.remove(&element) {
                for lease in leases {
                    lease.detach();
                }
            }
            let state = self.text_field_state_live_mut(render);
            if multiline {
                state.scroll_y = previous;
            } else {
                state.scroll_x = previous;
            }
        }
        Ok(())
    }

    fn sync_inline_children(
        &mut self,
        id: RenderObjectId,
        children: &[RenderObjectId],
        visible: Option<Box<[RenderObjectId]>>,
        reconnect: bool,
    ) {
        let node = self.render_live(id, "inline paragraph remains live");
        let visibility_changed = node.inline_visible_children() != visible.as_deref();
        if !visibility_changed && !reconnect {
            return;
        }
        let mut layers = visible
            .as_deref()
            .unwrap_or(children)
            .iter()
            .filter_map(|&child| {
                let child = self.render_live(child, "inline child remains live");
                (!child.parked).then_some(child.object.layers.root)
            })
            .collect();
        let overlay =
            crate::tree::reconciliation::editable_overlay_child_layer(&self.renders, node);
        let surface = node.object.layers.clone();
        let kind = node.object.shared_kind();
        if visibility_changed && let Some(current) = &visible {
            let previously_visible = node.inline_visible_children().unwrap_or(children);
            let mut omitted: Vec<_> = previously_visible
                .iter()
                .filter(|child| !current.contains(child))
                .filter_map(|child| self.element_for_render(*child))
                .collect();
            while let Some(element) = omitted.pop() {
                if let Some(&id) = self.semantic_ids.get(&element) {
                    self.semantic_parking_candidates.insert(id, element);
                }
                if let Some(entry) = self.elements.get(element.0) {
                    omitted.extend_from_slice(&entry.children);
                }
            }
        }
        if visibility_changed {
            if visible.is_some() {
                self.paragraphs_with_omitted_children.insert(id);
            } else {
                self.paragraphs_with_omitted_children.remove(&id);
            }
        }
        self.render_live_mut(id, "inline paragraph remains live")
            .set_inline_visible_children(visible);
        surface.set_render_children(&mut self.compositor, &kind, &mut layers, overlay);
        if visibility_changed {
            self.mark_render_semantics(id, SemanticsDirty::Subtree);
        }
    }

    pub(super) fn layout_text_kind(
        &mut self,
        id: RenderObjectId,
        kind: &RenderKind,
        children: &[RenderObjectId],
        constraints: Constraints,
    ) -> Result<(Size, ChildOffsets), TreeError> {
        Ok(match *kind {
            RenderKind::Text {
                ref text,
                ref style,
                ref inline,
                text_direction,
                overflow,
                ..
            } => {
                let width = constraints
                    .is_width_bounded()
                    .then_some(constraints.max_width());
                // RenderParagraph lays each `WidgetSpan` child out first, with the
                // paragraph's max width and unbounded height
                // (`BoxConstraints(maxWidth: constraints.maxWidth)`), and reserves
                // a box of its size and baseline.
                let mut placeholders = inline
                    .as_ref()
                    .map(|inline| inline.placeholders.to_vec())
                    .unwrap_or_default();
                if let Some(inline) = inline {
                    let child_constraints =
                        Constraints::new(0., constraints.max_width(), 0., f32::INFINITY);
                    for (&child, &slot) in children.iter().zip(inline.slots.iter()) {
                        self.layout_render(child, child_constraints)?;
                        let node = self.render_live(child, "retained render must remain live");
                        let (size, baseline) = (node.size, node.baseline);
                        if let Some(placeholder) = placeholders.get_mut(slot) {
                            placeholder.size = size;
                            placeholder.baseline = baseline;
                        }
                    }
                }
                let _external_call = self
                    .recursion_diagnostics
                    .external_text_call("TextEngine::layout_with_options", text);
                let (layout, paragraph_width) = shape_render_paragraph(
                    self.text_engine.get_mut(),
                    kind,
                    &placeholders,
                    constraints,
                )
                .expect("text layout receives a paragraph");
                let size =
                    constraints.constrain(Size::new(paragraph_width, layout.metrics.size.height));
                let needs_clip = overflow != TextOverflow::Visible
                    && (size.width < layout.metrics.size.width
                        || size.height < layout.metrics.size.height
                        || layout.overflowed);
                let mask = if needs_clip && overflow == TextOverflow::Fade {
                    paragraph_overflow_mask(
                        self.text_engine.get_mut(),
                        style,
                        text_direction,
                        &layout,
                        size,
                    )
                } else {
                    None
                };
                let node = self
                    .renders
                    .get_mut(id.0)
                    .expect("retained text remains live");
                let reconnect = node.object.layers.update_paragraph_overflow(
                    &mut self.compositor,
                    needs_clip,
                    mask,
                    size,
                );
                node.set_text_layout(layout.clone());
                node.set_fixed_text_alignment_width(
                    width.filter(|width| inline.is_none() && *width == constraints.min_width()),
                );
                node.baseline = Some(layout.metrics.baseline);
                // A placeholder with no laid-out box has no paint offset
                // in Flutter. Retain the widget and its geometry but exclude
                // it from paint, hit testing, and accessibility.
                let mut visible: Option<Vec<_>> = None;
                let offsets = match inline {
                    Some(inline) => inline
                        .slots
                        .iter()
                        .take(children.len())
                        .enumerate()
                        .map(|(child_index, &slot)| {
                            let index = placeholders.get(slot).map(|placeholder| placeholder.index);
                            let placement = layout
                                .placeholders
                                .iter()
                                .find(|placed| Some(placed.index) == index);
                            if let Some(placed) = placement {
                                if let Some(visible) = &mut visible {
                                    visible.push(children[child_index]);
                                }
                                return placed.rect.origin;
                            }
                            visible.get_or_insert_with(|| children[..child_index].to_vec());
                            Offset::ZERO
                        })
                        .collect(),
                    None => ChildOffsets::default(),
                };
                self.sync_inline_children(
                    id,
                    children,
                    visible.map(Vec::into_boxed_slice),
                    reconnect,
                );
                (size, offsets)
            }
            RenderKind::SelectableText {
                ref text,
                ref style,
                align,
            } => {
                let width = constraints
                    .is_width_bounded()
                    .then_some(constraints.max_width());
                let _external_call = self
                    .recursion_diagnostics
                    .external_text_call("TextEngine::layout", text);
                let mut layout = self.text_engine.get_mut().layout(text, style, width, align);
                if let Some(shrunk) = shrink_wrapped_text_width(&layout, constraints) {
                    layout = self
                        .text_engine
                        .get_mut()
                        .layout(text, style, Some(shrunk), align);
                }
                let size = constraints.constrain(layout.metrics.size);
                let node = self.render_live_mut(id, "retained render must remain live");
                node.set_text_layout(layout.clone());
                node.baseline = Some(layout.metrics.baseline);
                (size, ChildOffsets::default())
            }
            RenderKind::Image {
                ref image,
                width,
                height,
                scale,
                ..
            } => {
                let constraints = constraints.tighten(width, height);
                let size = image.as_ref().map_or_else(
                    || constraints.smallest(),
                    |image| {
                        let intrinsic = image.decoded();
                        constraints.constrain_preserving_aspect_ratio(Size::new(
                            intrinsic.width() as f32 / scale,
                            intrinsic.height() as f32 / scale,
                        ))
                    },
                );
                (size, ChildOffsets::default())
            }
            RenderKind::TextField(ref field) => {
                let all_children = children;
                let (overlay, children) = if field.has_editable_overlays {
                    all_children
                        .split_last()
                        .map_or((None, all_children), |(&last, inline)| (Some(last), inline))
                } else {
                    (None, all_children)
                };
                if let Some(overlay) = overlay {
                    self.layout_render(overlay, Constraints::tight(Size::ZERO))?;
                }
                let TextFieldRender {
                    ref controller,
                    desired,
                    ref style,
                    ref placeholder,
                    multiline,
                    max_lines,
                    force_line,
                    obscure_text,
                    obscuring_character,
                    paragraph_layout,
                    content_padding,
                    read_only,
                    ref misspelled_text_style,
                    ..
                } = **field;
                if self.preview_layout_active
                    && force_line
                    && desired.width == 0.
                    && !constraints.is_width_bounded()
                {
                    return Err(TreeError::UnboundedPreviewLayout {
                        widget: "RenderEditable",
                        dimension: "width",
                    });
                }
                let handwriting_anchor = self
                    .text_field_state_live(id)
                    .handwriting_placeholder_from_end
                    .filter(|_| {
                        !obscure_text
                            && self
                                .element_for_render(id)
                                .is_some_and(|element| self.flutter_handwriting_eligible(element))
                    });
                let literal_spans = field
                    .literal_spans
                    .as_ref()
                    .filter(|spans| !obscure_text && spans.is_current(controller));
                let literal_runs = literal_spans.map(|spans| spans.hits.root.flatten(style));
                let inline = field.inline.as_ref().filter(|_| literal_spans.is_some());
                let mut placeholders = inline
                    .map(|inline| inline.placeholders.to_vec())
                    .unwrap_or_default();
                if let Some(inline) = inline {
                    let child_constraints =
                        Constraints::new(0., constraints.max_width(), 0., f32::INFINITY);
                    for (&child, &slot) in children.iter().zip(inline.slots.iter()) {
                        self.layout_render(child, child_constraints)?;
                        let node = self.render_live(child, "editable inline child remains live");
                        if let Some(placeholder) = placeholders.get_mut(slot) {
                            placeholder.size = node.size;
                            placeholder.baseline = node.baseline;
                        }
                    }
                }
                let paragraphs =
                    paragraph_layout && multiline && max_lines.is_none() && literal_runs.is_none();
                // Flutter `buildTextSpan`: an obscured field shows bullets, so
                // spell check styling never reaches it.
                let (spell_revision, spell_runs) = match misspelled_text_style {
                    Some(misspelled) if !paragraphs && !obscure_text => {
                        self.text_field_spell_runs(id, controller, style, misspelled, read_only)
                    }
                    _ => (0, None),
                };
                let width_plan = EditableWidthPlan::new(field, constraints);
                let mask = obscure_text.then_some(obscuring_character);
                let echo = self.password_projection_for_layout(id, controller, mask);
                let shape = |tree: &mut Self, width: f32| {
                    // A multiline cap restricts the viewport, not the
                    // paragraph: later lines remain scrollable.
                    let text_width = width_plan.text_width(width);
                    let options = tree.editable_measurement_options(field, text_width);
                    if let (Some(echo), Some(mask)) = (echo, mask) {
                        return echo.with_display(controller, mask, |display| {
                            let layout = tree
                                .text_engine
                                .get_mut()
                                .layout_ephemeral(display, style, options);
                            (layout.metrics, Some(layout), None)
                        });
                    }
                    if paragraphs
                        && mask.is_none()
                        && handwriting_anchor.is_none()
                        && controller.text_len() > 0
                        && controller.preedit().is_none()
                    {
                        let document = tree
                            .text_engine
                            .get_mut()
                            .layout_editor(controller, style, options);
                        return (document.metrics, None, Some(document));
                    }
                    with_text_field_display(controller, placeholder, mask, |display| {
                        let _external_call = tree
                            .recursion_diagnostics
                            .external_text_call("TextEngine::layout_with_options", display);
                        let handwriting = handwriting_anchor.and_then(|remaining| {
                            let units = display.encode_utf16().count().checked_sub(remaining)?;
                            Some(incular_text::byte_offset_at_utf16_boundary(display, units))
                        });
                        if let Some(at) = handwriting {
                            let sizes = if multiline && width.is_finite() {
                                &[Size::ZERO, Size::new(width, 0.)][..]
                            } else {
                                &[Size::new(100., 0.)][..]
                            };
                            let layout = tree
                                .text_engine
                                .get_mut()
                                .layout_with_transient_placeholders(
                                    display, style, options, at, sizes,
                                );
                            (layout.metrics, Some(layout), None)
                        } else if let Some(runs) = literal_runs.as_deref()
                            && literal_spans.is_some_and(|spans| spans.plain == display)
                        {
                            let layout = tree.text_engine.get_mut().layout_rich_with_options(
                                display,
                                runs,
                                &placeholders,
                                options,
                            );
                            (layout.metrics, Some(layout), None)
                        } else if paragraphs {
                            let document = tree
                                .text_engine
                                .get_mut()
                                .layout_paragraphs(display, style, options);
                            (document.metrics, None, Some(document))
                        } else {
                            // Spell check styling belongs to committed text,
                            // not preedit or the placeholder.
                            let layout = match spell_runs
                                .as_ref()
                                .filter(|(text, _)| text.as_str() == display)
                            {
                                Some((_, runs)) => tree
                                    .text_engine
                                    .get_mut()
                                    .layout_runs_with_options(display, runs, options),
                                None => tree
                                    .text_engine
                                    .get_mut()
                                    .layout_with_options(display, style, options),
                            };
                            (layout.metrics, Some(layout), None)
                        }
                    })
                };
                let (mut metrics, mut layout, mut document) = shape(self, width_plan.probe);
                let width = width_plan.finish_width(metrics, constraints);
                if width_plan.shrink && width != width_plan.probe {
                    // Align inside the retained width, not inside the original
                    // measurement bound that was just discarded.
                    (metrics, layout, document) = shape(self, width);
                }
                if field.has_normalized_rtl_line()
                    && let Some(layout) = &mut layout
                    && let Some(line) = layout.lines.first()
                    && line.offset < 0.
                    && width_plan
                        .text_width(width)
                        .is_some_and(|lane| line.visible_advance > lane)
                {
                    // Align a naturally wide unwrapped paragraph inside its
                    // own content width. Scroll pixels begin at the same
                    // left edge with or without an external controller.
                    let content_width = line.width;
                    let align = crate::tree::rendering::physical_text_align(
                        field.text_align,
                        field.text_direction,
                    );
                    let align = if align == incular_text::TextAlign::Justify {
                        incular_text::TextAlign::Right
                    } else {
                        align
                    };
                    incular_text::TextLayout::realign_fixed_width(
                        layout,
                        content_width,
                        align,
                        field.text_direction,
                    );
                }
                let mut decorations = text_field_decorations(
                    controller,
                    placeholder,
                    mask,
                    style,
                    spell_runs.as_ref(),
                    !read_only && self.text_field_state_live(id).focused,
                );
                if let Some(echo) = echo
                    && !decorations.is_empty()
                {
                    for run in Arc::make_mut(&mut decorations) {
                        run.range =
                            echo.display_byte(run.range.start)..echo.display_byte(run.range.end);
                    }
                }
                let size = editable_size_for_metrics(field, constraints, width, metrics);
                if field.scroll_controller.is_some()
                    || self
                        .element_for_render(id)
                        .is_some_and(|element| self.scroll_attachments.contains_key(&element))
                {
                    let viewport = if multiline {
                        (size.height - content_padding.vertical()).max(0.)
                    } else {
                        (size.width - content_padding.horizontal()).max(0.)
                    };
                    let content = if multiline {
                        metrics.size.height
                    } else {
                        let width = layout
                            .as_ref()
                            .and_then(|layout| layout.lines.first())
                            .map_or(0., |line| line.width);
                        width + crate::tree::text::editable_caret_margin(field)
                    };
                    self.sync_editable_scroll_position(id, field, content, viewport)?;
                }
                let mut visible: Option<Vec<RenderObjectId>> = None;
                let mut offsets = if let (Some(inline), Some(layout)) = (inline, &layout) {
                    inline
                        .slots
                        .iter()
                        .take(children.len())
                        .enumerate()
                        .map(|(child_index, &slot)| {
                            let index = placeholders.get(slot).map(|placeholder| placeholder.index);
                            let placement = layout
                                .placeholders
                                .iter()
                                .find(|placed| Some(placed.index) == index);
                            if let Some(placement) = placement {
                                if let Some(visible) = &mut visible {
                                    visible.push(children[child_index]);
                                }
                                placement.rect.origin
                            } else {
                                visible.get_or_insert_with(|| children[..child_index].to_vec());
                                Offset::ZERO
                            }
                        })
                        .collect()
                } else if !children.is_empty() {
                    visible = Some(Vec::new());
                    children.iter().map(|_| Offset::ZERO).collect()
                } else {
                    ChildOffsets::default()
                };
                if let Some(overlay) = overlay {
                    offsets.push(Offset::ZERO);
                    if let Some(visible) = &mut visible {
                        visible.push(overlay);
                    }
                }
                self.sync_inline_children(
                    id,
                    all_children,
                    visible.map(Vec::into_boxed_slice),
                    false,
                );
                let (revision, visual_revision) = controller.revisions();
                {
                    let state = self.text_field_state_live_mut(id);
                    if state.vertical_caret_run.is_some() {
                        let same_whole = match (&state.text.layout, &layout) {
                            (Some(current), Some(next)) => std::sync::Arc::ptr_eq(current, next),
                            (None, None) => true,
                            _ => false,
                        };
                        let same_document = match (&state.document, &document) {
                            (Some(current), Some(next)) => std::sync::Arc::ptr_eq(current, next),
                            (None, None) => true,
                            _ => false,
                        };
                        if !same_whole || !same_document {
                            state.vertical_caret_run = None;
                        }
                    }
                    state.text.layout = layout;
                    state.document = document;
                    state.content_revision = revision;
                    state.visual_revision = visual_revision;
                    state.spell_revision = spell_revision;
                    state.decorations = decorations;
                }
                self.render_live_mut(id, "retained render must remain live")
                    .baseline = Some(metrics.baseline);
                (size, offsets)
            }
            _ => unreachable!("text layout received a non-text render kind"),
        })
    }
}

/// One paragraph shaping path for dry size and live layout. It never
/// reads or updates render geometry; live inline boxes are supplied by the caller.
/// RenderParagraph sizes a fade from one ellipsis in the root style.
fn paragraph_overflow_mask(
    engine: &mut TextEngine,
    style: &TextStyle,
    direction: TextDirection,
    layout: &incular_text::TextLayout,
    size: Size,
) -> Option<Brush> {
    use incular_rendering::{GradientStops, LinearGradient};
    use std::sync::OnceLock;

    let wide = layout.metrics.size.width > size.width;
    let tall = layout.metrics.size.height > size.height || layout.overflowed;
    if (!wide && !tall) || size.width <= 0. || size.height <= 0. {
        return None;
    }
    let ellipsis = engine
        .layout_with_options(
            "…",
            style,
            TextLayoutOptions::new(None, TextAlign::Start).text_direction(direction),
        )
        .metrics
        .size;
    let (start, end) = if wide {
        match direction {
            TextDirection::Ltr => (
                Offset::new(size.width - ellipsis.width, 0.),
                Offset::new(size.width, 0.),
            ),
            TextDirection::Rtl => (Offset::new(ellipsis.width, 0.), Offset::ZERO),
        }
    } else {
        (
            Offset::new(0., size.height - ellipsis.height * 0.5),
            Offset::new(0., size.height),
        )
    };
    static STOPS: OnceLock<GradientStops> = OnceLock::new();
    let stops = STOPS.get_or_init(|| {
        GradientStops::from_colors(&[Color::WHITE, Color::rgba(255, 255, 255, 0)], None)
            .expect("two valid fade colors")
    });
    Some(Brush::from(LinearGradient::new(start, end, stops.clone())))
}

pub(in crate::tree::layout) fn shape_render_paragraph(
    engine: &mut TextEngine,
    kind: &RenderKind,
    placeholders: &[incular_text::TextPlaceholder],
    constraints: Constraints,
) -> Option<(Arc<incular_text::TextLayout>, f32)> {
    let RenderKind::Text {
        text,
        style,
        align,
        text_direction,
        width_policy,
        max_lines,
        overflow,
        height_behavior,
        hyphens,
        spans,
        strut,
        ..
    } = kind
    else {
        return None;
    };
    // RenderParagraph keeps the painter unbounded for no-wrap Clip,
    // Fade and Visible. The render box clamps the resulting width; the
    // painter must keep every hard line unless an explicit maxLines cuts it.
    let width = (constraints.is_width_bounded()
        && (width_policy.soft_wrap() || *overflow == TextOverflow::Ellipsis))
        .then_some(constraints.max_width());
    let strut = strut
        .as_ref()
        .map(|strut| engine.resolve_strut(strut, style));
    let options = TextLayoutOptions::new(width, *align)
        .text_direction(*text_direction)
        .soft_wrap(width_policy.soft_wrap() || *overflow == TextOverflow::Ellipsis)
        .max_lines(*max_lines)
        .overflow(*overflow)
        .height_behavior(*height_behavior)
        .strut(strut);
    let mut layout = match spans {
        Some(runs) => engine.layout_rich_with_options(text, runs, placeholders, options),
        None => engine.layout_with_options(text, style, options),
    };
    let measured_width = match width_policy.basis() {
        // The unbounded, uncapped width, also of wrapped or capped text.
        incular_text::TextWidthBasis::Parent => layout.natural_width(),
        incular_text::TextWidthBasis::LongestLine => layout
            .lines
            .iter()
            .map(|line| line.visible_advance)
            .fold(0., f32::max),
    };
    let painted_width = engine.apply_discretionary_hyphens(
        &mut layout,
        text,
        style,
        spans.as_deref().unwrap_or_default(),
        *hyphens,
        width,
    );
    let measured_width = match (width_policy.basis(), painted_width) {
        (incular_text::TextWidthBasis::LongestLine, Some(width)) => measured_width.max(width),
        _ => measured_width,
    };
    let alignment_width = measured_width.clamp(constraints.min_width(), constraints.max_width());
    if width.is_none()
        && *text_direction == TextDirection::Rtl
        && *align != TextAlign::Justify
        && layout.lines.iter().any(|line| line.hanging_advance > 0.)
    {
        // Parley's unbounded alignment uses the visible advance for its
        // own reference width. Flutter aligns this paragraph against the
        // natural width of the box, including its logical RTL suffix.
        // The painter remains unbounded when a parent clips the box.
        incular_text::TextLayout::realign_fixed_width(
            &mut layout,
            measured_width.max(constraints.min_width()),
            *align,
            *text_direction,
        );
    } else if let Some(shaping_width) = width
        && *align != TextAlign::Justify
        && (painted_width.is_some()
            || (alignment_width < shaping_width
                && layout.lines.iter().any(|line| line.offset != 0.)))
    {
        // Width basis selects the box, not the line breaks.
        incular_text::TextLayout::realign_fixed_width(
            &mut layout,
            alignment_width,
            *align,
            *text_direction,
        );
    }
    Some((layout, measured_width))
}

/// The width a paragraph must be laid out again at when its box shrink-wraps
/// narrower than the width it was aligned in, as Flutter's `TextPainter`
/// does (`layout(minWidth, maxWidth)` relayouts at the clamped intrinsic
/// width). Without it a centered or end-aligned line keeps the offset it
/// got inside the wider span and paints past the shrunk box, where an
/// ellipsis or clip cuts it off. `None` when no line was shifted or the box
/// already spans the alignment width.
fn shrink_wrapped_text_width(
    layout: &incular_text::TextLayout,
    constraints: Constraints,
) -> Option<f32> {
    if !constraints.is_width_bounded() {
        return None;
    }
    let aligned_width = constraints.max_width();
    let shrunk = layout
        .metrics
        .size
        .width
        .clamp(constraints.min_width(), aligned_width);
    let shifted = layout.lines.iter().any(|line| line.offset > 0.0);
    (shifted && shrunk < aligned_width).then_some(shrunk)
}

impl WidgetTree {
    /// The spell check session of the text field rendered by `id`.
    pub(in crate::tree) fn text_field_spell_session(
        &self,
        id: RenderObjectId,
    ) -> Option<Rc<crate::spell_check::SpellCheckSession>> {
        let element = self.element_for_render(id)?;
        self.elements
            .get(element.0)?
            .editor_state()?
            .spell_check_session
            .clone()
    }

    /// Flutter's `buildTextSpan` with spell check results: the session's
    /// answer revision and, when results were received, the field's text
    /// with its misspelled words styled, as styled runs.
    fn text_field_spell_runs(
        &self,
        id: RenderObjectId,
        controller: &TextEditingController,
        style: &TextStyle,
        misspelled: &TextStyle,
        read_only: bool,
    ) -> (u64, Option<(String, Vec<incular_text::StyledTextRun>)>) {
        let Some(session) = self.text_field_spell_session(id) else {
            return (0, None);
        };
        let revision = session.revision();
        let Some(results) = session.received() else {
            return (revision, None);
        };
        let value = controller.value();
        if value.text.is_empty()
            || (session.requires_current_text() && results.spell_checked_text != value.text)
        {
            return (revision, None);
        }
        // `withComposing = !readOnly && _hasFocus`; the composing region
        // counts only when it lies inside the text.
        let focused = self.text_field_state_live(id).focused;
        let composing_valid = value
            .composing
            .is_some_and(|range| range.start <= range.end && range.end <= value.text.len());
        let out_of_range = !composing_valid || read_only || !focused;
        // An unset Flutter selection has offset -1. The controller's
        // text value stores a safe collapsed end for editing operations,
        // but that surrogate must not suppress styling of the last word.
        let caret = controller
            .selection_if_set()
            .map(|selection| selection.base);
        let span = crate::spell_check::build_spell_check_text_span(
            &value,
            out_of_range,
            Some(style),
            misspelled,
            &results,
            incular_config::TargetPlatform::current(),
            caret,
        );
        let runs = span.flatten(style);
        (revision, Some((value.text, runs)))
    }
}

/// The shared empty decoration list: `Arc::from([])` allocates its counts
/// on every call, and most fields have no decorations on most layouts.
fn no_decorations() -> Arc<[incular_text::StyledTextRun]> {
    thread_local! {
        static EMPTY: Arc<[incular_text::StyledTextRun]> = Arc::from([]);
    }
    EMPTY.with(Arc::clone)
}

/// Paint-only decoration runs. Spell-check styling takes precedence when
/// it styled the display. Otherwise a focused, writable, visible editor
/// uses Flutter's composing underline (not an additional border).
fn text_field_decorations(
    controller: &TextEditingController,
    placeholder: &str,
    mask: Option<char>,
    style: &TextStyle,
    spell_runs: Option<&(String, Vec<incular_text::StyledTextRun>)>,
    with_composing: bool,
) -> Arc<[incular_text::StyledTextRun]> {
    use incular_text::{StyledTextRun, TextDecoration};
    let decorated = |text_style: &TextStyle| {
        text_style
            .decoration
            .is_some_and(|decoration| !decoration.is_empty())
    };
    let composing = if with_composing && mask.is_none() {
        let preedit = controller.preedit();
        controller.with_value(|value| {
            if let Some(preedit) = preedit.as_deref() {
                let start = value.selection.range().start;
                Some(start..start + preedit.len())
            } else {
                value.composing.map(|range| range.as_range())
            }
        })
    } else {
        None
    };
    if composing.is_none() && !decorated(style) && spell_runs.is_none() {
        return no_decorations();
    }
    with_text_field_display(controller, placeholder, mask, |display| {
        if let Some((text, runs)) = spell_runs
            && text.as_str() == display
        {
            return runs
                .iter()
                .filter(|run| decorated(&run.style))
                .cloned()
                .collect();
        }
        let run = |range: std::ops::Range<usize>, style: TextStyle| {
            display
                .get(range.clone())
                .filter(|text| !text.is_empty())
                .map(|text| StyledTextRun {
                    text: text.to_owned(),
                    style,
                    range,
                })
        };
        if let Some(range) = composing.filter(|r| !r.is_empty() && display.get(r.clone()).is_some())
        {
            let mut decorations = Vec::with_capacity(if decorated(style) { 3 } else { 1 });
            if decorated(style) {
                decorations.extend(run(0..range.start, style.clone()));
            }
            decorations.extend(run(
                range.clone(),
                style.clone().decoration(TextDecoration::UNDERLINE),
            ));
            if decorated(style) {
                decorations.extend(run(range.end..display.len(), style.clone()));
            }
            return decorations.into();
        }
        if !decorated(style) || controller.with_value(|value| value.text.is_empty()) {
            return no_decorations();
        }
        run(0..display.len(), style.clone()).into_iter().collect()
    })
}

impl WidgetTree {
    /// Whether this field currently has an active spell-check service.
    #[doc(hidden)]
    #[must_use]
    pub fn text_field_spell_check_enabled(&self, id: ElementId) -> bool {
        self.elements
            .get(id.0)
            .and_then(Element::editor_state)
            .is_some_and(|editor| editor.spell_check_session.is_some())
    }

    /// Flutter's `findSuggestionSpanAtCursorIndex` for this mounted editor.
    /// The caret offset is in UTF-8 bytes, like the editing controller.
    #[must_use]
    pub fn text_field_suggestion_span_at_cursor_index(
        &self,
        element: ElementId,
        cursor_index: usize,
    ) -> Option<incular_platform::SuggestionSpan> {
        let owner = self.elements.get(element.0)?;
        let session = owner.editor_state()?.spell_check_session.as_ref()?;
        let results = session.received()?;
        if session.requires_current_text()
            && let WidgetKind::TextField(spec) = owner.widget.kind()
            && !spec
                .controller
                .with_value(|value| value.text == results.spell_checked_text)
        {
            return None;
        }
        results.suggestion_span_at(cursor_index).cloned()
    }

    /// Desktop spelling may offer a distinct menu over a current misspelling.
    #[doc(hidden)]
    pub fn text_field_native_misspelling_at(&self, element: ElementId, offset: usize) -> bool {
        self.elements
            .get(element.0)
            .and_then(Element::editor_state)
            .and_then(|editor| editor.spell_check_session.as_ref())
            .is_some_and(|session| session.requires_current_text())
            && self
                .text_field_suggestion_span_at_cursor_index(element, offset)
                .is_some()
            && self.text_field_spell_check_toolbar(element).is_some()
    }

    /// Whether the current spell provider fetches menu suggestions lazily.
    #[doc(hidden)]
    pub fn text_field_lazy_spell_suggestions(&self, element: ElementId) -> bool {
        self.elements
            .get(element.0)
            .and_then(Element::editor_state)
            .and_then(|editor| editor.spell_check_session.as_ref())
            .is_some_and(|session| session.lazy_suggestions())
    }

    /// Resolve one current misspelled span, without retaining the field in
    /// an asynchronous native callback or sending any private text.
    #[doc(hidden)]
    pub fn text_field_request_spell_suggestions(
        &self,
        element: ElementId,
        controller: &TextEditingController,
        span: &incular_platform::SuggestionSpan,
        cancelled: std::sync::Arc<std::sync::atomic::AtomicBool>,
        done: incular_platform::SpellCheckSuggestionsCallback,
    ) -> bool {
        let Some(owner) = self.elements.get(element.0) else {
            return false;
        };
        let WidgetKind::TextField(spec) = owner.widget.kind() else {
            return false;
        };
        if spec.spell_check_suppressed || &spec.controller != controller {
            return false;
        }
        owner
            .editor_state()
            .and_then(|editor| editor.spell_check_session.as_ref())
            .is_some_and(|session| {
                session.fetch_word_suggestions(controller, span, cancelled, done)
            })
    }

    /// Extra dictionary actions for the current native-check result.
    #[doc(hidden)]
    pub fn text_field_spell_word_buttons(
        &self,
        element: ElementId,
        controller: &TextEditingController,
        span: &incular_platform::SuggestionSpan,
    ) -> Vec<crate::ContextMenuButtonItem> {
        self.elements
            .get(element.0)
            .and_then(Element::editor_state)
            .and_then(|editor| editor.spell_check_session.as_ref())
            .map_or_else(Vec::new, |session| session.word_buttons(controller, span))
    }

    /// The latest spell check results of the text field, Flutter's
    /// `EditableTextState.spellCheckResults`: `None` before the first answer
    /// or without spell checking.
    #[doc(hidden)]
    #[must_use]
    pub fn text_field_spell_check_results(
        &self,
        element: ElementId,
    ) -> Option<incular_platform::SpellCheckResults> {
        self.elements
            .get(element.0)?
            .editor_state()?
            .spell_check_session
            .as_ref()?
            .results()
    }
}
