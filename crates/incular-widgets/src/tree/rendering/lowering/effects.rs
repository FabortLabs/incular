use super::super::super::*;
use super::super::environment_text_scaler;

pub(super) fn lower_effects(widget: &Widget, context: &DependencyContext) -> RenderKind {
    match widget.kind() {
        WidgetKind::Translate { controller, .. } => RenderKind::Translate {
            controller: controller.clone(),
        },
        WidgetKind::Transform {
            transform,
            source_matrix,
            origin,
            alignment,
            fraction,
            transform_hit_tests,
            slot,
            filter_quality,
            ..
        } => RenderKind::Transform {
            transform: transform.resolve(),
            projection: source_matrix
                .as_ref()
                .filter(|matrix| crate::tree::has_planar_perspective(matrix))
                .cloned(),
            // RenderTransform skips unfiltered paint on a fully singular
            // source matrix. Pointer hits invert just its XY projection.
            collapse_source_paint: filter_quality.is_none()
                && source_matrix
                    .as_ref()
                    .is_some_and(|matrix| matrix.inverse().is_none()),
            origin: *origin,
            alignment: *alignment,
            fraction: *fraction,
            transform_hit_tests: *transform_hit_tests,
            slot: slot.clone(),
            filter_quality: *filter_quality,
        },
        WidgetKind::InlineScale {
            font_size, scaler, ..
        } => {
            let scaler = scaler.unwrap_or_else(|| environment_text_scaler(context));
            let font_size = font_size
                .or_else(|| context.depend_shared::<TextStyle>().map(|style| style.size))
                .unwrap_or_else(|| TextStyle::default().size);
            let scale = if font_size > 0. {
                scaler.scale(font_size) / font_size
            } else {
                0.
            };
            RenderKind::InlineScale { scale }
        }
        WidgetKind::Affine { controller, .. } => RenderKind::Affine {
            controller: controller.clone(),
        },
        WidgetKind::Scale {
            controller,
            origin,
            filter_quality,
            ..
        } => RenderKind::Scale {
            controller: controller.clone(),
            origin: *origin,
            filter_quality: *filter_quality,
        },
        WidgetKind::Rotation {
            controller,
            origin,
            alignment,
            filter_quality,
            ..
        } => RenderKind::Rotation {
            controller: controller.clone(),
            origin: *origin,
            alignment: *alignment,
            filter_quality: *filter_quality,
        },
        WidgetKind::FittedBox {
            fit,
            alignment,
            clip_behavior,
            ..
        } => RenderKind::FittedBox {
            fit: *fit,
            alignment: match alignment {
                crate::AlignmentGeometry::Physical(value) => *value,
                value => value.resolve(
                    context
                        .depend::<TextDirection>()
                        .unwrap_or(TextDirection::Ltr),
                ),
            },
            clip_behavior: *clip_behavior,
        },
        WidgetKind::Opacity {
            alpha, controller, ..
        } => RenderKind::Opacity {
            alpha: alpha.resolve(),
            controller: controller.clone(),
        },
        WidgetKind::Blur {
            sigma_x,
            sigma_y,
            controller,
            profile,
            tile_mode,
            sample_bounds,
            ..
        } => RenderKind::Blur {
            sigma_x: *sigma_x,
            sigma_y: *sigma_y,
            controller: controller.clone(),
            profile: *profile,
            tile_mode: *tile_mode,
            sample_bounds: *sample_bounds,
        },
        WidgetKind::ViewportStretch { axis, strength, .. } => RenderKind::ViewportStretch {
            axis: *axis,
            strength: *strength,
        },
        WidgetKind::DropShadow {
            offset,
            sigma_x,
            sigma_y,
            color,
            shadow_only,
            controller,
            ..
        } => RenderKind::DropShadow {
            offset: *offset,
            sigma_x: *sigma_x,
            sigma_y: *sigma_y,
            color: *color,
            shadow_only: *shadow_only,
            controller: controller.clone(),
        },
        WidgetKind::ImageFilterChain {
            stages, enabled, ..
        } => RenderKind::ImageFilterChain {
            stages: stages.clone(),
            enabled: *enabled,
        },
        WidgetKind::ColorFiltered {
            filter,
            controller,
            source_bounded,
            ..
        } => RenderKind::ColorFiltered {
            filter: filter.clone(),
            source_bounded: *source_bounded,
            controller: controller.clone(),
        },
        WidgetKind::Blend { mode, .. } => RenderKind::Blend { mode: *mode },
        WidgetKind::ShaderMask {
            shader,
            blend_mode,
            child,
        } => RenderKind::ShaderMask {
            shader: shader.clone(),
            blend_mode: *blend_mode,
            has_child: child.is_some(),
        },
        WidgetKind::BackdropFilter {
            blur,
            blend_mode,
            enabled,
            matrix,
            filter_config,
            backdrop_key,
            grouped,
            ..
        } => RenderKind::BackdropFilter {
            blur: *blur,
            blend_mode: *blend_mode,
            enabled: *enabled,
            matrix: *matrix,
            filter_config: filter_config.clone(),
            backdrop_key: if *grouped {
                context
                    .depend::<crate::compositing::GroupKey>()
                    .map(|key| key.0)
            } else {
                *backdrop_key
            },
        },
        WidgetKind::AnnotatedRegion {
            annotation, sized, ..
        } => RenderKind::AnnotatedRegion {
            annotation: annotation.clone(),
            sized: *sized,
        },
        WidgetKind::CompositedTransformTarget { link, .. } => {
            RenderKind::Leader { link: link.clone() }
        }
        WidgetKind::CompositedTransformFollower {
            link,
            show_when_unlinked,
            offset,
            target_anchor,
            follower_anchor,
            ..
        } => RenderKind::Follower {
            link: link.clone(),
            show_when_unlinked: *show_when_unlinked,
            offset: *offset,
            target_anchor: *target_anchor,
            follower_anchor: *follower_anchor,
        },
        _ => unreachable!("effect lowering received a non-effect widget"),
    }
}
