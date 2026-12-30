//! Structural metadata for the sealed built-in widget taxonomy.
//!
//! Child topology, stable type identity, and lowering families live here so descriptor construction and retained execution do not duplicate taxonomy knowledge.

use super::super::*;
use crate::util::same_rc;

impl std::fmt::Debug for WidgetKind {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Box { size, color } => f
                .debug_struct("Box")
                .field("size", size)
                .field("color", color)
                .finish(),
            Self::Shape {
                path,
                fill,
                stroke,
                size,
            } => f
                .debug_struct("PathView")
                .field("path", &path.id())
                .field("fill", fill)
                .field("stroke", stroke)
                .field("size", size)
                .finish(),
            Self::CustomPaint { size, drawing, .. } => f
                .debug_struct("CustomPaint")
                .field("size", size)
                .field(
                    "command_count",
                    &drawing.as_ref().map_or(0, |drawing| drawing.list.len()),
                )
                .finish(),
            Self::Colored {
                color,
                is_anti_alias,
                ..
            } => f
                .debug_struct("ColoredBox")
                .field("color", color)
                .field("is_anti_alias", is_anti_alias)
                .finish(),
            Self::Decorated {
                size,
                background,
                border,
                radius,
                ..
            } => f
                .debug_struct("DecoratedBox")
                .field("size", size)
                .field("background", background)
                .field("border", border)
                .field("radius", radius)
                .finish(),
            Self::Banner {
                message,
                text_direction,
                location,
                layout_direction,
                color,
                text_style,
                shadow,
                child,
            } => f
                .debug_struct("Banner")
                .field("message", message)
                .field("text_direction", text_direction)
                .field("location", location)
                .field("layout_direction", layout_direction)
                .field("color", color)
                .field("text_style", text_style)
                .field("shadow", shadow)
                .field("child", child)
                .finish(),
            Self::Button(spec) => f
                .debug_struct("Button")
                .field("size", &spec.size)
                .field("color", &spec.color)
                .field("action", &spec.action)
                .finish(),
            Self::Text {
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
                pointer_spans,
                inline,
                strut,
            } => f
                .debug_struct(self.structure().widget_type.name())
                .field("text", text)
                .field("style", style)
                .field("style_source", style_source)
                .field("text_direction", text_direction)
                .field("align", align)
                .field("text_width_basis", text_width_basis)
                .field("soft_wrap", soft_wrap)
                .field("max_lines", max_lines)
                .field("overflow", overflow)
                .field("selection_color", selection_color)
                .field("device_pixel_ratio", device_pixel_ratio)
                .field("text_height_behavior", text_height_behavior)
                .field("hyphens", hyphens)
                .field("text_scaler", text_scaler)
                .field("spans", &spans.as_ref().map(|runs| runs.len()))
                .field(
                    "pointer_spans",
                    &pointer_spans.as_ref().map(|spans| spans.ranges.len()),
                )
                .field(
                    "inline",
                    &inline.as_ref().map(|inline| inline.0.placeholders.len()),
                )
                .field("strut", strut)
                .finish(),
            Self::Image {
                image,
                debug_image_label,
                width,
                height,
                scale,
                fit,
                repeat,
                alignment,
                sampling: _,
                is_anti_alias,
                blend_mode,
                center_slice,
                match_text_direction,
                source_effects,
                opacity_animation,
            } => f
                .debug_struct("Image")
                .field("id", &image.as_ref().map(incular_image::ImageHandle::id))
                .field("debug_image_label", debug_image_label)
                .field("width", width)
                .field("height", height)
                .field("scale", scale)
                .field("fit", fit)
                .field("repeat", repeat)
                .field("alignment", alignment)
                .field("blend_mode", blend_mode)
                .field("center_slice", center_slice)
                .field("is_anti_alias", is_anti_alias)
                .field("match_text_direction", match_text_direction)
                .field("source_effects", source_effects)
                .field("opacity_animation", opacity_animation)
                .finish(),
            Self::TextField(spec) => f
                .debug_struct("TextField")
                .field("placeholder", &spec.placeholder)
                .finish(),
            Self::Padding { padding, child, .. } => f
                .debug_struct("Padding")
                .field("padding", padding)
                .field("child", child)
                .finish(),
            Self::Constrained {
                constraints,
                fill_axes,
                is_sized_box,
                child,
            } => f
                .debug_struct(if *is_sized_box {
                    "SizedBox"
                } else {
                    "ConstrainedBox"
                })
                .field("constraints", constraints)
                .field("fill_axes", fill_axes)
                .field("child", child)
                .finish(),
            Self::Limited {
                max_width,
                max_height,
                child,
            } => f
                .debug_struct("LimitedBox")
                .field("max_width", max_width)
                .field("max_height", max_height)
                .field("child", child)
                .finish(),
            Self::Placeholder {
                max_width,
                max_height,
                child,
            } => f
                .debug_struct("Placeholder")
                .field("fallback_width", max_width)
                .field("fallback_height", max_height)
                .field("paint", child)
                .finish(),
            Self::Overflow {
                min_width,
                max_width,
                min_height,
                max_height,
                alignment,
                fit,
                child,
            } => f
                .debug_struct("OverflowBox")
                .field("min_width", min_width)
                .field("max_width", max_width)
                .field("min_height", min_height)
                .field("max_height", max_height)
                .field("alignment", alignment)
                .field("fit", fit)
                .field("child", child)
                .finish(),
            Self::SizedOverflow {
                size,
                alignment,
                child,
            } => f
                .debug_struct("SizedOverflowBox")
                .field("size", size)
                .field("alignment", alignment)
                .field("child", child)
                .finish(),
            Self::Unconstrained {
                constrained_axis,
                alignment,
                text_direction,
                transform,
                clip_behavior,
                child,
            } => f
                .debug_struct(if transform.is_some() {
                    "ConstraintsTransformBox"
                } else {
                    "UnconstrainedBox"
                })
                .field("clip_behavior", clip_behavior)
                .field("constrained_axis", constrained_axis)
                .field("alignment", alignment)
                .field("text_direction", text_direction)
                .field("child", child)
                .finish(),
            Self::Fractional {
                width_factor,
                height_factor,
                alignment,
                child,
            } => f
                .debug_struct("FractionallySizedBox")
                .field("width_factor", width_factor)
                .field("height_factor", height_factor)
                .field("alignment", alignment)
                .field("child", child)
                .finish(),
            Self::ProxyLayout { mode, child } => f
                .debug_struct("ProxyLayout")
                .field("mode", mode)
                .field("child", child)
                .finish(),
            Self::Baseline {
                baseline,
                baseline_type,
                child,
            } => f
                .debug_struct("Baseline")
                .field("baseline", baseline)
                .field("baseline_type", baseline_type)
                .field("child", child)
                .finish(),
            Self::RepaintBoundary {
                child,
                enabled,
                snapshot,
            } => f
                .debug_struct("RepaintBoundary")
                .field("child", child)
                .field("enabled", &enabled.unwrap_or(true))
                .field("snapshot", snapshot)
                .finish(),
            Self::AnimationTicker {
                controller,
                auto_start,
                repeat,
                revision,
                retarget,
                child,
                ..
            } => f
                .debug_struct("AnimationTicker")
                .field("controller", controller)
                .field("auto_start", auto_start)
                .field("repeat", repeat)
                .field("revision", &revision.get())
                .field("retarget", retarget)
                .field("child", child)
                .finish(),
            Self::Gesture { child, .. } => f
                .debug_struct("GestureDetector")
                .field("child", child)
                .finish(),
            Self::RawInput { kind, child } => f
                .debug_struct("RawInput")
                .field("type", &kind.type_())
                .field("child", child)
                .finish(),
            Self::Draggable { child, .. } => {
                f.debug_struct("Draggable").field("child", child).finish()
            }
            Self::DragTarget { child, .. } => {
                f.debug_struct("DragTarget").field("child", child).finish()
            }
            Self::IgnorePointer { ignoring, child } => f
                .debug_struct("IgnorePointer")
                .field("ignoring", ignoring)
                .field("child", child)
                .finish(),
            Self::AbsorbPointer { absorbing, child } => f
                .debug_struct("AbsorbPointer")
                .field("absorbing", absorbing)
                .field("child", child)
                .finish(),
            Self::Align {
                alignment,
                width_factor,
                height_factor,
                is_center,
                child,
            } => f
                .debug_struct(if *is_center { "Center" } else { "Align" })
                .field("alignment", alignment)
                .field("width_factor", width_factor)
                .field("height_factor", height_factor)
                .field("child", child)
                .finish(),
            Self::Flex {
                axis,
                main_axis_alignment,
                main_axis_size,
                cross_axis_alignment,
                text_direction,
                text_baseline,
                vertical_direction,
                spacing,
                clip_behavior,
                children,
                ..
            } => f
                .debug_struct(self.structure().widget_type.name())
                .field("clip_behavior", clip_behavior)
                .field("axis", axis)
                .field("main_axis_alignment", main_axis_alignment)
                .field("main_axis_size", main_axis_size)
                .field("cross_axis_alignment", cross_axis_alignment)
                .field("text_direction", text_direction)
                .field("text_baseline", text_baseline)
                .field("vertical_direction", vertical_direction)
                .field("spacing", spacing)
                .field("children", children)
                .finish(),
            Self::Flexible {
                flex,
                fit,
                is_expanded,
                child,
            } => f
                .debug_struct(if *is_expanded { "Expanded" } else { "Flexible" })
                .field("flex", flex)
                .field("fit", fit)
                .field("child", child)
                .finish(),
            Self::ListBody {
                axis,
                reverse,
                children,
            } => f
                .debug_struct("ListBody")
                .field("axis", axis)
                .field("reverse", reverse)
                .field("children", children)
                .finish(),
            Self::OverflowBar {
                spacing,
                overflow_spacing,
                overflow_alignment,
                alignment,
                overflow_direction,
                text_direction,
                children,
            } => f
                .debug_struct("OverflowBar")
                .field("spacing", spacing)
                .field("overflow_spacing", overflow_spacing)
                .field("overflow_alignment", overflow_alignment)
                .field("alignment", alignment)
                .field("overflow_direction", overflow_direction)
                .field("text_direction", text_direction)
                .field("children", children)
                .finish(),
            Self::Wrap {
                axis,
                alignment,
                spacing,
                run_alignment,
                run_spacing,
                cross_axis_alignment,
                text_direction,
                vertical_direction,
                clip_behavior,
                children,
            } => f
                .debug_struct("Wrap")
                .field("axis", axis)
                .field("alignment", alignment)
                .field("spacing", spacing)
                .field("run_alignment", run_alignment)
                .field("run_spacing", run_spacing)
                .field("cross_axis_alignment", cross_axis_alignment)
                .field("text_direction", text_direction)
                .field("vertical_direction", vertical_direction)
                .field("clip_behavior", clip_behavior)
                .field("children", children)
                .finish(),
            Self::Table {
                columns,
                column_spacing,
                row_spacing,
                column_widths,
                default_column_width,
                default_vertical_alignment,
                text_direction,
                text_baseline,
                border,
                explicit_row_keys,
                row_decoration_slots,
                sparse_grid,
                children,
            } => f
                .debug_struct("Table")
                .field("columns", columns)
                .field("column_spacing", column_spacing)
                .field("column_widths", column_widths)
                .field("default_column_width", default_column_width)
                .field("default_vertical_alignment", default_vertical_alignment)
                .field("row_spacing", row_spacing)
                .field("text_direction", text_direction)
                .field("text_baseline", text_baseline)
                .field("border", border)
                .field("explicit_row_keys", explicit_row_keys)
                .field("row_decoration_slots", row_decoration_slots)
                .field("sparse_grid", sparse_grid)
                .field("children", children)
                .finish(),
            Self::CustomLayout { delegate, children } => f
                .debug_struct(delegate.type_name())
                .field("children", children)
                .finish(),
            Self::LayoutId { id, child } => f
                .debug_struct("LayoutId")
                .field("id", id)
                .field("child", child)
                .finish(),
            Self::Stack {
                alignment,
                text_direction,
                fit,
                clip_behavior,
                children,
            } => f
                .debug_struct("Stack")
                .field("alignment", alignment)
                .field("text_direction", text_direction)
                .field("fit", fit)
                .field("clip_behavior", clip_behavior)
                .field("children", children)
                .finish(),
            Self::ClipRect {
                clip_behavior,
                child,
                ..
            } => f
                .debug_struct("ClipRect")
                .field("clip_behavior", clip_behavior)
                .field("child", child)
                .finish(),
            Self::ClipRRect {
                radius,
                directional_radius,
                clip_behavior,
                child,
                ..
            } => f
                .debug_struct("ClipRRect")
                .field("radius", radius)
                .field("directional_radius", directional_radius)
                .field("clip_behavior", clip_behavior)
                .field("child", child)
                .finish(),
            Self::ClipOval {
                clip_behavior,
                child,
                ..
            } => f
                .debug_struct("ClipOval")
                .field("clip_behavior", clip_behavior)
                .field("child", child)
                .finish(),
            Self::ClipPath {
                path,
                clip_behavior,
                child,
                ..
            } => f
                .debug_struct("ClipPath")
                .field("path", path)
                .field("clip_behavior", clip_behavior)
                .field("child", child)
                .finish(),
            Self::Positioned {
                left,
                top,
                right,
                bottom,
                width,
                height,
                child,
            } => f
                .debug_struct("Positioned")
                .field("left", left)
                .field("top", top)
                .field("right", right)
                .field("bottom", bottom)
                .field("width", width)
                .field("height", height)
                .field("child", child)
                .finish(),
            Self::IndexedStack {
                alignment,
                text_direction,
                index,
                fit,
                clip_behavior,
                children,
            } => f
                .debug_struct("IndexedStack")
                .field("alignment", alignment)
                .field("text_direction", text_direction)
                .field("index", index)
                .field("fit", fit)
                .field("clip_behavior", clip_behavior)
                .field("children", children)
                .finish(),
            Self::LayoutBuilder { .. } => f.debug_struct("LayoutBuilder").finish(),
            Self::Visibility {
                visible,
                reported_visible,
                inherited_ticker,
                hidden,
                child,
                ..
            } => f
                .debug_struct("Visibility")
                .field("visible", visible)
                .field("reported_visible", reported_visible)
                .field("inherited_ticker", inherited_ticker)
                .field("hidden", hidden)
                .field("child", child)
                .finish(),
            Self::AspectRatio { ratio, child } => f
                .debug_struct("AspectRatio")
                .field("ratio", ratio)
                .field("child", child)
                .finish(),
            Self::SizeObserver { observer, child } => f
                .debug_struct("SizeObserver")
                .field("observer", observer)
                .field("child", child)
                .finish(),
            Self::Scroll { .. } => f.debug_struct("ScrollView").finish(),
            Self::RawScrollbar {
                controller,
                style,
                cursor,
                shape,
                child,
                ..
            } => f
                .debug_struct("RawScrollbar")
                .field("controller", controller)
                .field("style", style)
                .field("cursor", cursor)
                .field("shape", shape)
                .field("child", child)
                .finish(),
            Self::ListWheelScrollView { config } => f
                .debug_struct("ListWheelScrollView")
                .field("config", config)
                .finish(),
            Self::ListWheelViewport { config } => f
                .debug_struct("ListWheelViewport")
                .field("config", config)
                .finish(),
            Self::DraggableScrollableSheet { config } => f
                .debug_struct("DraggableScrollableSheet")
                .field("config", config)
                .finish(),
            Self::DraggableScrollableActuator { actuator, child } => f
                .debug_struct("DraggableScrollableActuator")
                .field("actuator", actuator)
                .field("child", child)
                .finish(),
            Self::TwoDimensionalScrollView { config } => f
                .debug_struct("TwoDimensionalScrollView")
                .field("config", config)
                .finish(),
            Self::TwoDimensionalViewport { config } => f
                .debug_struct("TwoDimensionalViewport")
                .field("config", config)
                .finish(),
            Self::PersistentHeader { .. } => f.debug_struct("PersistentHeader").finish(),
            Self::NotificationListener { child, .. } => f
                .debug_struct("NotificationListener")
                .field("child", child)
                .finish(),
            Self::SliverViewport { config } => f
                .debug_struct("SliverViewport")
                .field("config", config)
                .finish(),
            Self::Translate { .. } => f.debug_struct("Translate").finish(),
            Self::Transform {
                transform,
                origin,
                alignment,
                fraction,
                transform_hit_tests,
                slot,
                ..
            } => f
                .debug_struct("Transform")
                .field("transform", transform)
                .field("origin", origin)
                .field("alignment", alignment)
                .field("fraction", fraction)
                .field("transform_hit_tests", transform_hit_tests)
                .field("slot", slot)
                .finish(),
            Self::Affine { controller, .. } => f
                .debug_struct("MotionTransform")
                .field("controller", controller)
                .finish(),
            Self::InlineScale {
                font_size,
                scaler,
                child,
            } => f
                .debug_struct("InlineScale")
                .field("font_size", font_size)
                .field("scaler", scaler)
                .field("child", child)
                .finish(),
            Self::Scale {
                controller, origin, ..
            } => f
                .debug_struct("ScaleTransition")
                .field("controller", controller)
                .field("origin", origin)
                .finish(),
            Self::Rotation {
                controller, origin, ..
            } => f
                .debug_struct("RotationTransition")
                .field("controller", controller)
                .field("origin", origin)
                .finish(),
            Self::FittedBox { fit, alignment, .. } => f
                .debug_struct("FittedBox")
                .field("fit", fit)
                .field("alignment", alignment)
                .finish(),
            Self::Opacity {
                alpha, controller, ..
            } => f
                .debug_struct("Opacity")
                .field("alpha", alpha)
                .field("controller", controller)
                .finish(),
            Self::Blur {
                sigma_x,
                sigma_y,
                controller,
                tile_mode,
                sample_bounds,
                enabled,
                ..
            } => f
                .debug_struct("Blur")
                .field("sigma_x", sigma_x)
                .field("sigma_y", sigma_y)
                .field("controller", controller)
                .field("tile_mode", tile_mode)
                .field("sample_bounds", sample_bounds)
                .field("enabled", enabled)
                .finish(),
            Self::ViewportStretch { axis, strength, .. } => f
                .debug_struct("StretchEffect")
                .field("axis", axis)
                .field("strength", strength)
                .finish(),
            Self::DropShadow {
                offset,
                sigma_x,
                sigma_y,
                color,
                shadow_only,
                controller,
                ..
            } => f
                .debug_struct("DropShadow")
                .field("offset", offset)
                .field("sigma_x", sigma_x)
                .field("sigma_y", sigma_y)
                .field("color", color)
                .field("shadow_only", shadow_only)
                .field("controller", controller)
                .finish(),
            Self::ImageFilterChain {
                stages, enabled, ..
            } => f
                .debug_struct("ImageFiltered")
                .field("stages", stages)
                .field("enabled", enabled)
                .finish(),
            Self::ColorFiltered {
                filter, controller, ..
            } => f
                .debug_struct("ColorFiltered")
                .field("filter", filter)
                .field("controller", controller)
                .finish(),
            Self::Blend { mode, .. } => f.debug_struct("Blend").field("mode", mode).finish(),
            Self::ShaderMask { blend_mode, .. } => f
                .debug_struct("ShaderMask")
                .field("blend_mode", blend_mode)
                .finish(),
            Self::BackdropFilter {
                blur,
                blend_mode,
                enabled,
                matrix,
                filter_config,
                backdrop_key,
                grouped,
                ..
            } => f
                .debug_struct("BackdropFilter")
                .field("blur", blur)
                .field("blend_mode", blend_mode)
                .field("enabled", enabled)
                .field("matrix", matrix)
                .field("filter_config", filter_config)
                .field("backdrop_key", backdrop_key)
                .field("grouped", grouped)
                .finish(),
            Self::AnnotatedRegion { sized, .. } => f
                .debug_struct("AnnotatedRegion")
                .field("sized", sized)
                .finish(),
            Self::CompositedTransformTarget { link, .. } => f
                .debug_struct("CompositedTransformTarget")
                .field("link", link)
                .finish(),
            Self::CompositedTransformFollower {
                link,
                show_when_unlinked,
                offset,
                target_anchor,
                follower_anchor,
                ..
            } => f
                .debug_struct("CompositedTransformFollower")
                .field("link", link)
                .field("show_when_unlinked", show_when_unlinked)
                .field("offset", offset)
                .field("target_anchor", target_anchor)
                .field("follower_anchor", follower_anchor)
                .finish(),
            Self::SelectableText { text, style, align } => f
                .debug_struct("SelectableText")
                .field("text", text)
                .field("style", style)
                .field("align", align)
                .finish(),
            Self::SelectionArea { controller, .. } => f
                .debug_struct("SelectionArea")
                .field("controller", controller)
                .finish(),
            Self::SelectionContainer { delegate, .. } => f
                .debug_struct("SelectionContainer")
                .field("delegate", delegate)
                .finish(),
            Self::SelectionListener {
                notifier, delegate, ..
            } => f
                .debug_struct("SelectionListener")
                .field("notifier", notifier)
                .field("delegate", delegate)
                .finish(),
            Self::IndexedSemantics { index, .. } => f
                .debug_struct("IndexedSemantics")
                .field("index", index)
                .finish(),
            Self::SemanticsDebugger {
                label_style,
                max_nodes,
                ..
            } => f
                .debug_struct("SemanticsDebugger")
                .field("label_style", label_style)
                .field("max_nodes", max_nodes)
                .finish(),
        }
    }
}
impl PartialEq for ButtonSpec {
    fn eq(&self, other: &Self) -> bool {
        self.size == other.size
            && self.color == other.color
            && self.hover_color == other.hover_color
            && self.pressed_color == other.pressed_color
            && self.focused_color == other.focused_color
            && self.disabled_color == other.disabled_color
            && self.border_radius == other.border_radius
            && self.enabled == other.enabled
            && self.focusable_when_disabled == other.focusable_when_disabled
            && self.autofocus == other.autofocus
            && self.action == other.action
            && self.hover_action == other.hover_action
            && self.exit_action == other.exit_action
            && self.has_callback == other.has_callback
            && self.child == other.child
            && self.interaction == other.interaction
            && self.policy == other.policy
            && self.mouse_cursor == other.mouse_cursor
            && same_rc(&self.callback, &other.callback)
            && same_rc(&self.hover_callback, &other.hover_callback)
            && same_rc(&self.exit_callback, &other.exit_callback)
    }
}

impl PartialEq for TextFieldSpec {
    fn eq(&self, other: &Self) -> bool {
        self.controller == other.controller
            && same_rc(&self.overlay_config, &other.overlay_config)
            && self.literal_spans == other.literal_spans
            && self.inline == other.inline
            && self.group_id == other.group_id
            && self.focus_node == other.focus_node
            && self.autofocus == other.autofocus
            && self.select_all_on_focus == other.select_all_on_focus
            && self.size == other.size
            && self.style == other.style
            && self.text_scaler == other.text_scaler
            && self.strut == other.strut
            && self.placeholder == other.placeholder
            && self.placeholder_color == other.placeholder_color
            && self.focused_border == other.focused_border
            && self.focused_border_outset == other.focused_border_outset
            && self.content_padding == other.content_padding
            && self.clip_behavior == other.clip_behavior
            && self.drag_start_behavior == other.drag_start_behavior
            && self.fixed_scroll_offset == other.fixed_scroll_offset
            && self.scroll_controller == other.scroll_controller
            && self.scroll_physics == other.scroll_physics
            && self.allow_implicit_caret_scrolling == other.allow_implicit_caret_scrolling
            && self.multiline == other.multiline
            && self.center_single_line == other.center_single_line
            && self.min_lines == other.min_lines
            && self.max_lines == other.max_lines
            && self.expands == other.expands
            && self.force_line == other.force_line
            && self.text_width_basis == other.text_width_basis
            && self.text_height_behavior == other.text_height_behavior
            && self.text_align == other.text_align
            && self.enabled == other.enabled
            && self.read_only == other.read_only
            && self.renderer_ignores_pointer == other.renderer_ignores_pointer
            && self.platform_tap_selection == other.platform_tap_selection
            && self.has_selection_gesture_builder == other.has_selection_gesture_builder
            && self.selection_gesture_builder_enabled == other.selection_gesture_builder_enabled
            && self.selection_force_press_enabled == other.selection_force_press_enabled
            && self.obscure_text == other.obscure_text
            && self.obscuring_character == other.obscuring_character
            && self.keyboard_selection_enabled == other.keyboard_selection_enabled
            && self.cursor_width == other.cursor_width
            && self.cursor_height == other.cursor_height
            && self.cursor_radius == other.cursor_radius
            && self.show_cursor == other.show_cursor
            && self.paint_cursor_above_text == other.paint_cursor_above_text
            && self.painters == other.painters
            && self.selection_handle_links == other.selection_handle_links
            && self.cursor_color == other.cursor_color
            && self.mouse_cursor == other.mouse_cursor
            && self.background_cursor_color == other.background_cursor_color
            && self.selection_color == other.selection_color
            && self.selection_height_style == other.selection_height_style
            && self.selection_width_style == other.selection_width_style
            && self.autocorrection_text_rect_color == other.autocorrection_text_rect_color
            && self.text_direction == other.text_direction
            && self.locale == other.locale
            && self.paragraph_layout == other.paragraph_layout
            && self.infer_autocorrect == other.infer_autocorrect
            && self.traits == other.traits
            && self.scroll_padding == other.scroll_padding
            && self.cursor_opacity_animates == other.cursor_opacity_animates
            && same_rc(&self.on_editing_complete, &other.on_editing_complete)
            && same_rc(&self.on_submit, &other.on_submit)
            && same_rc(&self.on_tap_outside, &other.on_tap_outside)
            && same_rc(&self.on_tap_up_outside, &other.on_tap_up_outside)
            && same_rc(
                &self.on_selection_handle_tapped,
                &other.on_selection_handle_tapped,
            )
            && same_rc(&self.on_app_private_command, &other.on_app_private_command)
            && self.content_insertion == other.content_insertion
            && same_rc(&self.edit_transform, &other.edit_transform)
            && same_rc(&self.edit_changed, &other.edit_changed)
            && same_rc(&self.edit_selection_changed, &other.edit_selection_changed)
            && self.has_context_menu_builder == other.has_context_menu_builder
            && self.legacy_selection_controls == other.legacy_selection_controls
            && self.toolbar_options == other.toolbar_options
            && same_rc(&self.context_menu, &other.context_menu)
            && self.show_selection_handles == other.show_selection_handles
            && same_rc(&self.selection_handles, &other.selection_handles)
            && self.spell_check == other.spell_check
            && self.spell_check_suppressed == other.spell_check_suppressed
            && self.stylus_handwriting_enabled == other.stylus_handwriting_enabled
            && same_rc(&self.text_magnifier, &other.text_magnifier)
    }
}

impl PartialEq for WidgetKind {
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Box { size: a, color: b }, Self::Box { size: c, color: d }) => a == c && b == d,
            (
                Self::Shape {
                    path: a,
                    fill: b,
                    stroke: c,
                    size: d,
                },
                Self::Shape {
                    path: e,
                    fill: f,
                    stroke: g,
                    size: h,
                },
            ) => a == e && b == f && c == g && d == h,
            (
                Self::CustomPaint {
                    size: a,
                    drawing: b,
                    painter: p,
                    foreground_painter: left_foreground,
                    children: left_children,
                    child: left_child,
                },
                Self::CustomPaint {
                    size: c,
                    drawing: d,
                    painter: q,
                    foreground_painter: right_foreground,
                    children: right_children,
                    child: right_child,
                },
            ) => {
                a == c
                    && b == d
                    && p == q
                    && left_foreground == right_foreground
                    && left_child == right_child
                    && left_children == right_children
            }
            (
                Self::Limited {
                    max_width: a,
                    max_height: b,
                    child: c,
                },
                Self::Limited {
                    max_width: d,
                    max_height: e,
                    child: f,
                },
            )
            | (
                Self::Placeholder {
                    max_width: a,
                    max_height: b,
                    child: c,
                },
                Self::Placeholder {
                    max_width: d,
                    max_height: e,
                    child: f,
                },
            ) => a == d && b == e && c == f,
            (
                Self::SelectableText {
                    text: a,
                    style: b,
                    align: c,
                },
                Self::SelectableText {
                    text: d,
                    style: e,
                    align: f,
                },
            ) => a == d && b == e && c == f,
            (
                Self::SelectionArea {
                    controller: a,
                    child: b,
                    context_menu: e,
                    focus_node: g,
                    selection_handles: i,
                },
                Self::SelectionArea {
                    controller: c,
                    child: d,
                    context_menu: f,
                    focus_node: h,
                    selection_handles: j,
                },
            ) => {
                a == c
                    && b == d
                    && g == h
                    && crate::util::same_rc(e, f)
                    && crate::util::same_rc(i, j)
            }
            (
                Self::SelectionContainer {
                    delegate: a,
                    child: b,
                    registrar: e,
                },
                Self::SelectionContainer {
                    delegate: c,
                    child: d,
                    registrar: f,
                },
            ) => a == c && b == d && e == f,
            (
                Self::SelectionListener {
                    notifier: a,
                    delegate: b,
                    child: c,
                },
                Self::SelectionListener {
                    notifier: d,
                    delegate: e,
                    child: f,
                },
            ) => a == d && b == e && c == f,
            (
                Self::IndexedSemantics { index: a, child: b },
                Self::IndexedSemantics { index: c, child: d },
            ) => a == c && b == d,
            (
                Self::SemanticsDebugger {
                    label_style: a,
                    max_nodes: b,
                    child: c,
                    input,
                },
                Self::SemanticsDebugger {
                    label_style: d,
                    max_nodes: e,
                    child: f,
                    input: newer,
                },
            ) => a == d && b == e && c == f && Rc::ptr_eq(input, newer),
            (
                Self::Overflow {
                    min_width: a,
                    max_width: b,
                    min_height: c,
                    max_height: d,
                    alignment: k,
                    fit: first_fit,
                    child: e,
                },
                Self::Overflow {
                    min_width: f,
                    max_width: g,
                    min_height: h,
                    max_height: i,
                    alignment: l,
                    fit: second_fit,
                    child: j,
                },
            ) => {
                a == f && b == g && c == h && d == i && k == l && first_fit == second_fit && e == j
            }
            (
                Self::SizedOverflow {
                    size: first_size,
                    alignment: first_alignment,
                    child: first_child,
                },
                Self::SizedOverflow {
                    size: second_size,
                    alignment: second_alignment,
                    child: second_child,
                },
            ) => {
                first_size == second_size
                    && first_alignment == second_alignment
                    && first_child == second_child
            }
            (Self::ProxyLayout { mode: a, child: b }, Self::ProxyLayout { mode: c, child: d }) => {
                a == c && b == d
            }
            (
                Self::RepaintBoundary {
                    child: a,
                    enabled: ae,
                    snapshot: ar,
                },
                Self::RepaintBoundary {
                    child: b,
                    enabled: be,
                    snapshot: br,
                },
            ) => a == b && ae == be && ar == br,
            (
                Self::AnimationTicker {
                    controller: a,
                    auto_start: a_start,
                    repeat: a_repeat,
                    revision: a_revision,
                    retarget: a_retarget,
                    frame: a_frame,
                    child: b,
                },
                Self::AnimationTicker {
                    controller: c,
                    auto_start: c_start,
                    repeat: c_repeat,
                    revision: c_revision,
                    retarget: c_retarget,
                    frame: c_frame,
                    child: d,
                },
            ) => {
                a == c
                    && a_start == c_start
                    && a_repeat == c_repeat
                    && Rc::ptr_eq(a_revision, c_revision)
                    && a_retarget == c_retarget
                    && a_frame == c_frame
                    && b == d
            }
            (
                Self::Gesture {
                    behavior: a_behavior,
                    callbacks: a,
                    child: b,
                },
                Self::Gesture {
                    behavior: b_behavior,
                    callbacks: c,
                    child: d,
                },
            ) => a_behavior == b_behavior && gesture_callbacks_eq(a, c) && b == d,
            (
                Self::RawInput {
                    kind: left_kind,
                    child: left_child,
                },
                Self::RawInput {
                    kind: right_kind,
                    child: right_child,
                },
            ) => left_kind == right_kind && left_child == right_child,
            (
                Self::Draggable {
                    source: a,
                    child: b,
                    behavior: left,
                },
                Self::Draggable {
                    source: c,
                    child: d,
                    behavior: right,
                },
            ) => Rc::ptr_eq(a, c) && b == d && left == right,
            (
                Self::DragTarget {
                    target: a,
                    child: b,
                    behavior: left,
                },
                Self::DragTarget {
                    target: c,
                    child: d,
                    behavior: right,
                },
            ) => Rc::ptr_eq(a, c) && b == d && left == right,
            (
                Self::IgnorePointer {
                    ignoring: a,
                    child: b,
                },
                Self::IgnorePointer {
                    ignoring: c,
                    child: d,
                },
            ) => a == c && b == d,
            (
                Self::AbsorbPointer {
                    absorbing: a,
                    child: b,
                },
                Self::AbsorbPointer {
                    absorbing: c,
                    child: d,
                },
            ) => a == c && b == d,
            (
                Self::Table {
                    columns: a,
                    column_spacing: b,
                    row_spacing: c,
                    column_widths: cw,
                    default_column_width: dcw,
                    default_vertical_alignment: dva,
                    text_direction: tda,
                    text_baseline: tba,
                    border: ba,
                    explicit_row_keys: row_a,
                    row_decoration_slots: decor_a,
                    sparse_grid: grid_a,
                    children: d,
                },
                Self::Table {
                    columns: e,
                    column_spacing: f,
                    row_spacing: g,
                    column_widths: cx,
                    default_column_width: dcx,
                    default_vertical_alignment: dvb,
                    text_direction: tdb,
                    text_baseline: tbb,
                    border: bb,
                    explicit_row_keys: row_b,
                    row_decoration_slots: decor_b,
                    sparse_grid: grid_b,
                    children: h,
                },
            ) => {
                a == e
                    && b == f
                    && c == g
                    && cw == cx
                    && dcw == dcx
                    && dva == dvb
                    && tda == tdb
                    && tba == tbb
                    && ba == bb
                    && row_a == row_b
                    && decor_a == decor_b
                    && grid_a == grid_b
                    && d == h
            }
            (
                Self::Colored {
                    color: a,
                    is_anti_alias: b,
                    child: c,
                },
                Self::Colored {
                    color: d,
                    is_anti_alias: e,
                    child: f,
                },
            ) => a == d && b == e && c == f,
            (
                Self::Decorated {
                    size: a,
                    background: b,
                    border: c,
                    radius: d,
                    resolve_paint_radius: source_directional_radius,
                    child: e,
                    paint_child: source_painter,
                    paint_position: source_position,
                    hit_decoration: source_hit,
                },
                Self::Decorated {
                    size: f,
                    background: g,
                    border: h,
                    radius: i,
                    resolve_paint_radius: target_directional_radius,
                    child: j,
                    paint_child: target_painter,
                    paint_position: target_position,
                    hit_decoration: target_hit,
                },
            ) => {
                a == f
                    && b == g
                    && c == h
                    && d == i
                    && e == j
                    && source_directional_radius == target_directional_radius
                    && source_painter == target_painter
                    && source_position == target_position
                    && source_hit == target_hit
            }
            (
                Self::Banner {
                    message: a,
                    text_direction: b,
                    location: c,
                    layout_direction: d,
                    color: e,
                    text_style: f,
                    shadow: g,
                    child: h,
                },
                Self::Banner {
                    message: i,
                    text_direction: j,
                    location: k,
                    layout_direction: l,
                    color: m,
                    text_style: n,
                    shadow: o,
                    child: p,
                },
            ) => a == i && b == j && c == k && d == l && e == m && f == n && g == o && h == p,
            (Self::Button(left), Self::Button(right)) => left == right,
            (
                Self::Text {
                    text: a,
                    style: b,
                    style_source: left_style_source,
                    align: c,
                    text_width_basis: left_width_basis,
                    soft_wrap: d,
                    max_lines: e,
                    overflow: f,
                    selection_color: source_selection_color,
                    device_pixel_ratio: source_pixel_ratio,
                    text_direction: m,
                    text_height_behavior: q,
                    hyphens: left_hyphens,
                    text_scaler: s,
                    spans: t,
                    pointer_spans: before,
                    inline: w,
                    strut: x,
                },
                Self::Text {
                    text: g,
                    style: h,
                    style_source: right_style_source,
                    align: i,
                    text_width_basis: right_width_basis,
                    soft_wrap: j,
                    max_lines: k,
                    overflow: l,
                    selection_color: target_selection_color,
                    device_pixel_ratio: target_pixel_ratio,
                    text_direction: n,
                    text_height_behavior: r,
                    hyphens: right_hyphens,
                    text_scaler: u,
                    spans: v,
                    pointer_spans: after,
                    inline: y,
                    strut: z,
                },
            ) => {
                a == g
                    && b == h
                    && c == i
                    && d == j
                    && e == k
                    && f == l
                    && left_style_source == right_style_source
                    && left_width_basis == right_width_basis
                    && source_selection_color == target_selection_color
                    && source_pixel_ratio == target_pixel_ratio
                    && m == n
                    && q == r
                    && left_hyphens == right_hyphens
                    && s == u
                    && t == v
                    && before == after
                    && w == y
                    && x == z
            }
            (
                Self::Baseline {
                    baseline: a,
                    baseline_type: at,
                    child: b,
                },
                Self::Baseline {
                    baseline: c,
                    baseline_type: ct,
                    child: d,
                },
            ) => a == c && at == ct && b == d,
            (
                Self::Image {
                    image: a,
                    debug_image_label: a_label,
                    width: b,
                    height: c,
                    scale: s,
                    fit: d,
                    repeat: e,
                    alignment: k,
                    sampling: m,
                    is_anti_alias: aa,
                    blend_mode: o,
                    center_slice: q,
                    match_text_direction: u,
                    source_effects: m_effects,
                    opacity_animation: old_opacity,
                },
                Self::Image {
                    image: f,
                    debug_image_label: f_label,
                    width: g,
                    height: h,
                    scale: t,
                    fit: i,
                    repeat: j,
                    alignment: l,
                    sampling: n,
                    is_anti_alias: aa_next,
                    blend_mode: p,
                    center_slice: r,
                    match_text_direction: v,
                    source_effects: n_effects,
                    opacity_animation: new_opacity,
                },
            ) => {
                a == f
                    && b == g
                    && c == h
                    && s == t
                    && d == i
                    && e == j
                    && k == l
                    && m == n
                    && o == p
                    && aa == aa_next
                    && q == r
                    && u == v
                    && a_label == f_label
                    && m_effects == n_effects
                    && old_opacity == new_opacity
            }
            (Self::TextField(left), Self::TextField(right)) => left == right,
            (
                Self::Padding {
                    padding: a,
                    custom_border: a_border,
                    child: b,
                },
                Self::Padding {
                    padding: c,
                    custom_border: c_border,
                    child: d,
                },
            ) => {
                a == c
                    && std::mem::discriminant(a) == std::mem::discriminant(c)
                    && a_border == c_border
                    && b == d
            }
            (
                Self::Fractional {
                    width_factor: a,
                    height_factor: b,
                    alignment: g,
                    child: c,
                },
                Self::Fractional {
                    width_factor: d,
                    height_factor: e,
                    alignment: h,
                    child: f,
                },
            ) => a == d && b == e && g == h && c == f,
            (
                Self::ListBody {
                    axis: a,
                    reverse: b,
                    children: c,
                },
                Self::ListBody {
                    axis: d,
                    reverse: e,
                    children: f,
                },
            ) => a == d && b == e && c == f,
            (
                Self::OverflowBar {
                    spacing: a,
                    overflow_spacing: b,
                    overflow_alignment: c,
                    alignment: d,
                    overflow_direction: e,
                    text_direction: f,
                    children: g,
                },
                Self::OverflowBar {
                    spacing: h,
                    overflow_spacing: i,
                    overflow_alignment: j,
                    alignment: k,
                    overflow_direction: l,
                    text_direction: m,
                    children: n,
                },
            ) => a == h && b == i && c == j && d == k && e == l && f == m && g == n,
            (
                Self::Wrap {
                    axis: a,
                    alignment: b,
                    spacing: c,
                    run_alignment: d,
                    run_spacing: e,
                    cross_axis_alignment: f,
                    text_direction: g,
                    vertical_direction: h,
                    clip_behavior: clip_a,
                    children: i,
                },
                Self::Wrap {
                    axis: j,
                    alignment: k,
                    spacing: l,
                    run_alignment: m,
                    run_spacing: n,
                    cross_axis_alignment: o,
                    text_direction: p,
                    vertical_direction: q,
                    clip_behavior: clip_b,
                    children: r,
                },
            ) => {
                a == j
                    && b == k
                    && c == l
                    && d == m
                    && e == n
                    && f == o
                    && g == p
                    && h == q
                    && i == r
                    && clip_a == clip_b
            }
            (
                Self::Constrained {
                    constraints: a,
                    fill_axes: a_fill,
                    is_sized_box: sized_a,
                    child: b,
                },
                Self::Constrained {
                    constraints: c,
                    fill_axes: b_fill,
                    is_sized_box: sized_b,
                    child: d,
                },
            ) => a == c && a_fill == b_fill && b == d && sized_a == sized_b,
            (
                Self::Unconstrained {
                    constrained_axis: a,
                    alignment: ka,
                    text_direction: da,
                    transform: ta,
                    clip_behavior: ca,
                    child: b,
                },
                Self::Unconstrained {
                    constrained_axis: c,
                    alignment: kb,
                    text_direction: db,
                    transform: tb,
                    clip_behavior: cb,
                    child: d,
                },
            ) => a == c && ka == kb && da == db && ta == tb && ca == cb && b == d,
            (
                Self::Scroll {
                    controller: a,
                    restoration_id: restoration_a,
                    primary_selection: primary_a,
                    owns_scroll_position: owns_position_a,
                    axis: e,
                    reverse: f,
                    physics: g,
                    increment_calculator: ga,
                    inherit_physics: r,
                    keyboard_dismiss: dismiss_a,
                    clip_behavior: k,
                    drag_start_behavior: m,
                    hit_test_behavior: o,
                    child: b,
                },
                Self::Scroll {
                    controller: c,
                    restoration_id: restoration_b,
                    primary_selection: primary_b,
                    owns_scroll_position: owns_position_b,
                    axis: h,
                    reverse: i,
                    physics: j,
                    increment_calculator: ja,
                    inherit_physics: t,
                    keyboard_dismiss: dismiss_b,
                    clip_behavior: l,
                    drag_start_behavior: n,
                    hit_test_behavior: q,
                    child: d,
                },
            ) => {
                a == c
                    && restoration_a == restoration_b
                    && primary_a == primary_b
                    && owns_position_a == owns_position_b
                    && e == h
                    && f == i
                    && g == j
                    && ga == ja
                    && r == t
                    && dismiss_a == dismiss_b
                    && k == l
                    && m == n
                    && o == q
                    && b == d
            }
            (
                Self::RawScrollbar {
                    controller: a,
                    style: b,
                    cursor: c,
                    shape: i,
                    notification_snapshot: snapshot_a,
                    child: d,
                },
                Self::RawScrollbar {
                    controller: e,
                    style: f,
                    cursor: g,
                    shape: j,
                    notification_snapshot: snapshot_b,
                    child: h,
                },
            ) => a == e && b == f && c == g && d == h && i == j && snapshot_a == snapshot_b,
            (Self::ListWheelScrollView { config: a }, Self::ListWheelScrollView { config: b }) => {
                a == b
            }
            (Self::ListWheelViewport { config: a }, Self::ListWheelViewport { config: b }) => {
                a == b
            }
            (
                Self::DraggableScrollableSheet { config: a },
                Self::DraggableScrollableSheet { config: b },
            ) => a == b,
            (
                Self::DraggableScrollableActuator {
                    actuator: a,
                    child: b,
                },
                Self::DraggableScrollableActuator {
                    actuator: c,
                    child: d,
                },
            ) => a == c && b == d,
            (
                Self::TwoDimensionalScrollView { config: a },
                Self::TwoDimensionalScrollView { config: b },
            ) => a == b,
            (
                Self::TwoDimensionalViewport { config: a },
                Self::TwoDimensionalViewport { config: b },
            ) => a == b,
            (
                Self::PersistentHeader {
                    controller: a,
                    axis: e,
                    reverse: f,
                    pinned: g,
                    child: b,
                },
                Self::PersistentHeader {
                    controller: c,
                    axis: h,
                    reverse: i,
                    pinned: j,
                    child: d,
                },
            ) => a == c && e == h && f == i && g == j && b == d,
            (Self::SliverViewport { config: a }, Self::SliverViewport { config: b }) => a == b,
            (
                Self::Translate {
                    controller: a,
                    child: b,
                },
                Self::Translate {
                    controller: c,
                    child: d,
                },
            ) => a == c && b == d,
            (
                Self::Transform {
                    transform: a,
                    source_matrix: source_a,
                    origin: b,
                    alignment: aa,
                    fraction: c,
                    transform_hit_tests: d,
                    slot: k,
                    filter_quality: q,
                    child: e,
                },
                Self::Transform {
                    transform: f,
                    source_matrix: source_b,
                    origin: g,
                    alignment: af,
                    fraction: h,
                    transform_hit_tests: i,
                    slot: l,
                    filter_quality: r,
                    child: j,
                },
            ) => {
                a == f
                    && source_a == source_b
                    && b == g
                    && aa == af
                    && c == h
                    && d == i
                    && k == l
                    && q == r
                    && e == j
            }
            (
                Self::CustomLayout {
                    delegate: a,
                    children: b,
                },
                Self::CustomLayout {
                    delegate: c,
                    children: d,
                },
            ) => a == c && b == d,
            (Self::LayoutId { id: a, child: b }, Self::LayoutId { id: c, child: d }) => {
                a == c && b == d
            }
            (
                Self::Affine {
                    controller: a,
                    child: b,
                },
                Self::Affine {
                    controller: c,
                    child: d,
                },
            ) => a == c && b == d,
            (
                Self::InlineScale {
                    font_size: a,
                    scaler: b,
                    child: c,
                },
                Self::InlineScale {
                    font_size: d,
                    scaler: e,
                    child: f,
                },
            ) => a == d && b == e && c == f,
            (
                Self::Scale {
                    controller: a,
                    origin: b,
                    filter_quality: q,
                    child: c,
                },
                Self::Scale {
                    controller: d,
                    origin: e,
                    filter_quality: r,
                    child: f,
                },
            ) => a == d && b == e && c == f && q == r,
            (
                Self::Rotation {
                    controller: a,
                    origin: b,
                    alignment: c,
                    child: d,
                    filter_quality: q,
                    ..
                },
                Self::Rotation {
                    controller: e,
                    origin: f,
                    alignment: g,
                    child: h,
                    filter_quality: r,
                    ..
                },
            ) => a == e && b == f && c == g && d == h && q == r,
            (
                Self::FittedBox {
                    fit: a,
                    alignment: b,
                    child: c,
                    clip_behavior: g,
                },
                Self::FittedBox {
                    fit: d,
                    alignment: e,
                    child: f,
                    clip_behavior: h,
                },
            ) => a == d && b == e && c == f && g == h,
            (
                Self::Opacity {
                    alpha: a,
                    controller: b,
                    child: c,
                },
                Self::Opacity {
                    alpha: d,
                    controller: e,
                    child: f,
                },
            ) => a == d && b == e && c == f,
            (
                Self::Blur {
                    sigma_x: a,
                    sigma_y: b,
                    controller: c,
                    profile: mask,
                    tile_mode: t,
                    sample_bounds: r,
                    enabled: active,
                    child: d,
                },
                Self::Blur {
                    sigma_x: e,
                    sigma_y: f,
                    controller: g,
                    profile: next_mask,
                    tile_mode: next_t,
                    sample_bounds: next_r,
                    enabled: next_active,
                    child: h,
                },
            ) => {
                a == e
                    && b == f
                    && c == g
                    && mask == next_mask
                    && t == next_t
                    && r == next_r
                    && active == next_active
                    && d == h
            }
            (
                Self::ViewportStretch {
                    axis,
                    strength,
                    child,
                },
                Self::ViewportStretch {
                    axis: next_axis,
                    strength: next_strength,
                    child: next_child,
                },
            ) => axis == next_axis && strength == next_strength && child == next_child,
            (
                Self::DropShadow {
                    offset: a,
                    sigma_x: b,
                    sigma_y: c,
                    color: d,
                    controller: e,
                    child: f,
                    shadow_only: a_only,
                },
                Self::DropShadow {
                    offset: g,
                    sigma_x: h,
                    sigma_y: i,
                    color: j,
                    controller: k,
                    child: l,
                    shadow_only: b_only,
                },
            ) => a == g && b == h && c == i && d == j && e == k && f == l && a_only == b_only,
            (
                Self::ImageFilterChain {
                    stages: before,
                    enabled: was_enabled,
                    child: old_child,
                },
                Self::ImageFilterChain {
                    stages: after,
                    enabled,
                    child,
                },
            ) => before == after && was_enabled == enabled && old_child == child,
            (
                Self::ColorFiltered {
                    filter: a,
                    controller: b,
                    child: c,
                    source_bounded: bounded_a,
                },
                Self::ColorFiltered {
                    filter: d,
                    controller: e,
                    child: f,
                    source_bounded: bounded_b,
                },
            ) => a == d && b == e && c == f && bounded_a == bounded_b,
            (Self::Blend { mode: a, child: b }, Self::Blend { mode: c, child: d }) => {
                a == c && b == d
            }
            (
                Self::ShaderMask {
                    shader: a,
                    blend_mode: b,
                    child: c,
                },
                Self::ShaderMask {
                    shader: d,
                    blend_mode: e,
                    child: f,
                },
            ) => a == d && b == e && c == f,
            (
                Self::BackdropFilter {
                    blur: a,
                    blend_mode: b,
                    enabled: c,
                    matrix: m,
                    filter_config: p,
                    backdrop_key: k,
                    grouped: grouped_a,
                    child: d,
                },
                Self::BackdropFilter {
                    blur: e,
                    blend_mode: f,
                    enabled: g,
                    matrix: n,
                    filter_config: q,
                    backdrop_key: l,
                    grouped: grouped_b,
                    child: h,
                },
            ) => {
                a == e
                    && b == f
                    && c == g
                    && m == n
                    && p == q
                    && k == l
                    && grouped_a == grouped_b
                    && d == h
            }
            (
                Self::AnnotatedRegion {
                    annotation: a,
                    sized: b,
                    child: c,
                },
                Self::AnnotatedRegion {
                    annotation: d,
                    sized: e,
                    child: f,
                },
            ) => a == d && b == e && c == f,
            (
                Self::CompositedTransformTarget { link: a, child: b },
                Self::CompositedTransformTarget { link: c, child: d },
            ) => a == c && b == d,
            (
                Self::CompositedTransformFollower {
                    link: a,
                    show_when_unlinked: b,
                    offset: c,
                    target_anchor: d,
                    follower_anchor: e,
                    child: f,
                },
                Self::CompositedTransformFollower {
                    link: g,
                    show_when_unlinked: h,
                    offset: i,
                    target_anchor: j,
                    follower_anchor: k,
                    child: l,
                },
            ) => a == g && b == h && c == i && d == j && e == k && f == l,
            (
                Self::Align {
                    alignment: a,
                    width_factor: b,
                    height_factor: c,
                    is_center: center_a,
                    child: d,
                },
                Self::Align {
                    alignment: e,
                    width_factor: f,
                    height_factor: g,
                    is_center: center_b,
                    child: h,
                },
            ) => a == e && b == f && c == g && d == h && center_a == center_b,
            (
                Self::Flex {
                    axis: a,
                    fixed_axis: fixed_a,
                    main_axis_alignment: b,
                    main_axis_size: c,
                    cross_axis_alignment: d,
                    text_direction: e,
                    text_baseline: s,
                    vertical_direction: f,
                    spacing: g,
                    clip_behavior: q,
                    children: h,
                },
                Self::Flex {
                    axis: i,
                    fixed_axis: fixed_b,
                    main_axis_alignment: j,
                    main_axis_size: k,
                    cross_axis_alignment: l,
                    text_direction: m,
                    text_baseline: t,
                    vertical_direction: n,
                    spacing: o,
                    clip_behavior: r,
                    children: p,
                },
            ) => {
                a == i
                    && b == j
                    && c == k
                    && d == l
                    && e == m
                    && f == n
                    && g == o
                    && h == p
                    && q == r
                    && s == t
                    && fixed_a == fixed_b
            }
            (
                Self::Flexible {
                    flex: a,
                    fit: b,
                    is_expanded: expanded_a,
                    child: c,
                },
                Self::Flexible {
                    flex: d,
                    fit: e,
                    is_expanded: expanded_b,
                    child: f,
                },
            ) => a == d && b == e && c == f && expanded_a == expanded_b,

            (
                Self::Stack {
                    alignment: a,
                    text_direction: first_direction,
                    fit: b,
                    clip_behavior: c,
                    children: d,
                },
                Self::Stack {
                    alignment: e,
                    text_direction: second_direction,
                    fit: f,
                    clip_behavior: g,
                    children: h,
                },
            ) => first_direction == second_direction && a == e && b == f && c == g && d == h,
            (
                Self::Positioned {
                    left: a,
                    top: b,
                    right: c,
                    bottom: d,
                    width: e,
                    height: f,
                    child: g,
                },
                Self::Positioned {
                    left: h,
                    top: i,
                    right: j,
                    bottom: k,
                    width: l,
                    height: m,
                    child: n,
                },
            ) => a == h && b == i && c == j && d == k && e == l && f == m && g == n,
            (
                Self::IndexedStack {
                    alignment: a,
                    text_direction: first_direction,
                    index: b,
                    fit: c,
                    clip_behavior: d,
                    children: e,
                },
                Self::IndexedStack {
                    alignment: f,
                    text_direction: second_direction,
                    index: g,
                    fit: h,
                    clip_behavior: i,
                    children: j,
                },
            ) => {
                first_direction == second_direction
                    && a == f
                    && b == g
                    && c == h
                    && d == i
                    && e == j
            }
            (
                Self::ClipRect {
                    clip_behavior: a,
                    clipper: x,
                    child: b,
                },
                Self::ClipRect {
                    clip_behavior: c,
                    clipper: y,
                    child: d,
                },
            ) => a == c && x == y && b == d,
            (
                Self::ClipRRect {
                    radius: a,
                    directional_radius: i,
                    clip_behavior: b,
                    clipper: g,
                    child: c,
                },
                Self::ClipRRect {
                    radius: d,
                    directional_radius: j,
                    clip_behavior: e,
                    clipper: h,
                    child: f,
                },
            ) => a == d && i == j && b == e && g == h && c == f,
            (
                Self::ClipOval {
                    clip_behavior: a,
                    clipper: x,
                    child: b,
                },
                Self::ClipOval {
                    clip_behavior: c,
                    clipper: y,
                    child: d,
                },
            ) => a == c && x == y && b == d,
            (
                Self::ClipPath {
                    path: a,
                    clip_behavior: b,
                    clipper: g,
                    child: c,
                },
                Self::ClipPath {
                    path: d,
                    clip_behavior: e,
                    clipper: h,
                    child: f,
                },
            ) => a == d && b == e && g == h && c == f,
            (
                Self::LayoutBuilder {
                    builder: a,
                    rebuild_when: rebuild_a,
                    environment: c,
                    environment_boundary: g,
                    revision: e,
                    constraint_dependent: i,
                    retained: k,
                    static_child: _,
                    direction_requirement: m,
                    preview_layout: policy_a,
                    ..
                },
                Self::LayoutBuilder {
                    builder: b,
                    rebuild_when: rebuild_b,
                    environment: d,
                    environment_boundary: h,
                    revision: f,
                    constraint_dependent: j,
                    retained: l,
                    static_child: _,
                    direction_requirement: n,
                    preview_layout: policy_b,
                    ..
                },
            ) => {
                // Equal inputs of a `Keep` stand for an equal child, whatever
                // allocation its builder is in.
                let kept = matches!(
                    rebuild_a.as_deref(),
                    Some(crate::tree::RebuildWhen::InputsChange(_))
                );
                (kept || Rc::ptr_eq(a, b))
                    && rebuild_a == rebuild_b
                    && match (c, d) {
                        (Some(x), Some(y)) => Rc::ptr_eq(&x.value, &y.value),
                        (None, None) => true,
                        _ => false,
                    }
                    && same_rc(e, f)
                    && g == h
                    && i == j
                    && same_rc(k, l)
                    && m == n
                    && policy_a == policy_b
            }
            (
                Self::Visibility {
                    hidden: policy_a,
                    visible: a,
                    reported_visible: report_a,
                    inherited_ticker: ticker_a,
                    sliver_topology: topology_a,
                    child: b,
                },
                Self::Visibility {
                    hidden: policy_b,
                    visible: c,
                    reported_visible: report_b,
                    inherited_ticker: ticker_b,
                    sliver_topology: topology_b,
                    child: d,
                },
            ) => {
                a == c
                    && b == d
                    && policy_a == policy_b
                    && report_a == report_b
                    && ticker_a == ticker_b
                    && topology_a == topology_b
            }
            (
                Self::AspectRatio { ratio: a, child: b },
                Self::AspectRatio { ratio: c, child: d },
            ) => a == c && b == d,
            (
                Self::SizeObserver {
                    observer: a,
                    child: b,
                },
                Self::SizeObserver {
                    observer: c,
                    child: d,
                },
            ) => a == c && b == d,
            (
                Self::NotificationListener {
                    callback: a,
                    child: b,
                },
                Self::NotificationListener {
                    callback: c,
                    child: d,
                },
            ) => same_rc(a, c) && b == d,
            _ => false,
        }
    }
}

fn gesture_callbacks_eq(left: &GestureCallbacks, right: &GestureCallbacks) -> bool {
    same_rc(&left.on_tap, &right.on_tap)
        && same_rc(&left.on_any_tap, &right.on_any_tap)
        && same_rc(&left.on_tap_down, &right.on_tap_down)
        && same_rc(&left.on_tap_up, &right.on_tap_up)
        && same_rc(&left.on_tap_cancel, &right.on_tap_cancel)
        && same_rc(&left.on_double_tap, &right.on_double_tap)
        && same_rc(&left.on_double_tap_down, &right.on_double_tap_down)
        && same_rc(&left.on_double_tap_cancel, &right.on_double_tap_cancel)
        && same_rc(&left.on_long_press, &right.on_long_press)
        && same_rc(&left.on_long_press_start, &right.on_long_press_start)
        && same_rc(
            &left.on_long_press_move_update,
            &right.on_long_press_move_update,
        )
        && same_rc(&left.on_long_press_up, &right.on_long_press_up)
        && same_rc(&left.on_long_press_end, &right.on_long_press_end)
        && same_rc(&left.on_pan_down, &right.on_pan_down)
        && same_rc(&left.on_pan_start, &right.on_pan_start)
        && same_rc(&left.on_pan_update, &right.on_pan_update)
        && same_rc(&left.on_pan_end, &right.on_pan_end)
        && same_rc(&left.on_pan_cancel, &right.on_pan_cancel)
        && same_rc(
            &left.on_horizontal_drag_down,
            &right.on_horizontal_drag_down,
        )
        && same_rc(
            &left.on_horizontal_drag_start,
            &right.on_horizontal_drag_start,
        )
        && same_rc(
            &left.on_horizontal_drag_update,
            &right.on_horizontal_drag_update,
        )
        && same_rc(&left.on_horizontal_drag_end, &right.on_horizontal_drag_end)
        && same_rc(
            &left.on_horizontal_drag_cancel,
            &right.on_horizontal_drag_cancel,
        )
        && same_rc(&left.on_vertical_drag_down, &right.on_vertical_drag_down)
        && same_rc(&left.on_vertical_drag_start, &right.on_vertical_drag_start)
        && same_rc(
            &left.on_vertical_drag_update,
            &right.on_vertical_drag_update,
        )
        && same_rc(&left.on_vertical_drag_end, &right.on_vertical_drag_end)
        && same_rc(
            &left.on_vertical_drag_cancel,
            &right.on_vertical_drag_cancel,
        )
        && same_rc(&left.on_scale_start, &right.on_scale_start)
        && same_rc(&left.on_scale_update, &right.on_scale_update)
        && same_rc(&left.on_scale_end, &right.on_scale_end)
        && same_rc(&left.on_trackpad_gesture, &right.on_trackpad_gesture)
        && same_rc(&left.on_cancel, &right.on_cancel)
        && same_rc(&left.on_key, &right.on_key)
        && same_rc(&left.on_raw_key_observer, &right.on_raw_key_observer)
        && same_rc(&left.on_key_down, &right.on_key_down)
        && same_rc(&left.on_focus_key_event, &right.on_focus_key_event)
        && same_rc(&left.on_focus_raw_key, &right.on_focus_raw_key)
        && left.focus_key_handler_owner == right.focus_key_handler_owner
        && left.focus_node_widget_properties == right.focus_node_widget_properties
        && left.focus_scope_directional_edge == right.focus_scope_directional_edge
        && left.focus_parent_node == right.focus_parent_node
        && same_rc(&left.on_key_repeat, &right.on_key_repeat)
        && same_rc(&left.on_key_up, &right.on_key_up)
        && same_rc(&left.on_shortcut, &right.on_shortcut)
        && same_rc(
            &left.on_shortcut_with_lock_modes,
            &right.on_shortcut_with_lock_modes,
        )
        && same_rc(
            &left.on_shortcut_with_keyboard_state,
            &right.on_shortcut_with_keyboard_state,
        )
        && left.application_shortcut_registrar == right.application_shortcut_registrar
        && same_rc(&left.shortcut_scope, &right.shortcut_scope)
        && same_rc(&left.action_scope, &right.action_scope)
        && same_rc(&left.mount_action_listener, &right.mount_action_listener)
        && same_rc(&left.action_listener, &right.action_listener)
        && same_rc(
            &left.action_invocation_listener,
            &right.action_invocation_listener,
        )
        && left.owned_focus_permission == right.owned_focus_permission
        && left.focus_debug_label == right.focus_debug_label
        && (left.owned_focus_permission.is_some() || left.focus_node == right.focus_node)
        && same_rc(&left.on_focus_change, &right.on_focus_change)
        && same_rc(&left.focus_behavior, &right.focus_behavior)
        && left.autofocus == right.autofocus
        && left.include_semantics == right.include_semantics
        && left.annotates_focus == right.annotates_focus
        && left.mouse_cursor == right.mouse_cursor
        && left.drag_start_behavior == right.drag_start_behavior
        && left.trackpad_scroll_causes_scale == right.trackpad_scroll_causes_scale
        && left.trackpad_scroll_to_scale_factor == right.trackpad_scroll_to_scale_factor
        && left.only_accept_drag_on_threshold == right.only_accept_drag_on_threshold
        && left.supported_devices == right.supported_devices
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum WidgetType {
    AutofillGroup,
    CustomSingleChildLayout,
    CustomMultiChildLayout,
    SlottedRenderObjectWidget,
    RenderObjectWidget,
    Flow,
    LayoutId,
    Box,
    Shape,
    CustomPaint,
    Colored,
    Decorated,
    Banner,
    Image,
    Button,
    Text,
    RichText,
    SelectableText,
    SelectionArea,
    SelectionContainer,
    SelectionListener,
    IndexedSemantics,
    SemanticsDebugger,
    TextField,
    Padding,
    Constrained,
    SizedBox,
    Limited,
    Placeholder,
    Overflow,
    SizedOverflow,
    Unconstrained,
    IntrinsicWidth,
    IntrinsicHeight,
    MaxIntrinsicSize,
    IgnoreBaseline,
    SemanticAnnotation,
    TableCell,
    SemanticBlocker,
    RotatedBox,
    Fractional,
    Baseline,
    RepaintBoundary,
    AnimationTicker,
    Gesture,
    Listener,
    MetaData,
    RawGestureDetector,
    MouseRegion,
    TapRegion,
    TapRegionSurface,
    TextFieldTapRegion,
    WindowDragRegion,
    WindowResizeRegion,
    Draggable,
    DragTarget,
    IgnorePointer,
    AbsorbPointer,
    Align,
    Center,
    Flex,
    Row,
    Column,
    Flexible,
    Expanded,
    Wrap,
    ListBody,
    OverflowBar,
    Table,
    Stack,
    Positioned,
    IndexedStack,
    ClipRect,
    ClipRRect,
    ClipOval,
    ClipPath,
    LayoutBuilder,
    StatefulBuilder,
    Title,
    Visibility,
    SliverVisibilitySized,
    SliverVisibilityOffstage,
    SliverVisibilityTickerOffstage,
    AspectRatio,
    SizeObserver,
    Scroll,
    RawScrollbar,
    ListWheelScrollView,
    ListWheelViewport,
    DraggableScrollableSheet,
    DraggableScrollableActuator,
    TwoDimensionalScrollView,
    TwoDimensionalViewport,
    PersistentHeader,
    NotificationListener,
    SliverViewport,
    Translate,
    Transform,
    InlineScale,
    Scale,
    Affine,
    Rotation,
    FittedBox,
    Opacity,
    Blur,
    ViewportStretch,
    DropShadow,
    ColorFiltered,
    Blend,
    ShaderMask,
    BackdropFilter,
    AnnotatedRegion,
    CompositedTransformTarget,
    CompositedTransformFollower,
}
impl WidgetType {
    pub(crate) const fn name(self) -> &'static str {
        match self {
            Self::AutofillGroup => "AutofillGroup",
            Self::Box => "Box",
            Self::Shape => "Shape",
            Self::CustomPaint => "CustomPaint",
            Self::Colored => "ColoredBox",
            Self::Decorated => "DecoratedBox",
            Self::Banner => "Banner",
            Self::Image => "Image",
            Self::Button => "Button",
            Self::Text => "Text",
            Self::RichText => "RichText",
            Self::SelectableText => "SelectableText",
            Self::SelectionArea => "SelectionArea",
            Self::SelectionContainer => "SelectionContainer",
            Self::SelectionListener => "SelectionListener",
            Self::IndexedSemantics => "IndexedSemantics",
            Self::SemanticsDebugger => "SemanticsDebugger",
            Self::TextField => "TextField",
            Self::Padding => "Padding",
            Self::Constrained => "ConstrainedBox",
            Self::SizedBox => "SizedBox",
            Self::Limited => "LimitedBox",
            Self::Placeholder => "Placeholder",
            Self::Overflow => "OverflowBox",
            Self::SizedOverflow => "SizedOverflowBox",
            Self::Unconstrained => "UnconstrainedBox",
            Self::IntrinsicWidth => "IntrinsicWidth",
            Self::IntrinsicHeight => "IntrinsicHeight",
            Self::MaxIntrinsicSize => "MaxIntrinsicSize",
            Self::IgnoreBaseline => "IgnoreBaseline",
            Self::SemanticAnnotation => "Semantics",
            Self::TableCell => "TableCell",
            Self::SemanticBlocker => "BlockSemantics",
            Self::RotatedBox => "RotatedBox",
            Self::Fractional => "FractionallySizedBox",
            Self::Baseline => "Baseline",
            Self::RepaintBoundary => "RepaintBoundary",
            Self::AnimationTicker => "AnimationTicker",
            Self::Gesture => "GestureDetector",
            Self::Listener => "Listener",
            Self::MetaData => "MetaData",
            Self::RawGestureDetector => "RawGestureDetector",
            Self::MouseRegion => "MouseRegion",
            Self::TapRegion => "TapRegion",
            Self::TapRegionSurface => "TapRegionSurface",
            Self::TextFieldTapRegion => "TextFieldTapRegion",
            Self::WindowDragRegion => "WindowDragRegion",
            Self::WindowResizeRegion => "WindowResizeRegion",
            Self::Draggable => "Draggable",
            Self::DragTarget => "DragTarget",
            Self::IgnorePointer => "IgnorePointer",
            Self::AbsorbPointer => "AbsorbPointer",
            Self::Align => "Align",
            Self::Center => "Center",
            Self::Flex => "Flex",
            Self::Row => "Row",
            Self::Column => "Column",
            Self::Flexible => "Flexible",
            Self::Expanded => "Expanded",
            Self::Wrap => "Wrap",
            Self::ListBody => "ListBody",
            Self::OverflowBar => "OverflowBar",
            Self::Table => "Table",
            Self::Stack => "Stack",
            Self::CustomSingleChildLayout => "CustomSingleChildLayout",
            Self::CustomMultiChildLayout => "CustomMultiChildLayout",
            Self::Flow => "Flow",
            Self::SlottedRenderObjectWidget => "SlottedRenderObjectWidget",
            Self::RenderObjectWidget => "RenderObjectWidget",
            Self::LayoutId => "LayoutId",
            Self::Positioned => "Positioned",
            Self::IndexedStack => "IndexedStack",
            Self::ClipRect => "ClipRect",
            Self::ClipRRect => "ClipRRect",
            Self::ClipOval => "ClipOval",
            Self::ClipPath => "ClipPath",
            Self::LayoutBuilder => "LayoutBuilder",
            Self::StatefulBuilder => "StatefulBuilder",
            Self::Title => "Title",
            Self::Visibility
            | Self::SliverVisibilitySized
            | Self::SliverVisibilityOffstage
            | Self::SliverVisibilityTickerOffstage => "Visibility",
            Self::AspectRatio => "AspectRatio",
            Self::SizeObserver => "SizeObserver",
            Self::Scroll => "ScrollView",
            Self::RawScrollbar => "RawScrollbar",
            Self::ListWheelScrollView => "ListWheelScrollView",
            Self::ListWheelViewport => "ListWheelViewport",
            Self::DraggableScrollableSheet => "DraggableScrollableSheet",
            Self::DraggableScrollableActuator => "DraggableScrollableActuator",
            Self::TwoDimensionalScrollView => "TwoDimensionalScrollView",
            Self::TwoDimensionalViewport => "TwoDimensionalViewport",
            Self::PersistentHeader => "PersistentHeader",
            Self::NotificationListener => "NotificationListener",
            Self::SliverViewport => "SliverViewport",
            Self::Translate => "Translate",
            Self::Transform => "Transform",
            Self::InlineScale => "InlineScale",
            Self::Scale => "ScaleTransition",
            Self::Affine => "MotionTransform",
            Self::Rotation => "RotationTransition",
            Self::FittedBox => "FittedBox",
            Self::Opacity => "Opacity",
            Self::Blur => "ImageFiltered",
            Self::ViewportStretch => "StretchEffect",
            Self::DropShadow => "DropShadow",
            Self::ColorFiltered => "ColorFiltered",
            Self::Blend => "Blend",
            Self::ShaderMask => "ShaderMask",
            Self::BackdropFilter => "BackdropFilter",
            Self::AnnotatedRegion => "AnnotatedRegion",
            Self::CompositedTransformTarget => "CompositedTransformTarget",
            Self::CompositedTransformFollower => "CompositedTransformFollower",
        }
    }
}

/// Coarse lowering family used to route a declarative descriptor to one
/// focused lowering module. This classification is structural metadata: it is
/// defined alongside child topology and widget type so adding a built-in
/// widget has one authoritative classification point.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum LoweringFamily {
    Visual,
    Layout,
    Scrolling,
    Effects,
}

/// Declarative child topology. Dynamic children are materialized by retained
/// protocols (layout builders, slivers and advanced viewports) rather than
/// appearing as ordinary descriptor children.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ChildShape {
    None,
    Optional,
    Single,
    Many,
    Dynamic,
}

/// Allocation-free borrowed view of the ordinary declarative child edges of a
/// widget descriptor.
#[derive(Clone, Copy)]
pub(crate) enum WidgetChildren<'a> {
    None,
    Optional(Option<&'a Widget>),
    Single(&'a Widget),
    Pair(&'a Widget, &'a Widget),
    Many(&'a [Widget]),
    ManyWithTail(&'a [Widget], &'a Widget),
    Dynamic,
}

impl WidgetChildren<'_> {
    pub(crate) fn shape(&self) -> ChildShape {
        match self {
            Self::None => ChildShape::None,
            Self::Optional(_) => ChildShape::Optional,
            Self::Single(_) => ChildShape::Single,
            Self::Pair(..) | Self::Many(_) | Self::ManyWithTail(..) => ChildShape::Many,
            Self::Dynamic => ChildShape::Dynamic,
        }
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.len() == 0
    }

    pub(crate) fn len(&self) -> usize {
        match self {
            Self::None | Self::Dynamic => 0,
            Self::Optional(child) => usize::from(child.is_some()),
            Self::Single(_) => 1,
            Self::Pair(..) => 2,
            Self::Many(children) => children.len(),
            Self::ManyWithTail(children, _) => children.len() + 1,
        }
    }
}

#[derive(Clone)]
pub(crate) enum WidgetChildrenIter<'a> {
    None,
    One(Option<&'a Widget>),
    Pair(Option<&'a Widget>, Option<&'a Widget>),
    Many(std::slice::Iter<'a, Widget>),
    ManyWithTail(std::slice::Iter<'a, Widget>, Option<&'a Widget>),
}

impl<'a> Iterator for WidgetChildrenIter<'a> {
    type Item = &'a Widget;

    fn next(&mut self) -> Option<Self::Item> {
        match self {
            Self::None => None,
            Self::One(child) => child.take(),
            Self::Pair(first, second) => first.take().or_else(|| second.take()),
            Self::Many(children) => children.next(),
            Self::ManyWithTail(children, tail) => children.next().or_else(|| tail.take()),
        }
    }

    fn size_hint(&self) -> (usize, Option<usize>) {
        let len = match self {
            Self::None => 0,
            Self::One(child) => usize::from(child.is_some()),
            Self::Pair(first, second) => {
                usize::from(first.is_some()) + usize::from(second.is_some())
            }
            Self::Many(children) => children.len(),
            Self::ManyWithTail(children, tail) => children.len() + usize::from(tail.is_some()),
        };
        (len, Some(len))
    }
}

impl DoubleEndedIterator for WidgetChildrenIter<'_> {
    fn next_back(&mut self) -> Option<Self::Item> {
        match self {
            Self::None => None,
            Self::One(child) => child.take(),
            Self::Pair(first, second) => second.take().or_else(|| first.take()),
            Self::Many(children) => children.next_back(),
            Self::ManyWithTail(children, tail) => tail.take().or_else(|| children.next_back()),
        }
    }
}

impl ExactSizeIterator for WidgetChildrenIter<'_> {}

impl<'a> IntoIterator for WidgetChildren<'a> {
    type Item = &'a Widget;
    type IntoIter = WidgetChildrenIter<'a>;

    fn into_iter(self) -> Self::IntoIter {
        match self {
            Self::None | Self::Dynamic => WidgetChildrenIter::None,
            Self::Optional(child) => WidgetChildrenIter::One(child),
            Self::Single(child) => WidgetChildrenIter::One(Some(child)),
            Self::Pair(first, second) => WidgetChildrenIter::Pair(Some(first), Some(second)),
            Self::Many(children) => WidgetChildrenIter::Many(children.iter()),
            Self::ManyWithTail(children, tail) => {
                WidgetChildrenIter::ManyWithTail(children.iter(), Some(tail))
            }
        }
    }
}

pub(crate) struct WidgetStructure<'a> {
    pub(crate) widget_type: WidgetType,
    pub(crate) lowering_family: LoweringFamily,
    pub(crate) children: WidgetChildren<'a>,
}

impl WidgetKind {
    pub(crate) fn structure(&self) -> WidgetStructure<'_> {
        use ChildShape::{Dynamic, Many, None, Optional, Single};
        use LoweringFamily::{Effects, Layout, Scrolling, Visual};
        use WidgetChildren::{
            Dynamic as DynamicChildren, Many as ManyChildren, None as NoChildren,
        };

        let (widget_type, lowering_family, child_shape, children) = match self {
            WidgetKind::Box { .. } => (WidgetType::Box, Visual, None, NoChildren),
            WidgetKind::Shape { .. } => (WidgetType::Shape, Visual, None, NoChildren),
            WidgetKind::CustomPaint { children, .. } => (
                WidgetType::CustomPaint,
                Visual,
                Many,
                ManyChildren(children),
            ),
            WidgetKind::Colored { child, .. } => (
                WidgetType::Colored,
                Visual,
                Optional,
                WidgetChildren::Optional(child.as_ref()),
            ),
            WidgetKind::Decorated {
                child, paint_child, ..
            } => {
                let children = match (child.as_ref(), paint_child.as_ref()) {
                    (Some(child), Some(painter)) => WidgetChildren::Pair(child, painter),
                    (child, painter) => WidgetChildren::Optional(child.or(painter)),
                };
                (WidgetType::Decorated, Visual, children.shape(), children)
            }
            WidgetKind::Banner { child, .. } => (
                WidgetType::Banner,
                Visual,
                Optional,
                WidgetChildren::Optional(child.as_ref()),
            ),
            WidgetKind::Button(spec) => (
                WidgetType::Button,
                Visual,
                Optional,
                WidgetChildren::Optional(spec.child.as_ref()),
            ),
            WidgetKind::Text {
                inline,
                style_source,
                ..
            } => {
                // Text.rich uses Text's inherited descriptor. Raw RichText
                // still uses the same render path but owns a separate element.
                let widget_type = match style_source {
                    crate::tree::specs::TextStyleSource::Inherited => WidgetType::Text,
                    crate::tree::specs::TextStyleSource::Explicit => WidgetType::RichText,
                };
                match inline {
                    Some(inline) => (widget_type, Visual, Many, ManyChildren(&inline.1)),
                    Option::None => (widget_type, Visual, None, NoChildren),
                }
            }
            WidgetKind::SelectableText { .. } => {
                (WidgetType::SelectableText, Visual, None, NoChildren)
            }
            WidgetKind::SelectionArea { child, .. } => (
                WidgetType::SelectionArea,
                Visual,
                Single,
                WidgetChildren::Single(child),
            ),
            WidgetKind::SelectionContainer { child, .. } => (
                WidgetType::SelectionContainer,
                Visual,
                Single,
                WidgetChildren::Single(child),
            ),
            WidgetKind::SelectionListener { child, .. } => (
                WidgetType::SelectionListener,
                Visual,
                Single,
                WidgetChildren::Single(child),
            ),
            WidgetKind::IndexedSemantics { child, .. } => (
                WidgetType::IndexedSemantics,
                Visual,
                Single,
                WidgetChildren::Single(child),
            ),
            WidgetKind::SemanticsDebugger { child, .. } => (
                WidgetType::SemanticsDebugger,
                Visual,
                Single,
                WidgetChildren::Single(child),
            ),
            WidgetKind::Image { .. } => (WidgetType::Image, Visual, None, NoChildren),
            WidgetKind::TextField(spec) => match (&spec.inline, &spec.mounted_overlays) {
                (Some(inline), Some(overlays)) => (
                    WidgetType::TextField,
                    Visual,
                    Many,
                    WidgetChildren::ManyWithTail(&inline.1, &overlays.child),
                ),
                (Some(inline), Option::None) => {
                    (WidgetType::TextField, Visual, Many, ManyChildren(&inline.1))
                }
                (Option::None, Some(overlays)) => (
                    WidgetType::TextField,
                    Visual,
                    Single,
                    WidgetChildren::Single(&overlays.child),
                ),
                (Option::None, Option::None) => (WidgetType::TextField, Visual, None, NoChildren),
            },

            WidgetKind::Padding { child, .. } => (
                WidgetType::Padding,
                Layout,
                Optional,
                WidgetChildren::Optional(child.as_ref()),
            ),
            WidgetKind::Constrained {
                child,
                is_sized_box,
                ..
            } => (
                if *is_sized_box {
                    WidgetType::SizedBox
                } else {
                    WidgetType::Constrained
                },
                Layout,
                Optional,
                WidgetChildren::Optional(child.as_ref()),
            ),
            WidgetKind::Limited { child, .. } => (
                WidgetType::Limited,
                Layout,
                Optional,
                WidgetChildren::Optional(child.as_ref()),
            ),
            WidgetKind::Placeholder { child, .. } => (
                WidgetType::Placeholder,
                Layout,
                Optional,
                WidgetChildren::Optional(child.as_ref()),
            ),
            WidgetKind::Overflow { child, .. } => (
                WidgetType::Overflow,
                Layout,
                Optional,
                WidgetChildren::Optional(child.as_ref()),
            ),
            WidgetKind::SizedOverflow { child, .. } => (
                WidgetType::SizedOverflow,
                Layout,
                Optional,
                WidgetChildren::Optional(child.as_ref()),
            ),
            WidgetKind::Unconstrained { child, .. } => (
                WidgetType::Unconstrained,
                Layout,
                Optional,
                WidgetChildren::Optional(child.as_ref()),
            ),
            WidgetKind::ProxyLayout { mode, child } => {
                let widget_type = match mode {
                    ChildLayoutMode::IntrinsicWidth { .. } => WidgetType::IntrinsicWidth,
                    ChildLayoutMode::IntrinsicHeight => WidgetType::IntrinsicHeight,
                    ChildLayoutMode::MaxIntrinsicSize { .. } => WidgetType::MaxIntrinsicSize,
                    ChildLayoutMode::IgnoreBaseline => WidgetType::IgnoreBaseline,
                    ChildLayoutMode::SemanticAnnotation => WidgetType::SemanticAnnotation,
                    ChildLayoutMode::TableCell(_) => WidgetType::TableCell,
                    ChildLayoutMode::SemanticBlocker => WidgetType::SemanticBlocker,
                    ChildLayoutMode::QuarterTurns(_) => WidgetType::RotatedBox,
                };
                match (mode, child.as_ref()) {
                    (
                        ChildLayoutMode::IntrinsicWidth { .. } | ChildLayoutMode::IntrinsicHeight,
                        child,
                    ) => (
                        widget_type,
                        Layout,
                        Optional,
                        WidgetChildren::Optional(child),
                    ),
                    (_, Some(child)) => {
                        (widget_type, Layout, Single, WidgetChildren::Single(child))
                    }
                    (_, child) => (
                        widget_type,
                        Layout,
                        Optional,
                        WidgetChildren::Optional(child),
                    ),
                }
            }
            WidgetKind::Fractional { child, .. } => (
                WidgetType::Fractional,
                Layout,
                Optional,
                WidgetChildren::Optional(child.as_ref()),
            ),
            WidgetKind::Baseline { child, .. } => (
                WidgetType::Baseline,
                Layout,
                Single,
                WidgetChildren::Single(child),
            ),
            WidgetKind::RepaintBoundary { child, .. } => (
                WidgetType::RepaintBoundary,
                Layout,
                Single,
                WidgetChildren::Single(child),
            ),
            WidgetKind::AnimationTicker { child, .. } => (
                WidgetType::AnimationTicker,
                Layout,
                Single,
                WidgetChildren::Single(child),
            ),
            WidgetKind::Gesture { child, .. } => (
                WidgetType::Gesture,
                Layout,
                Single,
                WidgetChildren::Single(child),
            ),
            WidgetKind::RawInput { kind, child } => (
                kind.type_(),
                Layout,
                Optional,
                WidgetChildren::Optional(child.as_ref()),
            ),
            WidgetKind::Draggable { child, .. } => (
                WidgetType::Draggable,
                Layout,
                Single,
                WidgetChildren::Single(child),
            ),
            WidgetKind::DragTarget { child, .. } => (
                WidgetType::DragTarget,
                Layout,
                Single,
                WidgetChildren::Single(child),
            ),
            WidgetKind::IgnorePointer { child, .. } => (
                WidgetType::IgnorePointer,
                Layout,
                Single,
                WidgetChildren::Single(child),
            ),
            WidgetKind::AbsorbPointer { child, .. } => (
                WidgetType::AbsorbPointer,
                Layout,
                Single,
                WidgetChildren::Single(child),
            ),
            WidgetKind::Align {
                is_center, child, ..
            } => (
                if *is_center {
                    WidgetType::Center
                } else {
                    WidgetType::Align
                },
                Layout,
                Optional,
                WidgetChildren::Optional(child.as_ref()),
            ),
            WidgetKind::Flex {
                axis,
                fixed_axis,
                children,
                ..
            } => {
                // Flex can change direction without changing descriptor type.
                let widget_type = match (fixed_axis, axis) {
                    (true, Axis::Horizontal) => WidgetType::Row,
                    (true, Axis::Vertical) => WidgetType::Column,
                    (false, _) => WidgetType::Flex,
                };
                (widget_type, Layout, Many, ManyChildren(children))
            }
            WidgetKind::Flexible {
                child, is_expanded, ..
            } => (
                if *is_expanded {
                    WidgetType::Expanded
                } else {
                    WidgetType::Flexible
                },
                Layout,
                Single,
                WidgetChildren::Single(child),
            ),
            WidgetKind::ListBody { children, .. } => {
                (WidgetType::ListBody, Layout, Many, ManyChildren(children))
            }
            WidgetKind::OverflowBar { children, .. } => (
                WidgetType::OverflowBar,
                Layout,
                Many,
                ManyChildren(children),
            ),
            WidgetKind::Wrap { children, .. } => {
                (WidgetType::Wrap, Layout, Many, ManyChildren(children))
            }
            WidgetKind::Table { children, .. } => {
                (WidgetType::Table, Layout, Many, ManyChildren(children))
            }
            WidgetKind::Stack { children, .. } => {
                (WidgetType::Stack, Layout, Many, ManyChildren(children))
            }
            WidgetKind::CustomLayout { delegate, children } => {
                let widget_type = match delegate {
                    crate::custom_layout::CustomLayoutDelegate::Single(_) => {
                        WidgetType::CustomSingleChildLayout
                    }
                    crate::custom_layout::CustomLayoutDelegate::Multi(_) => {
                        WidgetType::CustomMultiChildLayout
                    }
                    crate::custom_layout::CustomLayoutDelegate::Flow(_) => WidgetType::Flow,
                    crate::custom_layout::CustomLayoutDelegate::Slotted(_) => {
                        WidgetType::SlottedRenderObjectWidget
                    }
                    crate::custom_layout::CustomLayoutDelegate::ChildSized(_) => {
                        WidgetType::CustomSingleChildLayout
                    }
                    crate::custom_layout::CustomLayoutDelegate::RenderBox(_) => {
                        WidgetType::RenderObjectWidget
                    }
                };
                (widget_type, Layout, Many, ManyChildren(children))
            }
            WidgetKind::LayoutId { child, .. } => (
                WidgetType::LayoutId,
                Layout,
                Single,
                WidgetChildren::Single(child),
            ),
            WidgetKind::Positioned { child, .. } => (
                WidgetType::Positioned,
                Layout,
                Single,
                WidgetChildren::Single(child),
            ),
            WidgetKind::IndexedStack { children, .. } => (
                WidgetType::IndexedStack,
                Layout,
                Many,
                ManyChildren(children),
            ),
            WidgetKind::ClipRect { child, .. } => (
                WidgetType::ClipRect,
                Layout,
                Optional,
                WidgetChildren::Optional(child.as_ref()),
            ),
            WidgetKind::ClipRRect { child, .. } => (
                WidgetType::ClipRRect,
                Layout,
                Optional,
                WidgetChildren::Optional(child.as_ref()),
            ),
            WidgetKind::ClipOval { child, .. } => (
                WidgetType::ClipOval,
                Layout,
                Single,
                WidgetChildren::Single(child),
            ),
            WidgetKind::ClipPath { child, .. } => (
                WidgetType::ClipPath,
                Layout,
                Optional,
                WidgetChildren::Optional(child.as_ref()),
            ),
            WidgetKind::LayoutBuilder { retained, .. } => {
                let kind = if retained.as_ref().is_some_and(|slot| {
                    slot.is_state::<crate::stateful_builder::StatefulBuilderState>()
                }) {
                    WidgetType::StatefulBuilder
                } else if retained
                    .as_ref()
                    .is_some_and(|slot| slot.is_state::<crate::app_shell::MountedTitle>())
                {
                    WidgetType::Title
                } else {
                    WidgetType::LayoutBuilder
                };
                (kind, Layout, Dynamic, DynamicChildren)
            }
            WidgetKind::Visibility {
                child,
                sliver_topology,
                ..
            } => {
                use crate::tree::VisibilityRetentionTopology;
                let kind = match sliver_topology {
                    Option::None => WidgetType::Visibility,
                    Some(VisibilityRetentionTopology::MaintainedSize) => {
                        WidgetType::SliverVisibilitySized
                    }
                    Some(VisibilityRetentionTopology::Offstage) => {
                        WidgetType::SliverVisibilityOffstage
                    }
                    Some(VisibilityRetentionTopology::OffstageWithTickerGate) => {
                        WidgetType::SliverVisibilityTickerOffstage
                    }
                };
                (kind, Layout, Single, WidgetChildren::Single(child))
            }
            WidgetKind::AspectRatio { child, .. } => (
                WidgetType::AspectRatio,
                Layout,
                Single,
                WidgetChildren::Single(child),
            ),
            WidgetKind::SizeObserver { child, .. } => (
                WidgetType::SizeObserver,
                Layout,
                Single,
                WidgetChildren::Single(child),
            ),

            WidgetKind::Scroll { child, .. } => (
                WidgetType::Scroll,
                Scrolling,
                Single,
                WidgetChildren::Single(child),
            ),
            WidgetKind::RawScrollbar { child, .. } => (
                WidgetType::RawScrollbar,
                Scrolling,
                Single,
                WidgetChildren::Single(child),
            ),
            WidgetKind::ListWheelScrollView { .. } => (
                WidgetType::ListWheelScrollView,
                Scrolling,
                Dynamic,
                DynamicChildren,
            ),
            WidgetKind::ListWheelViewport { .. } => (
                WidgetType::ListWheelViewport,
                Scrolling,
                Dynamic,
                DynamicChildren,
            ),
            WidgetKind::DraggableScrollableSheet { .. } => (
                WidgetType::DraggableScrollableSheet,
                Scrolling,
                Dynamic,
                DynamicChildren,
            ),
            WidgetKind::DraggableScrollableActuator { child, .. } => (
                WidgetType::DraggableScrollableActuator,
                Scrolling,
                Single,
                WidgetChildren::Single(child),
            ),
            WidgetKind::TwoDimensionalScrollView { .. } => (
                WidgetType::TwoDimensionalScrollView,
                Scrolling,
                Dynamic,
                DynamicChildren,
            ),
            WidgetKind::TwoDimensionalViewport { .. } => (
                WidgetType::TwoDimensionalViewport,
                Scrolling,
                Dynamic,
                DynamicChildren,
            ),
            WidgetKind::PersistentHeader { child, .. } => (
                WidgetType::PersistentHeader,
                Scrolling,
                Single,
                WidgetChildren::Single(child),
            ),
            WidgetKind::NotificationListener { child, .. } => (
                WidgetType::NotificationListener,
                Scrolling,
                Single,
                WidgetChildren::Single(child),
            ),
            WidgetKind::SliverViewport { .. } => (
                WidgetType::SliverViewport,
                Scrolling,
                Dynamic,
                DynamicChildren,
            ),

            WidgetKind::Translate { child, .. } => (
                WidgetType::Translate,
                Effects,
                Single,
                WidgetChildren::Single(child),
            ),
            WidgetKind::Transform { child, .. } => (
                WidgetType::Transform,
                Effects,
                Optional,
                WidgetChildren::Optional(child.as_ref()),
            ),
            WidgetKind::InlineScale { child, .. } => (
                WidgetType::InlineScale,
                Effects,
                Single,
                WidgetChildren::Single(child),
            ),
            WidgetKind::Scale { child, .. } => (
                WidgetType::Scale,
                Effects,
                Single,
                WidgetChildren::Single(child),
            ),
            WidgetKind::Affine { child, .. } => (
                WidgetType::Affine,
                Effects,
                Single,
                WidgetChildren::Single(child),
            ),
            WidgetKind::Rotation { child, .. } => (
                WidgetType::Rotation,
                Effects,
                Single,
                WidgetChildren::Single(child),
            ),
            WidgetKind::FittedBox { child, .. } => (
                WidgetType::FittedBox,
                Effects,
                Optional,
                WidgetChildren::Optional(child.as_ref()),
            ),
            WidgetKind::Opacity { child, .. } => (
                WidgetType::Opacity,
                Effects,
                Single,
                WidgetChildren::Single(child),
            ),
            WidgetKind::Blur { child, .. } | WidgetKind::ImageFilterChain { child, .. } => (
                WidgetType::Blur,
                Effects,
                Single,
                WidgetChildren::Single(child),
            ),
            WidgetKind::ViewportStretch { child, .. } => (
                WidgetType::ViewportStretch,
                Effects,
                Single,
                WidgetChildren::Single(child),
            ),
            WidgetKind::DropShadow { child, .. } => (
                WidgetType::DropShadow,
                Effects,
                Single,
                WidgetChildren::Single(child),
            ),
            WidgetKind::ColorFiltered { child, .. } => (
                WidgetType::ColorFiltered,
                Effects,
                Optional,
                WidgetChildren::Optional(child.as_ref()),
            ),
            WidgetKind::Blend { child, .. } => (
                WidgetType::Blend,
                Effects,
                Single,
                WidgetChildren::Single(child),
            ),
            WidgetKind::ShaderMask { child, .. } => (
                WidgetType::ShaderMask,
                Effects,
                Optional,
                WidgetChildren::Optional(child.as_ref()),
            ),
            WidgetKind::BackdropFilter { child, .. } => (
                WidgetType::BackdropFilter,
                Effects,
                Optional,
                WidgetChildren::Optional(child.as_ref()),
            ),
            WidgetKind::AnnotatedRegion { child, .. } => (
                WidgetType::AnnotatedRegion,
                Effects,
                Single,
                WidgetChildren::Single(child),
            ),
            WidgetKind::CompositedTransformTarget { child, .. } => (
                WidgetType::CompositedTransformTarget,
                Effects,
                Single,
                WidgetChildren::Single(child),
            ),
            WidgetKind::CompositedTransformFollower { child, .. } => (
                WidgetType::CompositedTransformFollower,
                Effects,
                Single,
                WidgetChildren::Single(child),
            ),
        };

        debug_assert_eq!(children.shape(), child_shape);
        WidgetStructure {
            widget_type,
            lowering_family,
            children,
        }
    }
}
