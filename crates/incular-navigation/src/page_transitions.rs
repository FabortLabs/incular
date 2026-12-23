//! Flutter's design-neutral page transitions
//! (`widgets/page_transitions_builder.dart`).

use std::{cell::OnceCell, time::Duration};

use incular_animation::{Curve, CurvedAnimation, DoubleAnimation};
use incular_core::{Color, Offset};
use incular_widgets::{
    Align, Alignment, AnimatedBuilder, ClipRect, ColoredBox, FractionalTranslation, LayoutBuilder,
    Opacity, OverflowBox, SizedBox, Widget,
};

use crate::{RouteAnimation, RouteTransition};

const DURATION: Duration = Duration::from_millis(300);

fn lerp(from: f32, to: f32, t: f32) -> f32 {
    from + (to - from) * t
}

impl RouteTransition {
    /// The page fades in while it rises from a quarter of its height below
    /// (Flutter's `FadeUpwardsPageTransitionsBuilder`).
    #[must_use]
    pub fn fade_upwards() -> Self {
        Self::Animated(RouteAnimation::new(DURATION, DURATION, |page, _, child| {
            fade_upwards(page, child)
        }))
    }

    /// The page is uncovered from the bottom up over a darkening scrim, and
    /// both it and the page below move up slightly (Flutter's
    /// `OpenUpwardsPageTransitionsBuilder`).
    #[must_use]
    pub fn open_upwards() -> Self {
        // One pair per route: a curve remembers which way the animation set
        // out, so a pop in the middle of a push goes back the way it came.
        let curved = OnceCell::new();
        Self::Animated(RouteAnimation::new(
            DURATION,
            DURATION,
            move |page, above, child| {
                let (page, above) =
                    curved.get_or_init(|| (opening_curve(page), opening_curve(above)));
                let (page, above) = (page.clone(), above.clone());
                LayoutBuilder::new(move |_, constraints| {
                    opening_page(&page, &above, constraints.biggest().height, child.clone())
                })
                .into()
            },
        ))
    }
}

/// Moves and fades a page as `animation` runs, for
/// [`RouteTransition::fade_upwards`].
#[doc(hidden)]
#[must_use]
pub fn fade_upwards(animation: &DoubleAnimation, child: Widget) -> Widget {
    let page = animation.clone();
    AnimatedBuilder::new(page.clone(), move |_, child| {
        let t = page.value();
        FractionalTranslation::new(
            Offset::new(0.0, lerp(0.25, 0.0, Curve::FastOutSlowIn.apply(t))),
            Opacity::new(Curve::EaseIn.apply(t), child.expect("the page")),
        )
        .into()
    })
    .child(child)
    .into()
}

fn opening_curve(animation: &DoubleAnimation) -> DoubleAnimation {
    let curve = Curve::CubicBezier {
        x1: 0.2,
        y1: 0.0,
        x2: 0.0,
        y2: 1.0,
    };
    CurvedAnimation::new(animation.clone(), curve.clone())
        .reverse_curve(curve.flipped())
        .into()
}

fn opening_page(
    page: &DoubleAnimation,
    above: &DoubleAnimation,
    height: f32,
    child: Widget,
) -> Widget {
    // The page moves for the one above it without a change to its own clip.
    let shifted = {
        let above = above.clone();
        AnimatedBuilder::new(above.clone(), move |_, child| {
            FractionalTranslation::new(
                Offset::new(0.0, lerp(0.0, -0.025, above.value())),
                child.expect("the page"),
            )
            .into()
        })
        .child(child)
    };
    let page = page.clone();
    AnimatedBuilder::new(page.clone(), move |_, child| {
        let t = page.value();
        let risen = FractionalTranslation::new(
            Offset::new(0.0, lerp(0.05, 0.0, t)),
            child.expect("the page"),
        );
        let uncovered = SizedBox::new().height(lerp(0.0, height, t)).child(
            OverflowBox::new(risen)
                .alignment(Alignment::BOTTOM_LEFT)
                .max_height(height),
        );
        ColoredBox::new(
            Color::rgba(0, 0, 0, (lerp(0.0, 0.25, t) * 255.0).round() as u8),
            Align::new(Alignment::BOTTOM_LEFT, ClipRect::new(uncovered)),
        )
        .into()
    })
    .child(shifted)
    .into()
}
