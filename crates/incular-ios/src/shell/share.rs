//! `UIActivityViewController`, the share sheet.

use super::front_controller;
use block2::RcBlock;
use incular_platform::{
    CapabilitySupport,
    device::{DeviceError, DeviceReply, post_to_ui_thread, spawn_blocking},
    links::to_rfc3986,
    share::{Capabilities, Content, Outcome, install_host},
};
use objc2::{
    DefinedClass as _, MainThreadOnly, define_class, msg_send,
    rc::Retained,
    runtime::{AnyObject, Bool, NSObject, NSObjectProtocol},
};
use objc2_core_foundation::{CGPoint, CGRect, CGSize};
use objc2_foundation::{MainThreadMarker, NSArray, NSError, NSString, NSURL};
use objc2_ui_kit::{
    UIActivityItemSource, UIActivityType, UIActivityViewController, UIPopoverArrowDirection,
};
use std::{cell::Cell, path::PathBuf, rc::Rc};

define_class!(
    /// An item and the title of all of them.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "IncularTitledItem"]
    #[ivars = (Retained<AnyObject>, Retained<NSString>)]
    struct TitledItem;

    unsafe impl NSObjectProtocol for TitledItem {}

    unsafe impl UIActivityItemSource for TitledItem {
        #[unsafe(method_id(activityViewControllerPlaceholderItem:))]
        fn placeholder(&self, _sheet: &UIActivityViewController) -> Retained<AnyObject> {
            self.ivars().0.clone()
        }

        #[unsafe(method_id(activityViewController:itemForActivityType:))]
        fn item(
            &self,
            _sheet: &UIActivityViewController,
            _activity: Option<&UIActivityType>,
        ) -> Option<Retained<AnyObject>> {
            Some(self.ivars().0.clone())
        }

        #[unsafe(method_id(activityViewController:subjectForActivityType:))]
        fn subject(
            &self,
            _sheet: &UIActivityViewController,
            _activity: Option<&UIActivityType>,
        ) -> Retained<NSString> {
            self.ivars().1.clone()
        }
    }
);

pub(super) fn install() {
    let supported = CapabilitySupport::Supported;
    install_host(Capabilities::new(supported, supported), |content, reply| {
        drop(spawn_blocking(move || {
            match content.paths_in(&std::env::temp_dir().join("incular-share")) {
                Ok(paths) => post_to_ui_thread(move || open(&content, &paths, reply)),
                Err(error) => reply.send(Err(error)),
            }
            Ok(())
        }));
    });
}

fn open(content: &Content, paths: &[PathBuf], reply: DeviceReply<Outcome>) {
    let (Some(mtm), Some(front)) = (MainThreadMarker::new(), front_controller()) else {
        return reply.send(Err(DeviceError::Unavailable));
    };
    let items = NSArray::from_retained_slice(&items(mtm, content, paths));
    // SAFETY: strings and addresses are items that every activity knows.
    let sheet = unsafe {
        UIActivityViewController::initWithActivityItems_applicationActivities(
            mtm.alloc(),
            &items,
            None,
        )
    };
    let reply = Rc::new(Cell::new(Some(reply)));
    let unsent = reply.clone();
    let closed = RcBlock::new(
        move |activity: *mut UIActivityType,
              completed: Bool,
              _items: *mut NSArray,
              error: *mut NSError| {
            // An activity that the user left leads back to the sheet.
            if !completed.as_bool() && error.is_null() && !activity.is_null() {
                return;
            }
            let Some(reply) = reply.take() else { return };
            // SAFETY: UIKit passes a live error or null.
            reply.send(match unsafe { error.as_ref() } {
                Some(error) => Err(DeviceError::Platform {
                    code: error.code() as i64,
                    message: error.localizedDescription().to_string(),
                }),
                None if completed.as_bool() => Ok(Outcome::Shared),
                None => Ok(Outcome::Cancelled),
            });
        },
    );
    // SAFETY: a live block, which the sheet copies.
    unsafe { sheet.setCompletionWithItemsHandler(RcBlock::as_ptr(&closed)) };
    // An iPad wants a place for the sheet. This is the middle, without an arrow.
    if let Some(popover) = sheet.popoverPresentationController()
        && let Some(view) = front.view()
    {
        let size = view.bounds().size;
        let middle = CGPoint::new(size.width / 2.0, size.height / 2.0);
        popover.setSourceView(Some(&view));
        popover.setSourceRect(CGRect::new(middle, CGSize::ZERO));
        popover.setPermittedArrowDirections(UIPopoverArrowDirection::empty());
    }
    front.presentViewController_animated_completion(&sheet, true, None);
    // UIKit only logs that it refused, such as while another one still closes.
    if sheet.presentingViewController().is_none()
        && let Some(reply) = unsent.take()
    {
        reply.send(Err(DeviceError::Unavailable));
    }
}

fn items(mtm: MainThreadMarker, content: &Content, paths: &[PathBuf]) -> Vec<Retained<AnyObject>> {
    let text = content.text.as_ref().map(|text| NSString::from_str(text));
    let link = content
        .link
        .as_ref()
        .and_then(|link| NSURL::URLWithString(&NSString::from_str(&to_rfc3986(link))));
    let files = paths
        .iter()
        .map(|path| NSURL::fileURLWithPath(&NSString::from_str(&path.to_string_lossy())));
    let mut items: Vec<Retained<AnyObject>> = text
        .map(|text| text.into_super().into_super())
        .into_iter()
        .chain(
            link.into_iter()
                .chain(files)
                .map(|url| url.into_super().into_super()),
        )
        .collect();
    // UIKit asks the items for the subject of a mail.
    if let Some(title) = &content.title {
        let parts = (items[0].clone(), NSString::from_str(title));
        let item = TitledItem::alloc(mtm).set_ivars(parts);
        // SAFETY: `NSObject`'s initializer.
        let item: Retained<TitledItem> = unsafe { msg_send![super(item), init] };
        items[0] = item.into_super().into_super();
    }
    items
}
