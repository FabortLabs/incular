//! How much of the view the on-screen keyboard covers, following Flutter's
//! `KeyboardInsetManager`.

/// A rectangle in points.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Frame {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

impl Frame {
    #[must_use]
    pub const fn new(x: f64, y: f64, width: f64, height: f64) -> Self {
        Self {
            x,
            y,
            width,
            height,
        }
    }

    const fn bottom(self) -> f64 {
        self.y + self.height
    }

    fn is_empty(self) -> bool {
        self.width <= 0.0 || self.height <= 0.0
    }

    fn intersection(self, other: Self) -> Self {
        let x = self.x.max(other.x);
        let y = self.y.max(other.y);
        Self::new(
            x,
            y,
            ((self.x + self.width).min(other.x + other.width) - x).max(0.0),
            (self.bottom().min(other.bottom()) - y).max(0.0),
        )
    }
}

/// Which keyboard notification arrived.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeyboardNotice {
    WillShow,
    WillChangeFrame,
    WillHide,
}

/// What a keyboard notification says, in screen coordinates.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct KeyboardChange {
    pub notice: KeyboardNotice,
    /// The keyboard's frame after its animation.
    pub keyboard: Frame,
    pub view: Frame,
    pub screen: Frame,
    /// Whether this app's keyboard moved, not one of an app beside it.
    pub local: bool,
    /// An iPad app in Slide Over or Stage Manager gets the keyboard's frame
    /// relative to the bottom of its own window.
    pub floating_window: bool,
}

impl KeyboardChange {
    /// The bottom inset the view ends up with, or `None` when the
    /// notification does not concern it. A floating or split keyboard covers
    /// the page without pushing it up, so it leaves no inset.
    #[must_use]
    pub fn inset(self) -> Option<f64> {
        if self.notice == KeyboardNotice::WillHide {
            return Some(0.0);
        }
        // Undocking reports no frame; its own hide notification follows.
        if self.notice == KeyboardNotice::WillChangeFrame && self.keyboard == Frame::default() {
            return None;
        }
        if self.keyboard.is_empty() {
            return Some(0.0);
        }
        if !self.local {
            return None;
        }
        let mut keyboard = self.keyboard;
        if self.floating_window && self.screen.height != keyboard.bottom() {
            keyboard.y += (self.screen.height - self.view.bottom()).max(0.0);
        }
        let shown = keyboard.intersection(self.screen);
        let docked = shown.height.round() > 0.0
            && shown.width > 0.0
            && keyboard.bottom().round() >= self.screen.height;
        Some(if docked {
            self.keyboard.intersection(self.view).height
        } else {
            0.0
        })
    }
}

/// The curve UIKit moves the keyboard along, so the page can move with it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Spring {
    pub stiffness: f64,
    pub damping: f64,
    pub mass: f64,
    pub initial_velocity: f64,
}

impl Spring {
    /// The value after `seconds` of moving from `from` to `to`.
    #[must_use]
    pub fn value(self, from: f64, to: f64, seconds: f64) -> f64 {
        let ratio = self.damping / (2.0 * (self.stiffness * self.mass).sqrt());
        let frequency = (self.stiffness / self.mass).sqrt();
        let velocity = self.initial_velocity;
        let left = if ratio < 1.0 {
            let damped = frequency * (1.0 - ratio * ratio).sqrt();
            let (sin, cos) = (damped * seconds).sin_cos();
            (-ratio * frequency * seconds).exp()
                * ((velocity + ratio * frequency) / damped * sin + cos)
        } else {
            (-frequency * seconds).exp() * (1.0 + (velocity + frequency) * seconds)
        };
        to + (from - to) * left
    }
}
