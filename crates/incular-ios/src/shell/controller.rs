//! The view controller: rotation, system bars, hardware keys and the escape
//! gesture, after Flutter's `FlutterViewController`.

use super::{content_protection, environment, view::IncularView, with_shell};
use crate::hardware_keys::{HardwareKey, keyboard_event};
use block2::RcBlock;
use incular_config::Brightness;
use incular_mobile::SystemChromeCommand;
use incular_platform::{
    DeviceOrientation, KeyboardInputSource, SystemUiMode, SystemUiOverlay, SystemUiOverlayStyle,
};
use objc2::{
    DefinedClass, MainThreadOnly, Message, available, define_class, msg_send,
    rc::Retained,
    runtime::{NSObject, NSObjectProtocol, ProtocolObject},
};
use objc2_foundation::{MainThreadMarker, NSError, NSNumber, NSSet, NSSize, NSString};
use objc2_ui_kit::{
    UIApplication, UIDevice, UIInterfaceOrientation, UIInterfaceOrientationMask, UIPress,
    UIPressesEvent, UIResponder, UIStatusBarStyle, UITraitCollection, UIViewController,
    UIViewControllerTransitionCoordinator, UIViewControllerTransitionCoordinatorContext,
    UIWindowSceneGeometryPreferencesIOS,
};
use std::{cell::Cell, ptr::NonNull};

pub(super) struct ControllerIvars {
    status_bar_style: Cell<UIStatusBarStyle>,
    hides_status_bar: Cell<bool>,
    hides_home_indicator: Cell<bool>,
    orientations: Cell<UIInterfaceOrientationMask>,
}

define_class!(
    #[unsafe(super(UIViewController, UIResponder, NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "IncularViewController"]
    #[ivars = ControllerIvars]
    pub(super) struct IncularViewController;

    impl IncularViewController {
        #[unsafe(method(preferredStatusBarStyle))]
        fn preferred_status_bar_style(&self) -> UIStatusBarStyle {
            self.ivars().status_bar_style.get()
        }

        #[unsafe(method(prefersStatusBarHidden))]
        fn prefers_status_bar_hidden(&self) -> bool {
            self.ivars().hides_status_bar.get()
        }

        #[unsafe(method(prefersHomeIndicatorAutoHidden))]
        fn prefers_home_indicator_auto_hidden(&self) -> bool {
            self.ivars().hides_home_indicator.get()
        }

        #[unsafe(method(shouldAutorotate))]
        fn should_autorotate(&self) -> bool {
            true
        }

        #[unsafe(method(supportedInterfaceOrientations))]
        fn supported_interface_orientations(&self) -> UIInterfaceOrientationMask {
            self.ivars().orientations.get()
        }

        #[unsafe(method(traitCollectionDidChange:))]
        fn trait_collection_did_change(&self, previous: Option<&UITraitCollection>) {
            // SAFETY: forwarding to UIViewController's implementation.
            let _: () = unsafe { msg_send![super(self), traitCollectionDidChange: previous] };
            environment::refresh();
        }

        /// The new size waits until the rotation is half done, where the old
        /// and the new page look least stretched.
        #[unsafe(method(viewWillTransitionToSize:withTransitionCoordinator:))]
        fn view_will_transition(
            &self,
            size: NSSize,
            coordinator: &ProtocolObject<dyn UIViewControllerTransitionCoordinator>,
        ) {
            // SAFETY: forwarding to UIViewController's implementation.
            let _: () = unsafe {
                msg_send![
                    super(self),
                    viewWillTransitionToSize: size,
                    withTransitionCoordinator: coordinator
                ]
            };
            let duration = coordinator.transitionDuration();
            if duration > 0.0
                && let Some(view) = self.incular_view()
            {
                view.hold_size_for(duration / 2.0);
            }
        }

        /// VoiceOver's two-finger scrub goes back.
        #[unsafe(method(accessibilityPerformEscape))]
        fn accessibility_perform_escape(&self) -> bool {
            with_shell(|shell| shell.engine.back_button()).unwrap_or(false)
        }

        #[unsafe(method(pressesBegan:withEvent:))]
        fn presses_began(&self, presses: &NSSet<UIPress>, event: Option<&UIPressesEvent>) {
            if let Some(rest) = self.take_keys(presses, true) {
                // SAFETY: forwarding to UIResponder's implementation.
                let _: () = unsafe { msg_send![super(self), pressesBegan: &*rest, withEvent: event] };
            }
        }

        #[unsafe(method(pressesEnded:withEvent:))]
        fn presses_ended(&self, presses: &NSSet<UIPress>, event: Option<&UIPressesEvent>) {
            if let Some(rest) = self.take_keys(presses, false) {
                // SAFETY: forwarding to UIResponder's implementation.
                let _: () = unsafe { msg_send![super(self), pressesEnded: &*rest, withEvent: event] };
            }
        }

        #[unsafe(method(pressesCancelled:withEvent:))]
        fn presses_cancelled(&self, presses: &NSSet<UIPress>, event: Option<&UIPressesEvent>) {
            if let Some(rest) = self.take_keys(presses, false) {
                // SAFETY: forwarding to UIResponder's implementation.
                let _: () =
                    unsafe { msg_send![super(self), pressesCancelled: &*rest, withEvent: event] };
            }
        }
    }

    unsafe impl NSObjectProtocol for IncularViewController {}
);

impl IncularViewController {
    pub(super) fn new(mtm: MainThreadMarker, view: &IncularView) -> Retained<Self> {
        let this = mtm.alloc::<Self>().set_ivars(ControllerIvars {
            status_bar_style: Cell::new(UIStatusBarStyle::Default),
            hides_status_bar: Cell::new(false),
            hides_home_indicator: Cell::new(false),
            orientations: Cell::new(UIInterfaceOrientationMask::All),
        });
        // SAFETY: `init` is an initializer of UIViewController.
        let controller: Retained<Self> = unsafe { msg_send![super(this), init] };
        controller.setView(Some(view));
        controller
    }

    pub(super) fn incular_view(&self) -> Option<Retained<IncularView>> {
        self.viewIfLoaded()?.downcast::<IncularView>().ok()
    }

    /// The status bar's text contrasts with the brightness the style names.
    pub(super) fn set_overlay_style(&self, style: SystemUiOverlayStyle) {
        let style = match style.status_bar_brightness {
            Some(Brightness::Dark) => UIStatusBarStyle::LightContent,
            Some(Brightness::Light) => UIStatusBarStyle::DarkContent,
            None => return,
        };
        if self.ivars().status_bar_style.replace(style) != style {
            self.setNeedsStatusBarAppearanceUpdate();
        }
    }

    pub(super) fn apply(&self, command: SystemChromeCommand) {
        match command {
            SystemChromeCommand::PreferredOrientations(orientations) => {
                self.set_orientations(orientation_mask(&orientations));
            }
            // iOS knows only shown and hidden.
            SystemChromeCommand::UiMode(SystemUiMode::Manual)
            | SystemChromeCommand::RestoreUiOverlays
            | SystemChromeCommand::SwitcherDescription(_) => {}
            SystemChromeCommand::ContentSensitivity(sensitivity) => {
                content_protection::apply(sensitivity);
            }
            SystemChromeCommand::UiMode(mode) => {
                let shown = mode == SystemUiMode::EdgeToEdge;
                self.show_bars(shown, shown);
            }
            SystemChromeCommand::UiOverlays(overlays) => self.show_bars(
                overlays.contains(&SystemUiOverlay::Top),
                overlays.contains(&SystemUiOverlay::Bottom),
            ),
        }
    }

    fn show_bars(&self, status_bar: bool, home_indicator: bool) {
        let ivars = self.ivars();
        if ivars.hides_status_bar.replace(!status_bar) == status_bar {
            self.setNeedsStatusBarAppearanceUpdate();
        }
        if ivars.hides_home_indicator.replace(!home_indicator) == home_indicator {
            self.setNeedsUpdateOfHomeIndicatorAutoHidden();
        }
    }

    fn set_orientations(&self, orientations: UIInterfaceOrientationMask) {
        let window = self.viewIfLoaded().and_then(|view| view.window());
        // UIKit ends an app whose controller supports none of the app's own
        // orientations. An iPhone app has no upside down unless it asks.
        let declared = UIApplication::sharedApplication(self.mtm())
            .supportedInterfaceOrientationsForWindow(window.as_deref());
        if !orientations.intersects(declared) {
            tracing::error!(
                "none of the preferred orientations is in UISupportedInterfaceOrientations"
            );
            return;
        }
        if self.ivars().orientations.replace(orientations) == orientations {
            return;
        }
        let scene = window.and_then(|window| window.windowScene());
        let Some(scene) = scene else { return };
        if available!(ios = 16.0) {
            let mtm = self.mtm();
            let preferences = UIWindowSceneGeometryPreferencesIOS::initWithInterfaceOrientations(
                mtm.alloc(),
                orientations,
            );
            let report = RcBlock::new(|error: NonNull<NSError>| {
                // SAFETY: UIKit passes a live error for the call.
                let error = unsafe { error.as_ref() };
                tracing::warn!("iOS did not rotate the app: {error}");
            });
            scene.requestGeometryUpdateWithPreferences_errorHandler(&preferences, Some(&report));
            self.setNeedsUpdateOfSupportedInterfaceOrientations();
            return;
        }
        // Before iOS 16 an app rotates by turning the device itself.
        #[allow(deprecated)]
        let current = scene.interfaceOrientation();
        if orientations.0 & (1 << current.0) != 0 {
            return;
        }
        #[allow(deprecated)]
        UIViewController::attemptRotationToDeviceOrientation(self.mtm());
        let turned = [
            UIInterfaceOrientation::Portrait,
            UIInterfaceOrientation::PortraitUpsideDown,
            UIInterfaceOrientation::LandscapeLeft,
            UIInterfaceOrientation::LandscapeRight,
        ]
        .into_iter()
        .find(|orientation| orientations.0 & (1 << orientation.0) != 0);
        if let Some(orientation) = turned {
            let device = UIDevice::currentDevice(self.mtm());
            let value = NSNumber::new_isize(orientation.0);
            // SAFETY: key-value coding of the property UIKit reads the
            // orientation from; it takes a number.
            let _: () = unsafe {
                msg_send![&*device, setValue: &*value, forKey: &*NSString::from_str("orientation")]
            };
        }
    }

    /// Offers the keys to the app and returns the presses it left to UIKit,
    /// which types with them.
    fn take_keys(&self, presses: &NSSet<UIPress>, down: bool) -> Option<Retained<NSSet<UIPress>>> {
        let mtm = self.mtm();
        let rest: Vec<Retained<UIPress>> = presses
            .iter()
            .filter(|press| {
                let Some(key) = press.key(mtm) else {
                    return true;
                };
                let event = keyboard_event(HardwareKey {
                    usage: key.keyCode().0,
                    characters: &key.characters().to_string(),
                    unmodified: &key.charactersIgnoringModifiers().to_string(),
                    modifiers: key.modifierFlags().0,
                    down,
                });
                let used = event.and_then(|event| {
                    with_shell(|shell| shell.engine.key(event, KeyboardInputSource::Physical))
                });
                used != Some(true)
            })
            .map(|press| press.retain())
            .collect();
        (!rest.is_empty()).then(|| NSSet::from_retained_slice(&rest))
    }
}

fn orientation_mask(orientations: &[DeviceOrientation]) -> UIInterfaceOrientationMask {
    if orientations.is_empty() {
        return UIInterfaceOrientationMask::All;
    }
    orientations
        .iter()
        .map(|orientation| match orientation {
            DeviceOrientation::PortraitUp => UIInterfaceOrientationMask::Portrait,
            DeviceOrientation::PortraitDown => UIInterfaceOrientationMask::PortraitUpsideDown,
            DeviceOrientation::LandscapeLeft => UIInterfaceOrientationMask::LandscapeLeft,
            DeviceOrientation::LandscapeRight => UIInterfaceOrientationMask::LandscapeRight,
        })
        .collect()
}
