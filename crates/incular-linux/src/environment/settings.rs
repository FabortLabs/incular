use super::{Inner, publish_change, spawn_watch};
use ashpd::desktop::settings::Settings;
use futures_util::StreamExt;
use std::{
    path::{Path, PathBuf},
    process::Stdio,
    sync::{Arc, Weak, atomic::Ordering},
    time::Duration,
};
use tokio::{
    io::{AsyncBufReadExt, BufReader},
    process::Command,
    time::timeout,
};
use zbus::{Connection, Proxy, fdo::DBusProxy, names::BusName};

const APPEARANCE: &str = "org.freedesktop.appearance";
const INTERFACE: &str = "org.gnome.desktop.interface";
const A11Y_INTERFACE: &str = "org.gnome.desktop.a11y.interface";
const A11Y_APPLICATIONS: &str = "org.gnome.desktop.a11y.applications";
const A11Y_BUS: &str = "org.a11y.Bus";
const A11Y_PATH: &str = "/org/a11y/bus";
const A11Y_STATUS: &str = "org.a11y.Status";
const READER_PROPERTY: &str = "ScreenReaderEnabled";
const READER_KEY: &str = "screen-reader-enabled";
const MOTION_KEY: &str = "reduced-motion";
const ANIMATIONS_KEY: &str = "enable-animations";
const CLOCK_KEY: &str = "clock-format";
const REQUEST_LIMIT: Duration = Duration::from_secs(3);

#[derive(Default)]
pub(super) struct Sources {
    portal: Portal,
    atspi_reader: Option<bool>,
    direct_reader: Option<bool>,
    direct_motion: Option<bool>,
}

#[derive(Default)]
struct Portal {
    clock: Option<bool>,
    contrast: Option<bool>,
    motion: Option<bool>,
    gnome_motion: Option<bool>,
    animations: Option<bool>,
    reader: Option<bool>,
}

impl Sources {
    fn motion(&self) -> Option<bool> {
        self.portal
            .motion
            .or(self.portal.gnome_motion)
            .or(self.portal.animations.map(|enabled| !enabled))
            .or(self.direct_motion)
    }

    fn reader(&self) -> Option<bool> {
        self.atspi_reader
            .or(self.portal.reader)
            .or(self.direct_reader)
    }

    fn apply(&self, preferences: &mut incular_platform::SystemEnvironmentPreferences) -> bool {
        let next = (
            self.portal.clock,
            self.portal.contrast,
            self.motion(),
            self.reader(),
        );
        let old = (
            preferences.always_use_24_hour_format,
            preferences.high_contrast,
            preferences.reduced_motion,
            preferences.accessible_navigation,
        );
        if old == next {
            return false;
        }
        (
            preferences.always_use_24_hour_format,
            preferences.high_contrast,
            preferences.reduced_motion,
            preferences.accessible_navigation,
        ) = next;
        true
    }
}

fn update(state: &Weak<Inner>, wake: &dyn Fn(), change: impl FnOnce(&mut Sources)) {
    let Some(inner) = state.upgrade() else {
        return;
    };
    let changed = {
        let mut sources = inner.sources.lock().expect("Linux setting sources");
        change(&mut sources);
        sources.apply(
            &mut inner
                .preferences
                .write()
                .expect("Linux environment preferences"),
        )
    };
    publish_change(&inner, changed, wake);
}

fn clock(value: &str) -> Option<bool> {
    match value {
        "24h" => Some(true),
        "12h" => Some(false),
        _ => None,
    }
}

fn standard_flag(value: u32) -> Option<bool> {
    match value {
        0 => Some(false),
        1 => Some(true),
        _ => None,
    }
}

fn gnome_motion(value: &str) -> Option<bool> {
    match value {
        "reduce" => Some(true),
        "no-preference" => Some(false),
        _ => None,
    }
}

async fn read_portal(settings: &Settings) -> Portal {
    // Read only the keys we expose. Subscribe first in watch_portal so a
    // concurrent update remains queued while this initial snapshot arrives.
    let (clock_value, contrast, motion, gnome, animations, reader) = tokio::join!(
        timeout(REQUEST_LIMIT, settings.read::<String>(INTERFACE, CLOCK_KEY)),
        timeout(REQUEST_LIMIT, settings.read::<u32>(APPEARANCE, "contrast")),
        timeout(REQUEST_LIMIT, settings.read::<u32>(APPEARANCE, MOTION_KEY)),
        timeout(
            REQUEST_LIMIT,
            settings.read::<String>(A11Y_INTERFACE, MOTION_KEY)
        ),
        timeout(
            REQUEST_LIMIT,
            settings.read::<bool>(INTERFACE, ANIMATIONS_KEY)
        ),
        timeout(
            REQUEST_LIMIT,
            settings.read::<bool>(A11Y_APPLICATIONS, READER_KEY)
        ),
    );
    Portal {
        clock: clock_value
            .ok()
            .and_then(Result::ok)
            .as_deref()
            .and_then(clock),
        contrast: contrast.ok().and_then(Result::ok).and_then(standard_flag),
        motion: motion.ok().and_then(Result::ok).and_then(standard_flag),
        gnome_motion: gnome
            .ok()
            .and_then(Result::ok)
            .as_deref()
            .and_then(gnome_motion),
        animations: animations.ok().and_then(Result::ok),
        reader: reader.ok().and_then(Result::ok),
    }
}

pub(super) async fn watch_portal(state: Weak<Inner>, wake: Arc<dyn Fn() + Send + Sync>) {
    let Ok(Ok(settings)) = timeout(REQUEST_LIMIT, Settings::new()).await else {
        maybe_fallback(&state, &wake, Fallback::Motion);
        return;
    };
    watch_portal_settings(state, wake, settings).await;
}

async fn watch_portal_settings(
    state: Weak<Inner>,
    wake: Arc<dyn Fn() + Send + Sync>,
    settings: Settings,
) {
    // Each D-Bus match names the namespace and key; unrelated host settings
    // are not copied into this provider.
    let streams = tokio::try_join!(
        settings.receive_setting_changed_with_args::<String>(INTERFACE, CLOCK_KEY),
        settings.receive_setting_changed_with_args::<u32>(APPEARANCE, "contrast"),
        settings.receive_setting_changed_with_args::<u32>(APPEARANCE, MOTION_KEY),
        settings.receive_setting_changed_with_args::<String>(A11Y_INTERFACE, MOTION_KEY),
        settings.receive_setting_changed_with_args::<bool>(INTERFACE, ANIMATIONS_KEY),
        settings.receive_setting_changed_with_args::<bool>(A11Y_APPLICATIONS, READER_KEY),
    );
    let owners = settings.receive_owner_changed().await;
    let initial = read_portal(&settings).await;
    update(&state, wake.as_ref(), |sources| sources.portal = initial);
    maybe_fallback(&state, &wake, Fallback::Motion);
    let Ok((
        clock_changes,
        contrast_changes,
        motion_changes,
        gnome_changes,
        animation_changes,
        reader_changes,
    )) = streams
    else {
        return;
    };
    let Ok(owners) = owners else {
        return;
    };
    tokio::pin!(
        clock_changes,
        contrast_changes,
        motion_changes,
        gnome_changes,
        animation_changes,
        reader_changes,
        owners
    );
    loop {
        tokio::select! {
            value = clock_changes.next() => {
                let Some(value) = value else { break; };
                update(&state, wake.as_ref(), |s| s.portal.clock = value.ok().as_deref().and_then(clock));
            }
            value = contrast_changes.next() => {
                let Some(value) = value else { break; };
                update(&state, wake.as_ref(), |s| s.portal.contrast = value.ok().and_then(standard_flag));
            }
            value = motion_changes.next() => {
                let Some(value) = value else { break; };
                update(&state, wake.as_ref(), |s| s.portal.motion = value.ok().and_then(standard_flag));
            }
            value = gnome_changes.next() => {
                let Some(value) = value else { break; };
                update(&state, wake.as_ref(), |s| s.portal.gnome_motion = value.ok().as_deref().and_then(gnome_motion));
            }
            value = animation_changes.next() => {
                let Some(value) = value else { break; };
                update(&state, wake.as_ref(), |s| s.portal.animations = value.ok());
            }
            value = reader_changes.next() => {
                let Some(value) = value else { break; };
                update(&state, wake.as_ref(), |s| s.portal.reader = value.ok());
                maybe_fallback(&state, &wake, Fallback::Reader);
            }
            owner = owners.next() => {
                let Some(owner) = owner else { break; };
                let values = if owner.is_some() { read_portal(&settings).await } else { Portal::default() };
                update(&state, wake.as_ref(), |s| s.portal = values);
                maybe_fallback(&state, &wake, Fallback::Reader);
            }
        }
        maybe_fallback(&state, &wake, Fallback::Motion);
    }
    update(&state, wake.as_ref(), |s| s.portal = Portal::default());
    maybe_fallback(&state, &wake, Fallback::Motion);
    maybe_fallback(&state, &wake, Fallback::Reader);
}

pub(super) async fn watch_reader(state: Weak<Inner>, wake: Arc<dyn Fn() + Send + Sync>) {
    // Older AT-SPI exposes the reported screen-reader flag. 2.62 removed
    // ScreenReaderEnabled; do not substitute the generic IsEnabled property.
    // Ask the bus for this one service's owner, then read its unique address
    // so an absent reader/bus is not activated by a well-known-name call.
    let Ok(Ok(connection)) = timeout(REQUEST_LIMIT, Connection::session()).await else {
        maybe_fallback(&state, &wake, Fallback::Reader);
        return;
    };
    watch_reader_connection(state, wake, connection).await;
}

async fn watch_reader_connection(
    state: Weak<Inner>,
    wake: Arc<dyn Fn() + Send + Sync>,
    connection: Connection,
) {
    let Ok(dbus) = DBusProxy::new(&connection).await else {
        maybe_fallback(&state, &wake, Fallback::Reader);
        return;
    };
    let Ok(name) = BusName::try_from(A11Y_BUS) else {
        return;
    };
    let Ok(mut owners) = dbus
        .receive_name_owner_changed_with_args(&[(0, A11Y_BUS)])
        .await
    else {
        maybe_fallback(&state, &wake, Fallback::Reader);
        return;
    };
    loop {
        if let Ok(Ok(owner)) = timeout(REQUEST_LIMIT, dbus.get_name_owner(name.clone())).await
            && let Ok(proxy) = Proxy::new(&connection, owner.as_str(), A11Y_PATH, A11Y_STATUS).await
        {
            let mut changes = proxy
                .receive_property_changed::<bool>(READER_PROPERTY)
                .await;
            let value = timeout(REQUEST_LIMIT, proxy.get_property::<bool>(READER_PROPERTY))
                .await
                .ok()
                .and_then(Result::ok);
            update(&state, wake.as_ref(), |s| s.atspi_reader = value);
            maybe_fallback(&state, &wake, Fallback::Reader);
            loop {
                tokio::select! {
                    change = changes.next() => {
                        let Some(change) = change else {
                            // A stopped property stream is no longer
                            // a live source. Wait for a service owner
                            // change before attempting another proxy.
                            update(&state, wake.as_ref(), |s| s.atspi_reader = None);
                            maybe_fallback(&state, &wake, Fallback::Reader);
                            if owners.next().await.is_none() { return; }
                            break;
                        };
                        let value = timeout(REQUEST_LIMIT, change.get()).await.ok().and_then(Result::ok);
                        update(&state, wake.as_ref(), |s| s.atspi_reader = value);
                        maybe_fallback(&state, &wake, Fallback::Reader);
                    }
                    owner = owners.next() => {
                        if owner.is_none() {
                            update(&state, wake.as_ref(), |s| s.atspi_reader = None);
                            return;
                        }
                        break;
                    }
                }
            }
            update(&state, wake.as_ref(), |s| s.atspi_reader = None);
            maybe_fallback(&state, &wake, Fallback::Reader);
            continue;
        }
        update(&state, wake.as_ref(), |s| s.atspi_reader = None);
        maybe_fallback(&state, &wake, Fallback::Reader);
        if owners.next().await.is_none() {
            break;
        }
    }
}

#[derive(Clone, Copy)]
enum Fallback {
    Motion,
    Reader,
}

pub(super) fn gnome_session() -> bool {
    std::env::var("XDG_CURRENT_DESKTOP").is_ok_and(|desktop| {
        desktop.split(':').any(|part| {
            part.eq_ignore_ascii_case("GNOME") || part.eq_ignore_ascii_case("GNOME-Classic")
        })
    })
}

fn gsettings_path() -> Option<PathBuf> {
    // Known system installations, never an arbitrary executable from PATH.
    [
        "/usr/bin/gsettings",
        "/bin/gsettings",
        "/run/current-system/sw/bin/gsettings",
    ]
    .into_iter()
    .map(PathBuf::from)
    .find(|path| path.is_file())
}

fn maybe_fallback(state: &Weak<Inner>, wake: &Arc<dyn Fn() + Send + Sync>, kind: Fallback) {
    let Some(inner) = state.upgrade() else {
        return;
    };
    let (started, present) = {
        let sources = inner.sources.lock().expect("Linux setting sources");
        match kind {
            Fallback::Motion => (&inner.motion_fallback_started, sources.motion().is_some()),
            Fallback::Reader => (&inner.reader_fallback_started, sources.reader().is_some()),
        }
    };
    if present || started.load(Ordering::Acquire) || !inner.gnome_direct_settings {
        return;
    }
    let Some(path) = gsettings_path() else {
        return;
    };
    if started.swap(true, Ordering::AcqRel) {
        return;
    }
    spawn_watch(
        &inner,
        &incular_runtime::TokioHandle::current(),
        watch_gsettings(state.clone(), wake.clone(), path, kind),
    );
}

#[derive(Clone, Copy)]
struct GnomeKey {
    schema: &'static str,
    key: &'static str,
    decode: fn(&str) -> Option<bool>,
}

fn bool_setting(value: &str) -> Option<bool> {
    match value.trim() {
        "true" => Some(true),
        "false" => Some(false),
        _ => None,
    }
}

fn motion_setting(value: &str) -> Option<bool> {
    gnome_motion(value.trim().strip_prefix('\'')?.strip_suffix('\'')?)
}

fn animations_setting(value: &str) -> Option<bool> {
    bool_setting(value).map(|enabled| !enabled)
}

const GNOME_READER: GnomeKey = GnomeKey {
    schema: A11Y_APPLICATIONS,
    key: READER_KEY,
    decode: bool_setting,
};
const GNOME_MOTION: GnomeKey = GnomeKey {
    schema: A11Y_INTERFACE,
    key: MOTION_KEY,
    decode: motion_setting,
};
const GNOME_ANIMATIONS: GnomeKey = GnomeKey {
    schema: INTERFACE,
    key: ANIMATIONS_KEY,
    decode: animations_setting,
};

impl GnomeKey {
    fn monitor_value(self, line: &str) -> Option<bool> {
        let (key, value) = line.split_once(':')?;
        if key == self.key {
            (self.decode)(value.trim())
        } else {
            None
        }
    }
}

fn settings_command(path: &Path, operation: &str, key: GnomeKey) -> Command {
    let mut command = Command::new(path);
    command
        .args([operation, key.schema, key.key])
        .env("LC_ALL", "C")
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .stdout(Stdio::piped())
        .kill_on_drop(true);
    command
}

async fn gsettings_read(path: &Path, key: GnomeKey) -> Option<bool> {
    let output = timeout(REQUEST_LIMIT, settings_command(path, "get", key).output())
        .await
        .ok()?
        .ok()?;
    if !output.status.success() {
        return None;
    }
    (key.decode)(std::str::from_utf8(&output.stdout).ok()?)
}

fn update_direct(state: &Weak<Inner>, wake: &dyn Fn(), kind: Fallback, value: Option<bool>) {
    update(state, wake, |sources| match kind {
        Fallback::Motion => sources.direct_motion = value,
        Fallback::Reader => sources.direct_reader = value,
    });
}

async fn watch_gsettings(
    state: Weak<Inner>,
    wake: Arc<dyn Fn() + Send + Sync>,
    path: PathBuf,
    kind: Fallback,
) {
    // Modern GNOME's reader schema is intentionally not exported by its
    // portal, and AT-SPI no longer proxies it. Use the standard read-only
    // GSettings utility only for a missing signal, never set a preference.
    let key = match kind {
        Fallback::Reader => GNOME_READER,
        Fallback::Motion if gsettings_read(&path, GNOME_MOTION).await.is_some() => GNOME_MOTION,
        Fallback::Motion => GNOME_ANIMATIONS,
    };
    let Some(initial) = gsettings_read(&path, key).await else {
        return;
    };
    update_direct(&state, wake.as_ref(), kind, Some(initial));
    let Ok(mut child) = settings_command(&path, "monitor", key).spawn() else {
        update_direct(&state, wake.as_ref(), kind, None);
        return;
    };
    let Some(stdout) = child.stdout.take() else {
        update_direct(&state, wake.as_ref(), kind, None);
        return;
    };
    // Re-read after opening the monitor, then apply typed change lines.
    let initial = gsettings_read(&path, key).await;
    update_direct(&state, wake.as_ref(), kind, initial);
    let mut lines = BufReader::new(stdout).lines();
    while let Ok(Some(line)) = lines.next_line().await {
        if let Some(value) = key.monitor_value(&line) {
            update_direct(&state, wake.as_ref(), kind, Some(value));
        }
    }
    update_direct(&state, wake.as_ref(), kind, None);
    // kill_on_drop applies on normal exit, abort or provider destruction.
}

#[cfg(test)]
#[path = "../../tests/unit/environment_settings.rs"]
mod tests;
