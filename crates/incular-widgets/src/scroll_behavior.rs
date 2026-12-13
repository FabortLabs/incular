//! Flutter's `ScrollBehavior` (`widgets/scroll_configuration.dart`): the
//! platform-dependent defaults a [`ScrollConfiguration`] gives descendant
//! scroll views.
//!
//! [`ScrollConfiguration`]: crate::ScrollConfiguration

use incular_config::{AxisDirection, Clip, EdgeInsets, TargetPlatform};
use incular_core::{
    Color, HardwareKeyboardState, PointerDeviceKind,
    input::{Code, Key},
};
use incular_gestures::VelocityTrackerKind;
use incular_scroll::{
    ScrollController, ScrollDecelerationRate, ScrollPhysics, ScrollViewKeyboardDismissBehavior,
};

use crate::{GlowingOverscrollIndicator, RawScrollbar, StretchingOverscrollIndicator, Widget};

/// Flutter's `_kTouchLikeDeviceTypes`: the devices that drag-scroll by
/// default. The mouse is not one of them.
pub const TOUCH_LIKE_DEVICE_KINDS: [PointerDeviceKind; 5] = [
    PointerDeviceKind::Touch,
    PointerDeviceKind::Stylus,
    PointerDeviceKind::InvertedStylus,
    PointerDeviceKind::Trackpad,
    PointerDeviceKind::Unknown,
];

pub use incular_gestures::MultitouchDragStrategy;

/// A held key that swaps the two wheel axes for a mouse. Physical keys
/// distinguish left and right modifiers; logical keys follow the layout.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum ScrollAxisModifier {
    Physical(Code),
    Logical(Key),
}

impl From<Code> for ScrollAxisModifier {
    fn from(code: Code) -> Self {
        Self::Physical(code)
    }
}

impl From<Key> for ScrollAxisModifier {
    fn from(key: Key) -> Self {
        Self::Logical(key)
    }
}

const DEFAULT_POINTER_AXIS_MODIFIERS: [ScrollAxisModifier; 2] = [
    ScrollAxisModifier::Physical(Code::ShiftLeft),
    ScrollAxisModifier::Physical(Code::ShiftRight),
];

/// Flutter's `AndroidOverscrollIndicator`: the indicator shown when an
/// Android scroll view is pulled past its edge.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum AndroidOverscrollIndicator {
    /// The content stretches (Material 3).
    Stretch,
    /// A glow appears at the edge.
    Glow,
}

/// The scroll position and axis available to viewport decorators.
#[derive(Clone, Debug, PartialEq, Hash)]
pub struct ScrollableDetails {
    pub direction: AxisDirection,
    pub controller: Option<ScrollController>,
    pub physics: Option<ScrollPhysics>,
    /// Clips the decoration, not the underlying viewport.
    pub decoration_clip_behavior: Option<Clip>,
}

/// Explicit replacements for a copy of viewport decoration details.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ScrollableDetailsUpdate {
    pub direction: Option<AxisDirection>,
    pub controller: Option<ScrollController>,
    pub physics: Option<ScrollPhysics>,
    pub decoration_clip_behavior: Option<Clip>,
}

impl std::fmt::Display for ScrollableDetails {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        use std::hash::BuildHasher;
        let id = std::hash::BuildHasherDefault::<std::hash::DefaultHasher>::default()
            .hash_one(self)
            & 0xfffff;
        let direction = match self.direction {
            AxisDirection::Up => "up",
            AxisDirection::Right => "right",
            AxisDirection::Down => "down",
            AxisDirection::Left => "left",
        };
        write!(
            f,
            "ScrollableDetails#{id:05x}(axisDirection: AxisDirection.{direction}"
        )?;
        if let Some(controller) = &self.controller {
            write!(f, ", scroll controller: {controller}")?;
        }
        if let Some(physics) = &self.physics {
            write!(f, ", scroll physics: {physics}")?;
        }
        if let Some(clip) = self.decoration_clip_behavior {
            let clip = match clip {
                Clip::None => "none",
                Clip::HardEdge => "hardEdge",
                Clip::AntiAlias => "antiAlias",
                Clip::AntiAliasWithSaveLayer => "antiAliasWithSaveLayer",
            };
            write!(f, ", decorationClipBehavior: Clip.{clip}")?;
        }
        f.write_str(")")
    }
}

impl ScrollableDetails {
    #[must_use]
    pub const fn new(direction: AxisDirection) -> Self {
        Self {
            direction,
            controller: None,
            physics: None,
            decoration_clip_behavior: None,
        }
    }

    /// Copies these details; omitted replacements keep their current values.
    #[must_use]
    pub fn copy_with(&self, update: ScrollableDetailsUpdate) -> Self {
        Self {
            direction: update.direction.unwrap_or(self.direction),
            controller: update.controller.or_else(|| self.controller.clone()),
            physics: update.physics.or(self.physics),
            decoration_clip_behavior: update
                .decoration_clip_behavior
                .or(self.decoration_clip_behavior),
        }
    }

    /// Sets the clipping policy for decorations, not the viewport itself.
    #[must_use]
    pub const fn with_decoration_clip_behavior(mut self, clip: Clip) -> Self {
        self.decoration_clip_behavior = Some(clip);
        self
    }

    /// Legacy Flutter spelling for decoration clipping.
    #[deprecated(note = "use decoration_clip_behavior; this does not clip the viewport")]
    #[must_use]
    pub const fn clip_behavior(&self) -> Option<Clip> {
        self.decoration_clip_behavior
    }

    /// Legacy Flutter spelling for the decoration clip setter.
    #[deprecated(note = "use with_decoration_clip_behavior")]
    #[must_use]
    pub const fn with_clip_behavior(self, clip: Clip) -> Self {
        self.with_decoration_clip_behavior(clip)
    }

    #[must_use]
    pub const fn vertical(reverse: bool) -> Self {
        Self::new(if reverse {
            AxisDirection::Up
        } else {
            AxisDirection::Down
        })
    }

    #[must_use]
    pub const fn horizontal(reverse: bool) -> Self {
        Self::new(if reverse {
            AxisDirection::Left
        } else {
            AxisDirection::Right
        })
    }
}

/// Flutter's `ScrollBehavior`, with its `copyWith` overrides as optional
/// fields: unset values follow the target platform.
#[derive(Clone, Debug, PartialEq)]
pub struct ScrollBehavior {
    scrollbars: bool,
    horizontal_scrollbars: bool,
    overscroll: bool,
    drag_devices: Option<Vec<PointerDeviceKind>>,
    pointer_axis_modifiers: Option<Vec<ScrollAxisModifier>>,
    multitouch_drag_strategy: Option<MultitouchDragStrategy>,
    velocity_tracker: Option<VelocityTrackerKind>,
    physics: Option<ScrollPhysics>,
    platform: Option<TargetPlatform>,
    keyboard_dismiss_behavior: Option<ScrollViewKeyboardDismissBehavior>,
    overscroll_style: Option<AndroidOverscrollIndicator>,
    stretch_shader_filter: bool,
    glow_color: Color,
}

impl Default for ScrollBehavior {
    fn default() -> Self {
        Self::new()
    }
}

impl ScrollBehavior {
    #[must_use]
    pub const fn new() -> Self {
        Self {
            scrollbars: true,
            horizontal_scrollbars: true,
            overscroll: true,
            drag_devices: None,
            pointer_axis_modifiers: None,
            multitouch_drag_strategy: None,
            velocity_tracker: None,
            physics: None,
            platform: None,
            keyboard_dismiss_behavior: None,
            overscroll_style: None,
            stretch_shader_filter: crate::overscroll_indicator::default_stretch_shader(),
            glow_color: DEFAULT_GLOW_COLOR,
        }
    }

    /// Overrides the overscroll indicator the platform would pick, Flutter's
    /// `MaterialScrollBehavior` choosing the stretch or the glow.
    #[must_use]
    pub const fn overscroll_indicator_style(mut self, style: AndroidOverscrollIndicator) -> Self {
        self.overscroll_style = Some(style);
        self
    }

    /// Selects the wgpu nonlinear stretch effect instead of its matrix
    /// fallback. This applies only when the stretch indicator is selected.
    #[must_use]
    pub const fn stretch_shader_filter(mut self, enabled: bool) -> Self {
        self.stretch_shader_filter = enabled;
        self
    }

    /// The colour of the glow overscroll indicator. Defaults to white, as
    /// Flutter's `_kDefaultGlowColor`.
    #[must_use]
    pub const fn glow_color(mut self, color: Color) -> Self {
        self.glow_color = color;
        self
    }

    /// The glow colour set by [`ScrollBehavior::glow_color`].
    #[must_use]
    pub const fn get_glow_color(&self) -> Color {
        self.glow_color
    }

    /// Whether scroll views get the platform's scrollbar. Defaults to true.
    #[must_use]
    pub fn scrollbars(mut self, scrollbars: bool) -> Self {
        self.scrollbars = scrollbars;
        self
    }

    /// Whether horizontal scroll views get a scrollbar too. Defaults to
    /// true; Material's `buildScrollbar` gives only vertical ones a
    /// scrollbar.
    #[must_use]
    pub fn horizontal_scrollbars(mut self, horizontal: bool) -> Self {
        self.horizontal_scrollbars = horizontal;
        self
    }

    /// Whether scroll views get the platform's overscroll indicator.
    /// Defaults to true.
    #[must_use]
    pub fn overscroll(mut self, overscroll: bool) -> Self {
        self.overscroll = overscroll;
        self
    }

    /// The devices that may drag-scroll. Defaults to
    /// [`TOUCH_LIKE_DEVICE_KINDS`].
    #[must_use]
    pub fn drag_devices(mut self, devices: impl IntoIterator<Item = PointerDeviceKind>) -> Self {
        self.drag_devices = Some(devices.into_iter().collect());
        self
    }

    /// Overrides the held keys that exchange horizontal and vertical
    /// mouse-wheel input. The default is either Shift key. An empty
    /// sequence disables flipping; trackpad input is never flipped.
    #[must_use]
    pub fn pointer_axis_modifiers(
        mut self,
        modifiers: impl IntoIterator<Item = ScrollAxisModifier>,
    ) -> Self {
        let mut keys = Vec::new();
        for key in modifiers {
            if !keys.contains(&key) {
                keys.push(key);
            }
        }
        self.pointer_axis_modifiers = Some(keys);
        self
    }

    #[must_use]
    pub fn get_pointer_axis_modifiers(&self) -> &[ScrollAxisModifier] {
        self.pointer_axis_modifiers
            .as_deref()
            .unwrap_or(&DEFAULT_POINTER_AXIS_MODIFIERS)
    }

    pub(crate) fn flip_wheel_axes(
        &self,
        keyboard: &HardwareKeyboardState,
        shift_hint: bool,
    ) -> bool {
        (self.pointer_axis_modifiers.is_none() && shift_hint)
            || self
                .get_pointer_axis_modifiers()
                .iter()
                .any(|key| match key {
                    ScrollAxisModifier::Physical(code) => keyboard.is_physical_key_pressed(*code),
                    ScrollAxisModifier::Logical(key) => keyboard.is_logical_key_pressed(key),
                })
    }

    #[must_use]
    pub fn multitouch_drag_strategy(mut self, strategy: MultitouchDragStrategy) -> Self {
        self.multitouch_drag_strategy = Some(strategy);
        self
    }

    /// Supplies this configuration's default scroll physics. Explicit
    /// policies can retain their own boundary and release behavior while
    /// inheriting a deferred-loading recommendation.
    #[must_use]
    pub fn physics(mut self, physics: ScrollPhysics) -> Self {
        self.physics = Some(physics);
        self
    }

    /// The platform whose conventions apply. Defaults to the host's.
    #[must_use]
    pub fn platform(mut self, platform: TargetPlatform) -> Self {
        self.platform = Some(platform);
        self
    }

    #[must_use]
    pub fn keyboard_dismiss_behavior(
        mut self,
        behavior: ScrollViewKeyboardDismissBehavior,
    ) -> Self {
        self.keyboard_dismiss_behavior = Some(behavior);
        self
    }

    /// Flutter's `getPlatform`: the override, else `defaultTargetPlatform`.
    #[must_use]
    pub fn get_platform(&self) -> TargetPlatform {
        self.platform.unwrap_or_else(TargetPlatform::current)
    }

    /// Flutter's `dragDevices`.
    #[must_use]
    pub fn get_drag_devices(&self) -> &[PointerDeviceKind] {
        self.drag_devices
            .as_deref()
            .unwrap_or(&TOUCH_LIKE_DEVICE_KINDS)
    }

    /// Whether a drag by `kind` scrolls.
    #[must_use]
    pub fn accepts_drag(&self, kind: PointerDeviceKind) -> bool {
        self.get_drag_devices().contains(&kind)
    }

    /// Flutter's `getMultitouchDragStrategy`: average boundary pointers on
    /// macOS and iOS, the latest pointer elsewhere.
    #[must_use]
    pub fn get_multitouch_drag_strategy(&self) -> MultitouchDragStrategy {
        self.multitouch_drag_strategy
            .unwrap_or(if self.get_platform().is_apple() {
                MultitouchDragStrategy::AverageBoundaryPointers
            } else {
                MultitouchDragStrategy::LatestPointer
            })
    }

    /// Flutter's `getScrollPhysics`: bouncing on iOS, bouncing with the fast
    /// deceleration rate on macOS, clamping elsewhere, each over
    /// `RangeMaintainingScrollPhysics`.
    #[must_use]
    pub fn get_scroll_physics(&self) -> ScrollPhysics {
        self.physics.unwrap_or_else(|| match self.get_platform() {
            TargetPlatform::Ios => ScrollPhysics::clamping().bouncing().range_maintaining(),
            TargetPlatform::MacOs => ScrollPhysics::clamping()
                .bouncing_with(ScrollDecelerationRate::Fast)
                .range_maintaining(),
            TargetPlatform::Android
            | TargetPlatform::Fuchsia
            | TargetPlatform::Linux
            | TargetPlatform::Windows => ScrollPhysics::clamping().range_maintaining(),
        })
    }

    /// Whether an inherited scroll configuration should invalidate its readers.
    #[must_use]
    pub fn should_notify(&self, previous: &Self) -> bool {
        self != previous
    }

    /// Applies a raw scrollbar when this behavior enables the current axis.
    ///
    /// # Panics
    ///
    /// An enabled scrollbar requires a controller, as in Flutter. A
    /// disabled or unsupported scrollbar returns the original child.
    #[must_use]
    pub fn build_scrollbar(&self, child: impl Into<Widget>, details: &ScrollableDetails) -> Widget {
        let child = child.into();
        let horizontal = matches!(
            details.direction,
            AxisDirection::Left | AxisDirection::Right
        );
        if !self.shows_scrollbar() || (horizontal && !self.horizontal_scrollbars) {
            return child;
        }
        let controller = details
            .controller
            .clone()
            .expect("details.controller != null");
        RawScrollbar::new(controller).into_widget(child)
    }

    /// Applies this behavior's overscroll decorator when one is enabled.
    #[must_use]
    pub fn build_overscroll_indicator(
        &self,
        child: impl Into<Widget>,
        details: &ScrollableDetails,
    ) -> Widget {
        let child = child.into();
        match self.overscroll_indicator() {
            None => child,
            Some(AndroidOverscrollIndicator::Glow) => {
                GlowingOverscrollIndicator::new(details.direction, self.glow_color, child).into()
            }
            Some(AndroidOverscrollIndicator::Stretch) => {
                let indicator = StretchingOverscrollIndicator::new(details.direction, child)
                    .shader_filter(self.stretch_shader_filter);
                match details.decoration_clip_behavior {
                    Some(clip) => indicator.clip_behavior(clip).into(),
                    None => indicator.into(),
                }
            }
        }
    }

    /// Flutter's `buildScrollbar`: desktop platforms show a scrollbar.
    #[must_use]
    pub fn shows_scrollbar(&self) -> bool {
        self.scrollbars && self.get_platform().is_desktop()
    }

    /// Flutter's `buildOverscrollIndicator`: a glow on Android and Fuchsia.
    #[must_use]
    pub fn overscroll_indicator(&self) -> Option<AndroidOverscrollIndicator> {
        if !self.overscroll {
            return None;
        }
        self.overscroll_style.or_else(|| {
            matches!(
                self.get_platform(),
                TargetPlatform::Android | TargetPlatform::Fuchsia
            )
            .then_some(AndroidOverscrollIndicator::Glow)
        })
    }

    /// Overrides the platform's velocity tracking policy independently of physics.
    #[must_use]
    pub fn velocity_tracker_kind(mut self, tracker: VelocityTrackerKind) -> Self {
        self.velocity_tracker = Some(tracker);
        self
    }

    /// The policy used to create each gesture's velocity tracker.
    #[must_use]
    pub fn velocity_tracker(&self) -> VelocityTrackerKind {
        self.velocity_tracker
            .unwrap_or_else(|| match self.get_platform() {
                TargetPlatform::Ios => VelocityTrackerKind::IosScrollViewFling,
                TargetPlatform::MacOs => VelocityTrackerKind::MacOsScrollViewFling,
                TargetPlatform::Android
                | TargetPlatform::Fuchsia
                | TargetPlatform::Linux
                | TargetPlatform::Windows => VelocityTrackerKind::LeastSquares,
            })
    }

    /// Flutter's `getKeyboardDismissBehavior`. Defaults to manual.
    #[must_use]
    pub fn get_keyboard_dismiss_behavior(&self) -> ScrollViewKeyboardDismissBehavior {
        self.keyboard_dismiss_behavior.unwrap_or_default()
    }

    pub(crate) fn resolve(&self) -> ResolvedScrollBehavior {
        let mut drag_devices = 0_u8;
        for kind in self.get_drag_devices() {
            drag_devices |= device_bit(*kind);
        }
        ResolvedScrollBehavior {
            drag_devices,
            scrollbar: self.shows_scrollbar(),
            vertical_scrollbar_on_left: false,
            automatic_scrollbar_padding: EdgeInsets::ZERO,
            horizontal_scrollbar: self.horizontal_scrollbars,
            velocity_tracker: self.velocity_tracker(),
            multitouch_drag_strategy: self.get_multitouch_drag_strategy(),
            keyboard_dismiss: self.get_keyboard_dismiss_behavior(),
            overscroll: match self.overscroll_indicator() {
                None => OverscrollStyle::None,
                Some(AndroidOverscrollIndicator::Stretch) => OverscrollStyle::Stretch {
                    shader_filter: self.stretch_shader_filter,
                },
                Some(AndroidOverscrollIndicator::Glow) => OverscrollStyle::Glow {
                    color: self.glow_color,
                },
            },
        }
    }
}

/// Flutter's `_kDefaultGlowColor`.
const DEFAULT_GLOW_COLOR: Color = Color::rgba(255, 255, 255, 255);

const fn device_bit(kind: PointerDeviceKind) -> u8 {
    1 << match kind {
        PointerDeviceKind::Mouse => 0,
        PointerDeviceKind::Touch => 1,
        PointerDeviceKind::Stylus => 2,
        PointerDeviceKind::InvertedStylus => 3,
        PointerDeviceKind::Trackpad => 4,
        PointerDeviceKind::Unknown => 5,
    }
}

/// What a retained scroll view keeps of its ambient [`ScrollBehavior`].
#[doc(hidden)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ResolvedScrollBehavior {
    drag_devices: u8,
    pub(crate) scrollbar: bool,
    pub(crate) vertical_scrollbar_on_left: bool,
    pub(crate) automatic_scrollbar_padding: EdgeInsets,
    pub(crate) horizontal_scrollbar: bool,
    pub(crate) velocity_tracker: VelocityTrackerKind,
    pub(crate) multitouch_drag_strategy: MultitouchDragStrategy,
    pub(crate) keyboard_dismiss: ScrollViewKeyboardDismissBehavior,
    /// The overscroll indicator painted by the view, if any.
    pub(crate) overscroll: OverscrollStyle,
}

/// The overscroll indicator a scroll view paints, resolved from its behavior.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum OverscrollStyle {
    /// No indicator.
    None,
    /// Flutter's glow in `color`.
    Glow { color: Color },
    /// Flutter's stretch.
    Stretch { shader_filter: bool },
}

impl ResolvedScrollBehavior {
    pub(crate) const fn accepts_drag(self, kind: PointerDeviceKind) -> bool {
        self.drag_devices & device_bit(kind) != 0
    }
}

impl Default for ResolvedScrollBehavior {
    fn default() -> Self {
        ScrollBehavior::new().resolve()
    }
}
