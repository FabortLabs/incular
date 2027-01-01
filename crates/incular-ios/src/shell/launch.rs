//! The launch screen, kept over the app until its first frame, after
//! Flutter's `FlutterViewController.splashScreenView`.
//!
//! iOS takes its own launch screen away as soon as the window shows, when the
//! Metal view under it is still empty.

use objc2::{MainThreadOnly, rc::Retained, runtime::AnyObject};
use objc2_foundation::{MainThreadMarker, NSBundle, NSDictionary, NSString, ns_string};
use objc2_ui_kit::{
    UIColor, UIImage, UIImageView, UIView, UIViewAutoresizing, UIViewContentMode, UIWindow,
};
use std::cell::RefCell;

thread_local! {
    static COVER: RefCell<Option<Retained<UIView>>> = const { RefCell::new(None) };
}

/// Shows the app's launch screen in front of what `window` holds.
pub(super) fn cover(window: &UIWindow, mtm: MainThreadMarker) {
    let cover = launch_screen(mtm);
    lay_over(&cover, window);
    cover.setUserInteractionEnabled(false);
    if let Some(earlier) = COVER.replace(Some(cover)) {
        earlier.removeFromSuperview();
    }
}

/// Puts `cover` in front of all that `window` holds.
pub(super) fn lay_over(cover: &UIView, window: &UIWindow) {
    cover.setFrame(window.bounds());
    cover.setAutoresizingMask(
        UIViewAutoresizing::FlexibleWidth | UIViewAutoresizing::FlexibleHeight,
    );
    window.addSubview(cover);
}

/// The app has something to show.
pub(super) fn uncover() {
    if let Some(cover) = COVER.take() {
        cover.removeFromSuperview();
    }
}

/// The launch screen `UILaunchScreen` describes: a color, and maybe an image
/// in the middle.
pub(super) fn launch_screen(mtm: MainThreadMarker) -> Retained<UIView> {
    let screen = NSBundle::mainBundle()
        .objectForInfoDictionaryKey(ns_string!("UILaunchScreen"))
        .and_then(|value| value.downcast::<NSDictionary>().ok());
    let named = |key: &NSString| -> Option<Retained<NSString>> {
        let value: Retained<AnyObject> = screen.as_ref()?.objectForKey(key)?;
        value.downcast().ok()
    };
    let view = UIImageView::initWithImage(
        UIImageView::alloc(mtm),
        named(ns_string!("UIImageName"))
            .and_then(|name| UIImage::imageNamed(&name))
            .as_deref(),
    );
    view.setContentMode(UIViewContentMode::Center);
    let color = named(ns_string!("UIColorName"))
        .and_then(|name| UIColor::colorNamed(&name))
        .unwrap_or_else(UIColor::systemBackgroundColor);
    view.setBackgroundColor(Some(&color));
    Retained::into_super(view)
}
