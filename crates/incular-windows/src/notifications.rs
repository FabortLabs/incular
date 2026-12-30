//! Notifications as Windows shows and schedules them ("toasts").
//!
//! Windows wants to know who shows them. An app without an installer says so
//! in the user's part of the registry, with a class that Windows calls for
//! clicks. It starts the app for that if it does not run.

use crate::{
    links::write,
    toast::{Identity, response, tag, xml},
};
use incular_platform::{
    CapabilitySupport,
    device::{DeviceError, DeviceReply, spawn_blocking},
    notifications::{
        Capabilities, DeclaredApp, Notification, NotificationHost, deliver, install_host,
    },
    permissions::Permission,
};
use std::{
    sync::{Arc, OnceLock},
    time::{Duration, SystemTime, UNIX_EPOCH},
};
use windows::{
    Data::Xml::Dom::XmlDocument,
    Foundation::DateTime,
    UI::Notifications::{
        NotificationSetting, ScheduledToastNotification, ToastNotification,
        ToastNotificationManager, ToastNotifier,
    },
    Win32::{
        Foundation::{CLASS_E_NOAGGREGATION, E_POINTER},
        System::Com::{
            CLSCTX_LOCAL_SERVER, CoIncrementMTAUsage, CoRegisterClassObject, IClassFactory,
            IClassFactory_Impl, REGCLS_MULTIPLEUSE,
        },
        UI::Notifications::{
            INotificationActivationCallback, INotificationActivationCallback_Impl,
            NOTIFICATION_USER_INPUT_DATA,
        },
    },
    core::{BOOL, GUID, HSTRING, IUnknown, Interface, PCWSTR, Ref, implement},
};

/// All notifications of an app are in one group, as Windows finds one again
/// only by its group and tag.
const GROUP: &str = "incular";

pub(super) fn install(app: Option<&DeclaredApp>) {
    let program = std::env::current_exe().unwrap_or_default();
    let identity = Arc::new(Identity::new(app, &program));
    install_host(
        Capabilities::new(CapabilitySupport::Supported),
        WindowsNotifications(identity.clone()),
    );
    drop(spawn_blocking(move || {
        let registered = registered(&identity).and_then(|()| {
            listen(&GUID::from_u128(identity.activator)).map_err(|error| error.message())
        });
        if let Err(error) = registered {
            incular_core::console_error!("Incular: cannot hear of clicked notifications: {error}");
        }
        Ok(())
    }));
}

/// Registers the app before the first notification, which may be faster than the
/// app's start.
fn registered(identity: &Identity) -> Result<(), String> {
    static REGISTERED: OnceLock<Result<(), String>> = OnceLock::new();
    REGISTERED.get_or_init(|| register(identity)).clone()
}

/// Tells Windows about the app, and how to start it for a click.
fn register(identity: &Identity) -> Result<(), String> {
    let failed = |code| format!("Windows does not register the app (error {code})");
    let program = std::env::current_exe().map_err(|error| error.to_string())?;
    let class = format!("{{{:?}}}", GUID::from_u128(identity.activator));
    let key = format!(r"Software\Classes\AppUserModelId\{}", identity.id);
    write(&key, "DisplayName", &identity.name).map_err(failed)?;
    write(&key, "CustomActivator", &class).map_err(failed)?;
    write(
        &format!(r"Software\Classes\CLSID\{class}\LocalServer32"),
        "",
        &format!("\"{}\"", program.display()),
    )
    .map_err(failed)
}

/// Hears of clicks until the process ends. Windows calls on threads of its own,
/// which stay for as long as someone uses the multi-threaded apartment.
fn listen(class: &GUID) -> windows::core::Result<()> {
    let factory: IClassFactory = ActivatorFactory.into();
    // SAFETY: neither call borrows anything beyond itself. COM keeps the
    // factory, which may be used from any thread.
    unsafe {
        CoIncrementMTAUsage()?;
        CoRegisterClassObject(class, &factory, CLSCTX_LOCAL_SERVER, REGCLS_MULTIPLEUSE)?;
    }
    Ok(())
}

#[implement(INotificationActivationCallback)]
struct Activator;

impl INotificationActivationCallback_Impl for Activator_Impl {
    fn Activate(
        &self,
        _app: &PCWSTR,
        arguments: &PCWSTR,
        _inputs: *const NOTIFICATION_USER_INPUT_DATA,
        _count: u32,
    ) -> windows::core::Result<()> {
        if arguments.is_null() {
            return Ok(());
        }
        // SAFETY: Windows passes a string that ends with NUL and lives for the
        // call.
        let arguments = String::from_utf16_lossy(unsafe { arguments.as_wide() });
        if let Some(response) = response(&arguments) {
            deliver(&response);
        }
        Ok(())
    }
}

#[implement(IClassFactory)]
struct ActivatorFactory;

impl IClassFactory_Impl for ActivatorFactory_Impl {
    fn CreateInstance(
        &self,
        outer: Ref<'_, IUnknown>,
        interface: *const GUID,
        object: *mut *mut std::ffi::c_void,
    ) -> windows::core::Result<()> {
        if object.is_null() || interface.is_null() {
            return Err(E_POINTER.into());
        }
        // SAFETY: COM passes a place for one pointer.
        unsafe { *object = std::ptr::null_mut() };
        if outer.is_some() {
            return Err(CLASS_E_NOAGGREGATION.into());
        }
        let activator: INotificationActivationCallback = Activator.into();
        // SAFETY: both pointers were checked, and COM keeps to their types.
        unsafe { activator.query(interface, object) }.ok()
    }

    fn LockServer(&self, _lock: BOOL) -> windows::core::Result<()> {
        // The app runs for as long as it wants, with or without callers.
        Ok(())
    }
}

struct WindowsNotifications(Arc<Identity>);

impl NotificationHost for WindowsNotifications {
    fn show(&self, notification: Notification, reply: DeviceReply<()>) {
        let identity = self.0.clone();
        run(reply, move || show(&identity, &notification));
    }

    fn cancel(&self, id: Option<String>, reply: DeviceReply<()>) {
        let identity = self.0.clone();
        run(reply, move || {
            cancel(&identity, id.as_deref()).map_err(platform_error)
        });
    }
}

/// Windows answers through another process, which may take a moment.
fn run(reply: DeviceReply<()>, work: impl FnOnce() -> Result<(), DeviceError> + Send + 'static) {
    drop(spawn_blocking(move || {
        reply.send(work());
        Ok(())
    }));
}

fn notifier(identity: &Identity) -> windows::core::Result<ToastNotifier> {
    // `install` reports a failure. Windows may show them all the same.
    let _ = registered(identity);
    ToastNotificationManager::CreateToastNotifierWithId(&HSTRING::from(&identity.id))
}

fn show(identity: &Identity, notification: &Notification) -> Result<(), DeviceError> {
    let notifier = notifier(identity).map_err(platform_error)?;
    // Windows has no answer before the first notification of an app.
    if notifier
        .Setting()
        .is_ok_and(|setting| setting != NotificationSetting::Enabled)
    {
        return Err(DeviceError::PermissionDenied {
            permission: Permission::Notifications,
            can_ask_again: false,
        });
    }
    present(&notifier, notification).map_err(platform_error)
}

fn present(notifier: &ToastNotifier, notification: &Notification) -> windows::core::Result<()> {
    let (tag, group) = (HSTRING::from(&*tag(&notification.id)), HSTRING::from(GROUP));
    // They go once this one is in, which Windows may refuse.
    let replaced = scheduled(notifier, Some(&tag))?;
    let content = XmlDocument::new()?;
    content.LoadXml(&HSTRING::from(xml(notification)))?;
    // Windows refuses a time that has passed since the app's call.
    let soon = SystemTime::now() + Duration::from_secs(1);
    if let Some(at) = notification.at.filter(|at| *at > soon) {
        let toast =
            ScheduledToastNotification::CreateScheduledToastNotification(&content, date_time(at))?;
        toast.SetTag(&tag)?;
        toast.SetGroup(&group)?;
        notifier.AddToSchedule(&toast)?;
    } else {
        let toast = ToastNotification::CreateToastNotification(&content)?;
        toast.SetTag(&tag)?;
        toast.SetGroup(&group)?;
        notifier.Show(&toast)?;
    }
    unschedule(notifier, &replaced);
    Ok(())
}

fn cancel(identity: &Identity, id: Option<&str>) -> windows::core::Result<()> {
    let tag = id.map(|id| HSTRING::from(&*tag(id)));
    let notifier = notifier(identity)?;
    unschedule(&notifier, &scheduled(&notifier, tag.as_ref())?);
    let (history, app) = (
        ToastNotificationManager::History()?,
        HSTRING::from(&identity.id),
    );
    // These fail when nothing shows.
    let _ = match &tag {
        Some(tag) => history.RemoveGroupedTagWithId(tag, &HSTRING::from(GROUP), &app),
        None => history.ClearWithId(&app),
    };
    Ok(())
}

/// The notification `tag`, or all, of those to show later.
fn scheduled(
    notifier: &ToastNotifier,
    tag: Option<&HSTRING>,
) -> windows::core::Result<Vec<ScheduledToastNotification>> {
    Ok(notifier
        .GetScheduledToastNotifications()?
        .into_iter()
        .filter(|toast| tag.is_none_or(|tag| toast.Tag().is_ok_and(|other| other == *tag)))
        .collect())
}

fn unschedule(notifier: &ToastNotifier, toasts: &[ScheduledToastNotification]) {
    for toast in toasts {
        // Fails when its time came meanwhile.
        let _ = notifier.RemoveFromSchedule(toast);
    }
}

/// Windows counts tenths of a microsecond since 1601.
fn date_time(time: SystemTime) -> DateTime {
    const FROM_1601_TO_1970: i64 = 116_444_736_000_000_000;
    let since_1970 = time.duration_since(UNIX_EPOCH).unwrap_or_default();
    let ticks = i64::try_from(since_1970.as_nanos() / 100).unwrap_or(i64::MAX);
    DateTime {
        UniversalTime: FROM_1601_TO_1970.saturating_add(ticks),
    }
}

fn platform_error(error: windows::core::Error) -> DeviceError {
    DeviceError::Platform {
        code: i64::from(error.code().0),
        message: error.message(),
    }
}
