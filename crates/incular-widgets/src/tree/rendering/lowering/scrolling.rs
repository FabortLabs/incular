use super::super::super::*;
use crate::scrolling::{MediaAxisPadding, PrimaryScrollSelection};

fn resolve_primary_controller(
    context: &DependencyContext,
    selection: PrimaryScrollSelection,
    behavior: &crate::ScrollBehavior,
    axis: Axis,
) -> Option<ScrollController> {
    match selection {
        PrimaryScrollSelection::Local => None,
        selection => context
            .depend::<crate::environment::PrimaryScrollScope>()
            .and_then(|scope| selection.resolve(scope, behavior.get_platform(), axis)),
    }
}

fn resolve_automatic_scrollbar_padding(
    context: &DependencyContext,
    behavior: &mut crate::scroll_behavior::ResolvedScrollBehavior,
) {
    if behavior.scrollbar {
        behavior.automatic_scrollbar_padding = context
            .depend::<crate::tree::context::MediaQueryPadding>()
            .map(|padding| padding.0)
            .or_else(|| {
                context
                    .depend::<crate::tree::context::RuntimeSafeInsets>()
                    .map(|padding| padding.0)
            })
            .unwrap_or(EdgeInsets::ZERO);
    }
}

pub(super) fn lower_scrolling(widget: &Widget, context: &DependencyContext) -> RenderKind {
    match widget.kind() {
        WidgetKind::Scroll {
            controller,
            restoration_id,
            primary_selection,
            owns_scroll_position,
            axis,
            reverse,
            physics,
            inherit_physics,
            keyboard_dismiss,
            clip_behavior,
            drag_start_behavior,
            ..
        } => {
            let behavior = ambient_scroll_behavior(context, controller);
            // Flutter resolves the ambient horizontal direction first,
            // then applies the caller's reverse flag.
            let mut resolved = behavior.resolve();
            let rtl = (*axis == Axis::Horizontal || resolved.scrollbar)
                && context.depend::<TextDirection>() == Some(TextDirection::Rtl);
            resolved.vertical_scrollbar_on_left =
                resolved.scrollbar && *axis == Axis::Vertical && rtl;
            resolve_automatic_scrollbar_padding(context, &mut resolved);
            if let Some(dismiss) = keyboard_dismiss {
                resolved.keyboard_dismiss = *dismiss;
            }
            let inherited =
                resolve_primary_controller(context, *primary_selection, &behavior, *axis);
            let uses_primary_scope = inherited.is_some();
            let controller = inherited.unwrap_or_else(|| controller.clone());
            let physics = controller.resolve_position_physics(inherit_physics.map_or_else(
                || physics.resolve_with_ambient(|| behavior.get_scroll_physics()),
                |page| inherited_physics(&behavior, page),
            ));
            RenderKind::Scroll {
                uses_primary_scope,
                owns_scroll_position: *owns_scroll_position,
                controller,
                restoration_bucket: restoration_id.as_ref().and_then(|id| {
                    crate::navigation::render_restoration_scope(context)
                        .map(|scope| Rc::new(scope.child((**id).clone())))
                }),
                axis: *axis,
                reverse: *reverse ^ (*axis == Axis::Horizontal && rtl),
                physics,
                clip_behavior: *clip_behavior,
                drag_start_behavior: *drag_start_behavior,
                behavior: resolved,
            }
        }
        WidgetKind::RawScrollbar {
            controller,
            style,
            shape,
            notification_snapshot,
            ..
        } => {
            let text_direction = context
                .depend::<TextDirection>()
                .unwrap_or(TextDirection::Ltr);
            let mut style = Rc::clone(style);
            if style.padding.is_none() {
                let insets = context
                    .depend::<crate::tree::context::RuntimeSafeInsets>()
                    .map_or(EdgeInsets::ZERO, |padding| padding.0);
                Rc::make_mut(&mut style).padding = Some(insets.into());
            }
            RenderKind::RawScrollbar {
                controller: controller.clone(),
                style,
                shape: shape.clone(),
                notification_snapshot: notification_snapshot.clone(),
                text_direction,
            }
        }
        WidgetKind::ListWheelScrollView { config } => {
            let config = if let Some(id) = &config.restoration_id
                && let Some(scope) = crate::navigation::render_restoration_scope(context)
            {
                let mut resolved = config.as_ref().clone();
                resolved.restoration_bucket = Some(scope.child(id.clone()));
                Rc::new(resolved)
            } else {
                config.clone()
            };
            RenderKind::ListWheelScrollView { config }
        }
        WidgetKind::ListWheelViewport { config } => RenderKind::ListWheelViewport {
            config: config.clone(),
        },
        WidgetKind::DraggableScrollableSheet { config } => RenderKind::DraggableScrollableSheet {
            config: config.clone(),
        },
        WidgetKind::DraggableScrollableActuator { actuator, .. } => {
            RenderKind::DraggableScrollableActuator {
                actuator: actuator.clone(),
            }
        }
        WidgetKind::TwoDimensionalScrollView { config } => {
            let [
                (horizontal, _, _, configured_h),
                (vertical, _, _, configured_v),
            ] = config.scroll_interactions();
            let horizontal_behavior = ambient_scroll_behavior(context, horizontal);
            let vertical_behavior = ambient_scroll_behavior(context, vertical);
            let physics = config.resolve_scroll_physics(
                horizontal_behavior.get_scroll_physics(),
                vertical_behavior.get_scroll_physics(),
            );
            let axis = config.main_axis();
            let ambient = match axis {
                Axis::Horizontal => &horizontal_behavior,
                Axis::Vertical => &vertical_behavior,
            };
            let primary = if config.primary_selection == PrimaryScrollSelection::Local {
                None
            } else {
                resolve_primary_controller(context, config.primary_selection, ambient, axis)
            };
            let keyboard_dismiss = config.keyboard_dismiss.or_else(|| {
                let ambient = horizontal_behavior.resolve();
                (ambient.keyboard_dismiss == crate::ScrollViewKeyboardDismissBehavior::OnDrag)
                    .then_some(ambient.keyboard_dismiss)
            });
            let overscroll_styles = [&horizontal_behavior, &vertical_behavior]
                .map(|behavior| behavior.resolve().overscroll);
            let overscroll_media_size = overscroll_styles
                .iter()
                .any(|style| {
                    matches!(
                        style,
                        crate::scroll_behavior::OverscrollStyle::Stretch { .. }
                    )
                })
                .then(|| {
                    let context = BuildContext::new(context);
                    context
                        .media_query_size()
                        .unwrap_or_else(|| context.viewport())
                });
            let restoration = config.restoration_id.as_ref().and_then(|id| {
                crate::navigation::render_restoration_scope(context)
                    .map(|ambient| ambient.child(id.clone()))
            });
            let config = if primary.is_some()
                || restoration.is_some()
                || overscroll_styles != config.overscroll_styles
                || overscroll_media_size != config.overscroll_media_size
                || keyboard_dismiss != config.keyboard_dismiss
                || physics != (configured_h, configured_v)
            {
                let mut resolved = config.as_ref().clone();
                resolved.set_resolved_scroll_physics(physics);
                if let Some(controller) = primary {
                    resolved.use_primary_controller(controller);
                }
                resolved.restoration_bucket = restoration;
                resolved.keyboard_dismiss = keyboard_dismiss;
                resolved.overscroll_styles = overscroll_styles;
                resolved.overscroll_media_size = overscroll_media_size;
                Rc::new(resolved)
            } else {
                config.clone()
            };
            RenderKind::TwoDimensionalScrollView { config }
        }
        WidgetKind::TwoDimensionalViewport { config } => RenderKind::TwoDimensionalViewport {
            config: config.clone(),
        },
        WidgetKind::PersistentHeader {
            controller,
            axis,
            reverse,
            pinned,
            ..
        } => RenderKind::PersistentHeader {
            controller: controller.clone(),
            axis: *axis,
            reverse: *reverse,
            pinned: *pinned,
        },
        WidgetKind::NotificationListener { .. } => RenderKind::Gesture,
        WidgetKind::SliverViewport { config } => {
            let behavior = ambient_scroll_behavior(context, &config.controller);
            let inherited = resolve_primary_controller(
                context,
                config.primary_selection,
                &behavior,
                config.axis,
            );
            let uses_primary_scope = inherited.is_some();
            let controller = inherited.unwrap_or_else(|| config.controller.clone());
            let physics = config.inherit_physics.map_or_else(
                || {
                    config
                        .physics
                        .resolve_with_ambient(|| behavior.get_scroll_physics())
                },
                |page| {
                    let physics = inherited_physics(&behavior, page);
                    let physics = if config.default_always_scrollable {
                        physics.always_scrollable()
                    } else {
                        physics
                    };
                    config
                        .physics
                        .page_geometry_fraction()
                        .map_or(physics, |fraction| {
                            physics
                                .with_page_geometry(fraction)
                                .with_implicit_scrolling(config.physics.allows_implicit_scrolling())
                        })
                },
            );
            let physics = controller.resolve_position_physics(physics);
            use crate::scrolling::SliverKeyboardDismissal;
            let mut resolved = behavior.resolve();
            resolved.keyboard_dismiss = match config.keyboard_dismissal {
                SliverKeyboardDismissal::Disabled => {
                    crate::ScrollViewKeyboardDismissBehavior::Manual
                }
                SliverKeyboardDismissal::Inherited => resolved.keyboard_dismiss,
                SliverKeyboardDismissal::Explicit(policy) => policy,
            };
            let text_direction = context.depend::<TextDirection>();
            resolved.vertical_scrollbar_on_left = resolved.scrollbar
                && config.axis == Axis::Vertical
                && text_direction == Some(TextDirection::Rtl);
            resolve_automatic_scrollbar_padding(context, &mut resolved);
            let (safe_insets, media_axis_padding) =
                if config.media_axis_padding == MediaAxisPadding::Disabled {
                    let padding = context
                        .depend::<crate::tree::context::RuntimeSafeInsets>()
                        .map_or(EdgeInsets::ZERO, |padding| padding.0);
                    (padding, MediaAxisPadding::Disabled)
                } else if let Some(padding) =
                    context.depend::<crate::tree::context::MediaQueryPadding>()
                {
                    (padding.0, MediaAxisPadding::Scoped)
                } else {
                    (EdgeInsets::ZERO, MediaAxisPadding::Missing)
                };
            let restoration_bucket = config.restoration_id.as_ref().and_then(|id| {
                crate::navigation::render_restoration_scope(context)
                    .map(|scope| scope.child(id.clone()))
            });
            let config = if restoration_bucket.is_none()
                && config.restoration_bucket.is_none()
                && physics == config.physics
                && controller == config.controller
                && uses_primary_scope == config.uses_primary_scope
                && resolved == config.behavior
                && text_direction == config.text_direction
                && safe_insets == config.safe_insets
                && media_axis_padding == config.media_axis_padding
            {
                config.clone()
            } else {
                let mut config = (**config).clone();
                config.controller = controller;
                config.uses_primary_scope = uses_primary_scope;
                config.physics = physics;
                config.behavior = resolved;
                config.text_direction = text_direction;
                config.safe_insets = safe_insets;
                config.media_axis_padding = media_axis_padding;
                config.restoration_bucket = restoration_bucket;
                if text_direction == Some(TextDirection::Rtl) {
                    use crate::scrolling::SliverAxisResolution;
                    match &config.axis_resolution {
                        SliverAxisResolution::Physical => {}
                        SliverAxisResolution::Inherited => config.reverse = !config.reverse,
                        SliverAxisResolution::InheritedWithDelegate(alternate) => {
                            config.reverse = !config.reverse;
                            if !uses_primary_scope {
                                config.delegate = alternate.get();
                            }
                        }
                    }
                }
                if uses_primary_scope && let Some(primary) = &config.primary_delegate {
                    config.delegate = primary.get(&config.controller, config.reverse);
                }
                Rc::new(config)
            };
            if config.restoration_bucket.is_some() {
                config.delegate.seed_uniform_scroll_positions();
            }
            RenderKind::SliverViewport { config }
        }
        _ => unreachable!("scroll lowering received a non-scrolling widget"),
    }
}

/// The nearest `ScrollConfiguration`'s behavior, else Flutter's default
/// `ScrollBehavior`.
fn ambient_scroll_behavior(
    context: &DependencyContext,
    controller: &ScrollController,
) -> Rc<crate::ScrollBehavior> {
    context
        .depend_shared::<crate::scrolling::ScopedScrollableBehavior>()
        .and_then(|scope| scope.for_controller(controller))
        .or_else(|| context.depend_shared::<crate::ScrollBehavior>())
        .unwrap_or_default()
}

/// Physics for a view that set none: the behavior's, with page snapping on
/// top for a `PageView` (Flutter's `_kPagePhysics.applyTo`).
fn inherited_physics(behavior: &crate::ScrollBehavior, page: bool) -> ScrollPhysics {
    let physics = behavior.get_scroll_physics();
    if page {
        ScrollPhysics::PAGE.apply_to(physics)
    } else {
        physics
    }
}
