//! `NSSharingServicePicker`, the share menu.

use incular_platform::{
    CapabilitySupport,
    device::{DeviceError, DeviceReply, post_to_ui_thread, spawn_blocking},
    links::to_rfc3986,
    share::{Capabilities, Content, Outcome, install_host},
};
use objc2::{
    DefinedClass as _, MainThreadMarker, MainThreadOnly, define_class, msg_send,
    rc::Retained,
    runtime::{AnyObject, NSObject, NSObjectProtocol, ProtocolObject},
};
use objc2_app_kit::{
    NSApplication, NSSharingService, NSSharingServicePicker, NSSharingServicePickerDelegate,
};
use objc2_foundation::{NSArray, NSPoint, NSRect, NSRectEdge, NSSize, NSString, NSURL};
use std::{
    cell::{Cell, RefCell},
    path::PathBuf,
};

thread_local! {
    /// The menu on screen, which holds its delegate weakly.
    static OPEN: RefCell<Option<(Retained<NSSharingServicePicker>, Retained<Delegate>)>> =
        const { RefCell::new(None) };
}

struct State {
    title: Option<Retained<NSString>>,
    reply: Cell<Option<DeviceReply<Outcome>>>,
}

define_class!(
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "IncularShareDelegate"]
    #[ivars = State]
    struct Delegate;

    unsafe impl NSObjectProtocol for Delegate {}

    unsafe impl NSSharingServicePickerDelegate for Delegate {
        #[unsafe(method(sharingServicePicker:didChooseSharingService:))]
        fn chosen(&self, _picker: &NSSharingServicePicker, service: Option<&NSSharingService>) {
            if let (Some(service), Some(title)) = (service, &self.ivars().title) {
                service.setSubject(Some(title));
            }
            if let Some(reply) = self.ivars().reply.take() {
                reply.send(Ok(if service.is_some() {
                    Outcome::Shared
                } else {
                    Outcome::Cancelled
                }));
            }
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
    let view = MainThreadMarker::new().and_then(|mtm| {
        let application = NSApplication::sharedApplication(mtm);
        let window = application
            .keyWindow()
            .or_else(|| application.mainWindow())?;
        Some((mtm, window.contentView()?, window))
    });
    let Some((mtm, view, window)) = view else {
        return reply.send(Err(DeviceError::Unavailable));
    };
    let delegate = Delegate::alloc(mtm).set_ivars(State {
        title: content.title.as_deref().map(NSString::from_str),
        reply: Cell::new(Some(reply)),
    });
    // SAFETY: `NSObject`'s initializer.
    let delegate: Retained<Delegate> = unsafe { msg_send![super(delegate), init] };
    let items = NSArray::from_retained_slice(&items(content, paths));
    // SAFETY: strings and addresses are items that every service knows.
    let picker = unsafe { NSSharingServicePicker::initWithItems(mtm.alloc(), &items) };
    picker.setDelegate(Some(ProtocolObject::from_ref(&*delegate)));
    // An earlier one that is still open answers that it was stopped.
    OPEN.set(Some((picker.clone(), delegate)));
    // Beside the pointer, where the user just clicked.
    let pointer = view.convertPoint_fromView(window.mouseLocationOutsideOfEventStream(), None);
    picker.showRelativeToRect_ofView_preferredEdge(
        NSRect::new(NSPoint::new(pointer.x, pointer.y), NSSize::new(1.0, 1.0)),
        &view,
        NSRectEdge::MinY,
    );
}

fn items(content: &Content, paths: &[PathBuf]) -> Vec<Retained<AnyObject>> {
    let text = content.text.as_ref().map(|text| NSString::from_str(text));
    let link = content
        .link
        .as_ref()
        .and_then(|link| NSURL::URLWithString(&NSString::from_str(&to_rfc3986(link))));
    let files = paths
        .iter()
        .map(|path| NSURL::fileURLWithPath(&NSString::from_str(&path.to_string_lossy())));
    text.map(|text| text.into_super().into_super())
        .into_iter()
        .chain(
            link.into_iter()
                .chain(files)
                .map(|url| url.into_super().into_super()),
        )
        .collect()
}
