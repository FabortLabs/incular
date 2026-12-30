//! The notifications of iOS and macOS, through their notification center.

use crate::apple_permissions::check_declared;
use incular_platform::{
    CapabilitySupport,
    device::DeviceReply,
    notifications::{Capabilities, Notification, NotificationHost, install_host},
    permissions::Permission,
};

/// Shows the application's notifications and hears of the ones the user taps.
/// Call it on the main thread before the app has finished launching, or the tap
/// that started the app is lost.
pub fn install_notifications() {
    #[cfg(feature = "permission-notifications")]
    if check_declared(Permission::Notifications).is_ok() {
        center::listen();
    }
    install_host(Capabilities::new(CapabilitySupport::Supported), Host);
}

struct Host;

impl NotificationHost for Host {
    fn show(&self, notification: Notification, reply: DeviceReply<()>) {
        match check_declared(Permission::Notifications) {
            #[cfg(feature = "permission-notifications")]
            Ok(()) => center::show(&notification, reply),
            #[cfg(not(feature = "permission-notifications"))]
            Ok(()) => drop((notification, reply)),
            Err(error) => reply.send(Err(error)),
        }
    }

    fn cancel(&self, id: Option<String>, reply: DeviceReply<()>) {
        let done = check_declared(Permission::Notifications);
        #[cfg(feature = "permission-notifications")]
        if done.is_ok() {
            center::cancel(id.as_deref());
        }
        #[cfg(not(feature = "permission-notifications"))]
        drop(id);
        reply.send(done);
    }
}

/// The center ends a process that is not in an app bundle, which
/// `check_declared` rules out.
#[cfg(feature = "permission-notifications")]
mod center {
    use super::{DeviceReply, Notification};
    use block2::{DynBlock, RcBlock};
    use incular_core::time::SystemTime;
    use incular_platform::{
        device::DeviceError,
        notifications::{Response, deliver},
    };
    use objc2::{
        AnyThread, define_class, msg_send,
        rc::Retained,
        runtime::{NSObject, NSObjectProtocol, ProtocolObject},
    };
    use objc2_foundation::{NSArray, NSDictionary, NSError, NSSet, NSString};
    use objc2_user_notifications::{
        UNMutableNotificationContent, UNNotification, UNNotificationAction,
        UNNotificationActionOptions, UNNotificationCategory, UNNotificationCategoryOptions,
        UNNotificationDefaultActionIdentifier, UNNotificationDismissActionIdentifier,
        UNNotificationPresentationOptions, UNNotificationRequest, UNNotificationResponse,
        UNNotificationSound, UNTimeIntervalNotificationTrigger, UNUserNotificationCenter,
        UNUserNotificationCenterDelegate,
    };
    use std::{cell::Cell, ptr::NonNull};

    /// Where a notification keeps its response to a tap, as JSON.
    const RESPONSE: &str = "incular";

    define_class!(
        #[unsafe(super(NSObject))]
        #[name = "IncularNotificationDelegate"]
        struct Delegate;

        unsafe impl NSObjectProtocol for Delegate {}

        unsafe impl UNUserNotificationCenterDelegate for Delegate {
            /// Without this, nothing shows while the app is in front.
            #[unsafe(method(userNotificationCenter:willPresentNotification:withCompletionHandler:))]
            fn will_present(
                &self,
                _center: &UNUserNotificationCenter,
                _notification: &UNNotification,
                done: &DynBlock<dyn Fn(UNNotificationPresentationOptions)>,
            ) {
                let shown = if objc2::available!(ios = 14.0, macos = 11.0) {
                    UNNotificationPresentationOptions::Banner
                        | UNNotificationPresentationOptions::List
                } else {
                    // What it was before it became two.
                    #[allow(deprecated)]
                    UNNotificationPresentationOptions::Alert
                };
                done.call((shown | UNNotificationPresentationOptions::Sound,));
            }

            #[unsafe(method(userNotificationCenter:didReceiveNotificationResponse:withCompletionHandler:))]
            fn did_receive(
                &self,
                _center: &UNUserNotificationCenter,
                response: &UNNotificationResponse,
                done: &DynBlock<dyn Fn()>,
            ) {
                if let Some(response) = read(response) {
                    deliver(&response);
                }
                done.call(());
            }
        }
    );

    /// The center holds its delegate weakly, so this one is never released.
    pub(super) fn listen() {
        // SAFETY: a plain `NSObject` subclass without ivars.
        let delegate: Retained<Delegate> = unsafe { msg_send![Delegate::alloc(), init] };
        // SAFETY: the reference is leaked, so the object lives on.
        let delegate: &'static Delegate = unsafe { &*Retained::into_raw(delegate) };
        UNUserNotificationCenter::currentNotificationCenter()
            .setDelegate(Some(ProtocolObject::from_ref(delegate)));
    }

    /// `None` when the user only dismissed it, or for a notification that is
    /// not Incular's.
    fn read(response: &UNNotificationResponse) -> Option<Response> {
        let action = response.actionIdentifier();
        // SAFETY: constant strings of UserNotifications.
        let (tap, dismiss) = unsafe {
            (
                UNNotificationDefaultActionIdentifier,
                UNNotificationDismissActionIdentifier,
            )
        };
        if *action == *dismiss {
            return None;
        }
        let info = response.notification().request().content().userInfo();
        let kept = info.objectForKey(&NSString::from_str(RESPONSE))?;
        let mut kept = Response::from_json(&kept.downcast::<NSString>().ok()?.to_string())?;
        if *action != *tap {
            kept.action = Some(action.to_string());
            kept.link = None;
        }
        Some(kept)
    }

    pub(super) fn show(notification: &Notification, reply: DeviceReply<()>) {
        let content = UNMutableNotificationContent::new();
        content.setTitle(&NSString::from_str(&notification.title));
        content.setBody(&NSString::from_str(&notification.body));
        if !notification.silent {
            content.setSound(Some(&UNNotificationSound::defaultSound()));
        }
        let response = NSString::from_str(&notification.response(None).to_json());
        let info = NSDictionary::from_slices(&[&*NSString::from_str(RESPONSE)], &[&*response]);
        // SAFETY: a dictionary of strings is a property list, as this needs.
        unsafe { content.setUserInfo(info.cast_unchecked()) };
        let category = (!notification.actions.is_empty()).then(|| category(notification));
        if let Some(category) = &category {
            content.setCategoryIdentifier(&category.identifier());
        }
        let delay = notification
            .at
            .and_then(|time| time.duration_since(SystemTime::now()).ok());
        // The center throws for a delay of 0.
        let trigger = delay.filter(|delay| !delay.is_zero()).map(|delay| {
            UNTimeIntervalNotificationTrigger::triggerWithTimeInterval_repeats(
                delay.as_secs_f64(),
                false,
            )
        });
        let request = UNNotificationRequest::requestWithIdentifier_content_trigger(
            &NSString::from_str(&notification.id),
            &content,
            trigger.as_deref().map(|trigger| &**trigger),
        );
        match category {
            Some(category) => add_with_category(category, request, reply),
            None => add(&request, reply),
        }
    }

    fn add(request: &UNNotificationRequest, reply: DeviceReply<()>) {
        let reply = Cell::new(Some(reply));
        let added = RcBlock::new(move |error: *mut NSError| {
            // SAFETY: null or a live error.
            let result = match unsafe { error.as_ref() } {
                Some(error) => Err(DeviceError::Platform {
                    code: i64::try_from(error.code()).unwrap_or(-1),
                    message: error.localizedDescription().to_string(),
                }),
                None => Ok(()),
            };
            if let Some(reply) = reply.take() {
                reply.send(result);
            }
        });
        UNUserNotificationCenter::currentNotificationCenter()
            .addNotificationRequest_withCompletionHandler(request, Some(&added));
    }

    /// Buttons belong to a category that the center must know first. The ones
    /// it has stay: notifications that wait or are on screen use them.
    fn add_with_category(
        category: Retained<UNNotificationCategory>,
        request: Retained<UNNotificationRequest>,
        reply: DeviceReply<()>,
    ) {
        let reply = Cell::new(Some(reply));
        let read = RcBlock::new(move |known: NonNull<NSSet<UNNotificationCategory>>| {
            let Some(reply) = reply.take() else {
                return;
            };
            // SAFETY: the center passes a live set.
            let known = unsafe { known.as_ref() };
            if known.containsObject(&category) {
                return add(&request, reply);
            }
            let center = UNUserNotificationCenter::currentNotificationCenter();
            center.setNotificationCategories(&known.setByAddingObject(&category));
            // The center registers them in the background. It answers this
            // after it did, or the first notification would lack its buttons.
            let reply = Cell::new(Some(reply));
            let request = request.clone();
            let registered = RcBlock::new(move |_: NonNull<NSSet<UNNotificationCategory>>| {
                if let Some(reply) = reply.take() {
                    add(&request, reply);
                }
            });
            center.getNotificationCategoriesWithCompletionHandler(&registered);
        });
        UNUserNotificationCenter::currentNotificationCenter()
            .getNotificationCategoriesWithCompletionHandler(&read);
    }

    /// One for each set of buttons, named after them.
    fn category(notification: &Notification) -> Retained<UNNotificationCategory> {
        let actions = notification.actions.iter().map(|action| {
            UNNotificationAction::actionWithIdentifier_title_options(
                &NSString::from_str(&action.id),
                &NSString::from_str(&action.label),
                UNNotificationActionOptions::Foreground,
            )
        });
        UNNotificationCategory::categoryWithIdentifier_actions_intentIdentifiers_options(
            &NSString::from_str(&format!("{:?}", notification.actions)),
            &NSArray::from_retained_slice(&actions.collect::<Vec<_>>()),
            &NSArray::new(),
            UNNotificationCategoryOptions::empty(),
        )
    }

    pub(super) fn cancel(id: Option<&str>) {
        let center = UNUserNotificationCenter::currentNotificationCenter();
        if let Some(id) = id {
            let ids = NSArray::from_retained_slice(&[NSString::from_str(id)]);
            center.removePendingNotificationRequestsWithIdentifiers(&ids);
            center.removeDeliveredNotificationsWithIdentifiers(&ids);
        } else {
            center.removeAllPendingNotificationRequests();
            center.removeAllDeliveredNotifications();
        }
    }
}
