//! Widget-to-render lowering and renderer-independent visual helpers.

use super::context::RuntimeTextOverrides;
use super::*;

mod lowering;
pub(super) use lowering::reads_context;
pub use lowering::render_kind;

/// Resolve Flutter's direction-relative Start/End alignment for paragraph layout.
pub(super) fn physical_text_align(align: TextAlign, direction: TextDirection) -> TextAlign {
    match (align, direction) {
        (TextAlign::Start, TextDirection::Ltr) | (TextAlign::End, TextDirection::Rtl) => {
            TextAlign::Left
        }
        (TextAlign::Start, TextDirection::Rtl) | (TextAlign::End, TextDirection::Ltr) => {
            TextAlign::Right
        }
        (other, _) => other,
    }
}

#[cfg(feature = "devtools")]
impl WidgetKind {
    pub fn dev_type_name_widget(&self) -> String {
        crate::devtools_props::kind_display_name(self)
    }
}

pub(super) fn text_overrides(context: &DependencyContext) -> RuntimeTextOverrides {
    context.depend::<RuntimeTextOverrides>().unwrap_or_default()
}

pub(super) fn resolve_text_style<'a>(
    style: &'a TextStyle,
    context: &DependencyContext,
) -> std::borrow::Cow<'a, TextStyle> {
    apply_ambient_style(
        style,
        context.depend_shared::<TextStyle>().as_deref(),
        text_overrides(context),
    )
}

fn apply_ambient_style<'a>(
    style: &'a TextStyle,
    ambient: Option<&TextStyle>,
    overrides: RuntimeTextOverrides,
) -> std::borrow::Cow<'a, TextStyle> {
    // With no ambient `DefaultTextStyle` the style resolves on its own; its
    // unset size is already Flutter's `kDefaultFontSize` (`WidgetDefaults`).
    let mut resolved = ambient.map_or(std::borrow::Cow::Borrowed(style), |ambient| {
        std::borrow::Cow::Owned(ambient.merge(style))
    });
    // Flutter's `Text` and `EditableText` apply the platform's bold-text
    // preference and text-spacing overrides over the effective style.
    if overrides.bold {
        resolved = std::borrow::Cow::Owned(resolved.into_owned().bold());
    }
    if let Some(factor) = overrides.line_height {
        resolved = std::borrow::Cow::Owned(resolved.into_owned().line_height_multiplier(factor));
    }
    if let Some(spacing) = overrides.letter_spacing {
        resolved = std::borrow::Cow::Owned(resolved.into_owned().letter_spacing(spacing));
    }
    if let Some(spacing) = overrides.word_spacing {
        resolved = std::borrow::Cow::Owned(resolved.into_owned().word_spacing(Some(spacing)));
    }
    resolved
}

/// Explicit media overrides are linear; a bare runtime reads the platform
/// scale. Both record their aspect so a text-scale change relayouts only its
/// consumers.
pub(super) fn environment_text_scaler(context: &DependencyContext) -> TextScaler {
    if let Some(scale) = context.depend::<super::context::MediaQueryTextScale>() {
        return scale.0;
    }
    context
        .depend::<super::context::RuntimeTextScale>()
        .map_or(TextScaler::NO_SCALING, |scale| TextScaler::system(scale.0))
}

/// Resolves the editor style before scaling its logical font size.
pub(super) fn text_field_style(
    style: &TextStyle,
    context: &DependencyContext,
    scaler: TextScaler,
) -> (TextStyle, Option<f32>) {
    let mut resolved = resolve_text_style(style, context).into_owned();
    let input_font_size = resolved.has_explicit_size.then_some(resolved.size);
    resolved.size = scaler.scale(resolved.size);
    (resolved, input_font_size)
}

/// The nearest localization scope, as `Localizations` provides it.
type LocalizationScope = (
    incular_config::Locale,
    Rc<dyn incular_config::LocalizationCatalog>,
);

/// A style resolved for one text, with everything it was resolved from. The
/// weak references keep the addresses they are compared by from being reused.
struct ResolvedTextStyle {
    style: std::sync::Weak<TextStyle>,
    ambient: Option<std::rc::Weak<TextStyle>>,
    localization: Option<std::rc::Weak<LocalizationScope>>,
    overrides: RuntimeTextOverrides,
    scaler: TextScaler,
    resolved: std::sync::Weak<TextStyle>,
}

thread_local! {
    /// The styles resolved last. Labels that state no style of their own all
    /// resolve the same one, and share it instead of holding a copy each.
    static RESOLVED_TEXT_STYLES: RefCell<std::collections::VecDeque<ResolvedTextStyle>> =
        const { RefCell::new(std::collections::VecDeque::new()) };
}
const MAX_RESOLVED_TEXT_STYLES: usize = 4;

/// Resolves `style` against its scopes and scales it. A `localized` style
/// without a locale takes the one of the nearest localization scope.
fn shared_text_style(
    style: &Arc<TextStyle>,
    context: &DependencyContext,
    scaler: TextScaler,
    localized: bool,
) -> Arc<TextStyle> {
    fn is_same<T: ?Sized>(known: &Option<std::rc::Weak<T>>, value: &Option<Rc<T>>) -> bool {
        known.as_ref().map(std::rc::Weak::as_ptr) == value.as_ref().map(Rc::as_ptr)
    }

    let ambient = context.depend_shared::<TextStyle>();
    let overrides = text_overrides(context);
    let states_locale = style.locale.is_some()
        || style.inherit && ambient.as_ref().is_some_and(|style| style.locale.is_some());
    let localization = (localized && !states_locale)
        .then(|| context.depend_shared::<LocalizationScope>())
        .flatten();

    // Only the text that built a style of its own holds it: nothing to share.
    let is_shared = Arc::strong_count(style) > 1;
    if is_shared
        && let Some(known) = RESOLVED_TEXT_STYLES.with_borrow(|styles| {
            styles
                .iter()
                .find(|known| {
                    known.style.as_ptr() == Arc::as_ptr(style)
                        && is_same(&known.ambient, &ambient)
                        && is_same(&known.localization, &localization)
                        && known.overrides == overrides
                        && known.scaler == scaler
                })
                .and_then(|known| known.resolved.upgrade())
        })
    {
        return known;
    }

    let resolved = apply_ambient_style(style, ambient.as_deref(), overrides);
    let size = scaler.scale(resolved.size);
    if matches!(resolved, std::borrow::Cow::Borrowed(_))
        && size.to_bits() == style.size.to_bits()
        && localization.is_none()
    {
        return Arc::clone(style);
    }
    let mut resolved = resolved.into_owned();
    resolved.size = size;
    if let Some(scope) = &localization {
        resolved.locale = Some(scope.0.to_string());
    }
    let resolved = Arc::new(resolved);
    if is_shared {
        RESOLVED_TEXT_STYLES.with_borrow_mut(|styles| {
            styles.truncate(MAX_RESOLVED_TEXT_STYLES - 1);
            styles.push_front(ResolvedTextStyle {
                style: Arc::downgrade(style),
                ambient: ambient.as_ref().map(Rc::downgrade),
                localization: localization.as_ref().map(Rc::downgrade),
                overrides,
                scaler,
                resolved: Arc::downgrade(&resolved),
            });
        });
    }
    resolved
}

/// Carries a compositor transition across a declarative rebuild when a
/// controlled application creates a fresh controller value.  The widget
/// descriptor is replaced, but the retained render object is still the same
/// semantic/control node; jumping directly to the new controller value would
/// make externally owned toggles and switches visibly snap.
pub(super) fn carry_replaced_transition(old: &RenderKind, new: &RenderKind) {
    const REPLACED_TRANSITION: Duration = Duration::from_millis(140);

    match (old, new) {
        (
            RenderKind::AnimationTicker {
                retarget: Some(old),
                ..
            },
            RenderKind::AnimationTicker {
                retarget: Some(new),
                ..
            },
        ) => new.carry_from(old),
        (
            RenderKind::Opacity {
                alpha: old_alpha,
                controller: old_controller,
            },
            RenderKind::Opacity {
                alpha: new_alpha,
                controller: Some(new_controller),
            },
        ) => {
            let replaced = match old_controller {
                Some(old_controller) => old_controller != new_controller,
                None => true,
            };
            let current_alpha = old_controller
                .as_ref()
                .map_or(*old_alpha, OpacityController::opacity);
            if replaced && (current_alpha - new_alpha).abs() > f32::EPSILON {
                new_controller.set_opacity(current_alpha);
                new_controller.animate_to(
                    *new_alpha,
                    REPLACED_TRANSITION,
                    incular_core::time::now(),
                );
            }
        }
        (
            RenderKind::Translate {
                controller: old_controller,
            },
            RenderKind::Translate {
                controller: new_controller,
            },
        ) if old_controller != new_controller => {
            let old_offset = old_controller.offset();
            let new_offset = new_controller.offset();
            if old_offset != new_offset {
                new_controller.set_offset(old_offset);
                new_controller.animate_to(
                    new_offset,
                    REPLACED_TRANSITION,
                    incular_core::time::now(),
                );
            }
        }
        (
            RenderKind::Scale {
                controller: old_controller,
                ..
            },
            RenderKind::Scale {
                controller: new_controller,
                ..
            },
        ) if old_controller != new_controller => {
            let old_scale = old_controller.scale();
            let new_scale = new_controller.scale();
            if (old_scale - new_scale).abs() > f32::EPSILON {
                new_controller.set_scale(old_scale);
                new_controller.animate_to(
                    new_scale,
                    REPLACED_TRANSITION,
                    incular_core::time::now(),
                );
            }
        }
        (
            RenderKind::Rotation {
                controller: old_controller,
                ..
            },
            RenderKind::Rotation {
                controller: new_controller,
                ..
            },
        ) if old_controller != new_controller => {
            let old_radians = old_controller.radians();
            let new_radians = new_controller.radians();
            if (old_radians - new_radians).abs() > f32::EPSILON {
                new_controller.set_radians(old_radians);
                new_controller.animate_to(
                    new_radians,
                    REPLACED_TRANSITION,
                    incular_core::time::now(),
                );
            }
        }
        _ => {}
    }
}

pub(super) fn transform_around(
    transform: CoreTransform,
    origin: Option<Offset>,
    size: Size,
) -> CoreTransform {
    let origin = origin.unwrap_or(Offset::new(size.width * 0.5, size.height * 0.5));
    CoreTransform::translation(origin)
        .then(transform)
        .then(CoreTransform::translation(Offset::new(
            -origin.x, -origin.y,
        )))
}

/// Resolves a retained transform from its two explicit size inputs: an
/// optional fraction of the measured child size becomes an absolute
/// translation applied after the absolute transform, then the whole thing
/// pivots around the origin resolved against the bounds (node) size. The
/// pivot keeps its established node-size basis; only the documented
/// child-size fraction uses the child measurement. Every projection
/// (compositor, hit testing, semantics) resolves through this one
/// function with the same inputs, which keeps the three on one formula.
pub(super) fn resolve_transform(
    transform: CoreTransform,
    origin: Option<Offset>,
    alignment: Option<Alignment>,
    fraction: Option<Offset>,
    bounds_size: Size,
    child_size: Size,
) -> CoreTransform {
    let absolute = match fraction {
        Some(fraction) => transform.then(CoreTransform::translation(Offset::new(
            fraction.x * child_size.width,
            fraction.y * child_size.height,
        ))),
        None => transform,
    };
    // Flutter resolves a single pivot: the local origin plus the
    // aligned point of this box. Separate translation proxies would
    // incorrectly impose an extra hit boundary at each intermediate.
    let origin = alignment
        .map(|alignment| origin.unwrap_or(Offset::ZERO) + alignment.along_size(bounds_size))
        .or(origin);
    transform_around(absolute, origin, bounds_size)
}

pub(super) fn transform_around_alignment(
    transform: CoreTransform,
    origin: Option<Offset>,
    alignment: Option<Alignment>,
    size: Size,
) -> CoreTransform {
    let origin = origin.or_else(|| alignment.map(|alignment| alignment.within(size, Size::ZERO)));
    transform_around(transform, origin, size)
}

pub(super) fn fitted_transform(
    source: Size,
    bounds: Size,
    fit: ImageFit,
    alignment: Alignment,
) -> CoreTransform {
    if source.width <= 0. || source.height <= 0. || bounds.width <= 0. || bounds.height <= 0. {
        // Flutter does not draw this child. Identity would expose its
        // unfitted geometry to paint, hit testing, and accessibility.
        return CoreTransform::scale(0.);
    }
    let sx = bounds.width / source.width;
    let sy = bounds.height / source.height;
    let (scale_x, scale_y) = match fit {
        ImageFit::Fill => (sx, sy),
        ImageFit::Cover => {
            let scale = sx.max(sy);
            (scale, scale)
        }
        ImageFit::FitWidth => (sx, sx),
        ImageFit::FitHeight => (sy, sy),
        ImageFit::None => (1., 1.),
        ImageFit::ScaleDown => {
            let scale = sx.min(sy).min(1.);
            (scale, scale)
        }
        ImageFit::Contain => {
            let scale = sx.min(sy);
            (scale, scale)
        }
    };
    let fitted = Size::new(source.width * scale_x, source.height * scale_y);
    let offset = alignment.within(bounds, fitted);
    CoreTransform::translation(offset).then(CoreTransform::scale_non_uniform(scale_x, scale_y))
}

/// Returns the pixel source crop and logical destination for a fit operation.
#[must_use]
pub fn image_fit_rects(
    source: Rect,
    bounds: Rect,
    fit: ImageFit,
    alignment: Alignment,
) -> (Rect, Rect) {
    image_fit_rects_scaled(source, bounds, fit, alignment, 1.0)
}

pub(super) fn image_fit_rects_scaled(
    source: Rect,
    bounds: Rect,
    fit: ImageFit,
    alignment: Alignment,
    scale: f32,
) -> (Rect, Rect) {
    // Fit in logical units, while inscribing the crop in original image
    // pixels. This distinction affects None and ScaleDown even without
    // a crop, since they use the image's scale to limit the destination.
    let (fit, pixels) = if scale == 1.0 {
        let fit = crate::apply_box_fit(fit, source.size, bounds.size);
        (fit, fit.source)
    } else {
        let logical = Size::new(source.size.width / scale, source.size.height / scale);
        let fit = crate::apply_box_fit(fit, logical, bounds.size);
        let pixels = Size::new(
            (fit.source.width * scale).min(source.size.width),
            (fit.source.height * scale).min(source.size.height),
        );
        (fit, pixels)
    };
    (
        alignment.inscribe(pixels, source),
        alignment.inscribe(fit.destination, bounds),
    )
}

/// Returns all local destinations required to repeat one image tile within a
/// bounded paint rectangle. Non-repeated axes retain the fitted destination.
#[must_use]
pub fn image_repeat_destinations(
    destination: Rect,
    bounds: Rect,
    repeat: ImageRepeat,
) -> Vec<Rect> {
    if matches!(repeat, ImageRepeat::NoRepeat)
        || destination.size.width <= 0.
        || destination.size.height <= 0.
    {
        return vec![destination];
    }
    let repeat_x = matches!(repeat, ImageRepeat::RepeatX | ImageRepeat::Repeat);
    let repeat_y = matches!(repeat, ImageRepeat::RepeatY | ImageRepeat::Repeat);
    let start_x = if repeat_x {
        destination.origin.x
            - ((destination.origin.x - bounds.origin.x) / destination.size.width).ceil()
                * destination.size.width
    } else {
        destination.origin.x
    };
    let start_y = if repeat_y {
        destination.origin.y
            - ((destination.origin.y - bounds.origin.y) / destination.size.height).ceil()
                * destination.size.height
    } else {
        destination.origin.y
    };
    let x_limit = if repeat_x {
        bounds.origin.x + bounds.size.width
    } else {
        start_x + destination.size.width
    };
    let y_limit = if repeat_y {
        bounds.origin.y + bounds.size.height
    } else {
        start_y + destination.size.height
    };
    let mut tiles = Vec::new();
    let mut y = start_y;
    while y < y_limit && tiles.len() < 16_384 {
        let mut x = start_x;
        while x < x_limit && tiles.len() < 16_384 {
            tiles.push(Rect::from_origin_size(Offset::new(x, y), destination.size));
            x += destination.size.width;
        }
        y += destination.size.height;
    }
    tiles
}
