use super::*;
use crate::environment::LinuxEnvironmentState;
use std::sync::atomic::AtomicUsize;

#[test]
fn reported_false_is_not_missing_and_gnome_fallback_has_explicit_precedence() {
    let mut sources = Sources::default();
    let mut prefs = incular_platform::SystemEnvironmentPreferences::default();
    assert!(!sources.apply(&mut prefs));
    sources.portal.animations = Some(false);
    assert!(sources.apply(&mut prefs));
    assert_eq!(prefs.reduced_motion, Some(true));
    sources.portal.gnome_motion = Some(false);
    assert!(sources.apply(&mut prefs));
    assert_eq!(prefs.reduced_motion, Some(false));
    sources.portal.motion = Some(true);
    assert!(sources.apply(&mut prefs));
    assert_eq!(prefs.reduced_motion, Some(true));
    sources.direct_motion = Some(false);
    sources.portal = Portal::default();
    assert!(sources.apply(&mut prefs));
    assert_eq!(prefs.reduced_motion, Some(false));
    sources.direct_motion = None;
    assert!(sources.apply(&mut prefs));
    assert_eq!(prefs.reduced_motion, None);

    sources.direct_reader = Some(true);
    sources.atspi_reader = Some(false);
    assert!(sources.apply(&mut prefs));
    assert_eq!(prefs.accessible_navigation, Some(false));
    sources.atspi_reader = None;
    sources.portal.reader = Some(false);
    assert!(!sources.apply(&mut prefs));
    sources.portal.reader = None;
    assert!(sources.apply(&mut prefs));
    assert_eq!(prefs.accessible_navigation, Some(true));
    sources.direct_reader = None;
    assert!(sources.apply(&mut prefs));
    assert_eq!(prefs.accessible_navigation, None);
}

#[test]
fn clock_and_reader_changes_are_coalesced_and_lost_sources_clear_defaults() {
    let provider = LinuxEnvironmentState::default();
    let weak = Arc::downgrade(&provider.inner);
    let wakes = AtomicUsize::new(0);
    let wake = || {
        wakes.fetch_add(1, Ordering::Relaxed);
    };
    update(&weak, &wake, |s| s.portal.clock = clock("24h"));
    update(&weak, &wake, |s| s.portal.clock = clock("24h"));
    update(&weak, &wake, |s| s.atspi_reader = Some(true));
    assert_eq!(wakes.load(Ordering::Relaxed), 1);
    assert_eq!(provider.preferences().always_use_24_hour_format, Some(true));
    assert_eq!(provider.preferences().accessible_navigation, Some(true));
    assert!(provider.take_change());
    update(&weak, &wake, |s| {
        s.portal = Portal::default();
        s.atspi_reader = None;
    });
    assert_eq!(wakes.load(Ordering::Relaxed), 2);
    assert_eq!(provider.preferences().always_use_24_hour_format, None);
    assert_eq!(provider.preferences().accessible_navigation, None);
}

#[test]
fn malformed_portal_and_gsettings_values_are_unavailable_not_false() {
    assert_eq!(clock("24h"), Some(true));
    assert_eq!(clock("12h"), Some(false));
    assert_eq!(clock("system"), None);
    assert_eq!(standard_flag(2), None);
    assert_eq!(
        GNOME_MOTION.monitor_value("reduced-motion: 'reduce'"),
        Some(true)
    );
    assert_eq!(
        GNOME_MOTION.monitor_value("reduced-motion: 'no-preference'"),
        Some(false)
    );
    assert_eq!(
        GNOME_READER.monitor_value("screen-reader-enabled: false"),
        Some(false)
    );
    assert_eq!(
        GNOME_READER.monitor_value("toolkit-accessibility: true"),
        None
    );
    assert_eq!(
        GNOME_ANIMATIONS.monitor_value("enable-animations: false"),
        Some(true)
    );
    assert_eq!(
        GNOME_ANIMATIONS.monitor_value("enable-animations: maybe"),
        None
    );
}

#[derive(Default)]
struct FakePortalValues {
    use_24: bool,
    standard_motion: Option<u32>,
    reader: bool,
}

struct FakePortal(Arc<std::sync::Mutex<FakePortalValues>>);

#[zbus::interface(name = "org.freedesktop.portal.Settings")]
impl FakePortal {
    #[zbus(property, name = "version")]
    fn version(&self) -> u32 {
        2
    }

    fn read(&self, namespace: &str, key: &str) -> zbus::fdo::Result<zbus::zvariant::OwnedValue> {
        use zbus::zvariant::{OwnedValue, Value};
        let values = self.0.lock().unwrap();
        let result = match (namespace, key) {
            (INTERFACE, CLOCK_KEY) => Value::from(if values.use_24 { "24h" } else { "12h" })
                .try_to_owned()
                .ok(),
            (APPEARANCE, "contrast") => Some(OwnedValue::from(1u32)),
            (APPEARANCE, MOTION_KEY) => values.standard_motion.map(OwnedValue::from),
            (INTERFACE, ANIMATIONS_KEY) => Some(OwnedValue::from(false)),
            (A11Y_APPLICATIONS, READER_KEY) => Some(OwnedValue::from(values.reader)),
            _ => None,
        };
        result.ok_or_else(|| zbus::fdo::Error::InvalidArgs("missing setting".into()))
    }

    #[zbus(signal)]
    async fn setting_changed(
        emitter: &zbus::object_server::SignalEmitter<'_>,
        namespace: &str,
        key: &str,
        value: zbus::zvariant::Value<'_>,
    ) -> zbus::Result<()>;
}

struct FakeStatus(Arc<std::sync::atomic::AtomicBool>);

#[zbus::interface(name = "org.a11y.Status")]
impl FakeStatus {
    #[zbus(property)]
    fn screen_reader_enabled(&self) -> bool {
        self.0.load(Ordering::Acquire)
    }
    // Generic accessibility is deliberately true even while the reported
    // reader is false; correct clients must never substitute this property.
    #[zbus(property)]
    fn is_enabled(&self) -> bool {
        true
    }
}

async fn wait_for(
    provider: &LinuxEnvironmentState,
    predicate: impl Fn(&incular_platform::SystemEnvironmentPreferences) -> bool,
) {
    timeout(Duration::from_secs(5), async {
        loop {
            if predicate(&provider.preferences()) {
                return;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .unwrap_or_else(|_| {
        panic!(
            "never observed requested preference: {:?}",
            provider.preferences()
        )
    });
}

#[tokio::test]
async fn isolated_dbus_portal_and_reader_changes_arrive_and_owner_loss_clears_sources() {
    use zbus::{
        connection::{AuthMechanism, Builder},
        zvariant::Value,
    };
    // The test creates its own bus. It cannot inspect or mutate the actual
    // desktop session. If a minimal Linux CI image lacks dbus-daemon, the
    // pure source-reducer checks above still run.
    let daemon_path = Path::new("/usr/bin/dbus-daemon");
    if !daemon_path.is_file() {
        eprintln!("isolated D-Bus integration unavailable: dbus-daemon not installed");
        return;
    }
    // An ephemeral loopback-only bus also works in containerized runners
    // which prohibit Unix listening sockets. It contains *only* synthetic
    // settings, accepts no remote address, and dies at the end of this test.
    // Do not use the real session bus or relax its authentication.
    use std::os::unix::fs::DirBuilderExt;
    struct TestDirectory(PathBuf);
    impl Drop for TestDirectory {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }
    let directory = TestDirectory(std::env::temp_dir().join(format!(
        "incular-settings-test-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    )));
    std::fs::DirBuilder::new()
        .mode(0o700)
        .create(&directory.0)
        .unwrap();
    let config = directory.0.join("bus.conf");
    std::fs::write(
        &config,
        r#"<busconfig>
<type>session</type>
<listen>tcp:host=127.0.0.1,port=0</listen>
<auth>ANONYMOUS</auth>
<allow_anonymous/>
<policy context="default">
<allow send_destination="*"/>
<allow receive_sender="*"/>
<allow own="*"/>
</policy>
</busconfig>"#,
    )
    .unwrap();
    let mut daemon = Command::new(daemon_path)
        .arg(format!("--config-file={}", config.display()))
        .args(["--nofork", "--print-address=1"])
        .env("XDG_RUNTIME_DIR", &directory.0)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .kill_on_drop(true)
        .spawn()
        .unwrap();
    let mut stdout = BufReader::new(daemon.stdout.take().unwrap()).lines();
    let address = timeout(REQUEST_LIMIT, stdout.next_line())
        .await
        .unwrap()
        .unwrap()
        .expect("isolated loopback D-Bus daemon failed to start");
    assert!(address.starts_with("tcp:host=127.0.0.1,"));

    let portal_values = Arc::new(std::sync::Mutex::new(FakePortalValues {
        use_24: false,
        standard_motion: None,
        reader: true,
    }));
    let portal = Builder::address(address.as_str())
        .unwrap()
        .auth_mechanism(AuthMechanism::Anonymous)
        .name("org.freedesktop.portal.Desktop")
        .unwrap()
        .serve_at(
            "/org/freedesktop/portal/desktop",
            FakePortal(portal_values.clone()),
        )
        .unwrap()
        .build()
        .await
        .unwrap();
    let reader_value = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let reader = Builder::address(address.as_str())
        .unwrap()
        .auth_mechanism(AuthMechanism::Anonymous)
        .name(A11Y_BUS)
        .unwrap()
        .serve_at(A11Y_PATH, FakeStatus(reader_value.clone()))
        .unwrap()
        .build()
        .await
        .unwrap();
    let client = Builder::address(address.as_str())
        .unwrap()
        .auth_mechanism(AuthMechanism::Anonymous)
        .build()
        .await
        .unwrap();

    let provider = LinuxEnvironmentState::with_gnome_direct_settings(false);
    let weak = Arc::downgrade(&provider.inner);
    let wake: Arc<dyn Fn() + Send + Sync> = Arc::new(|| {});
    let tokio = incular_runtime::TokioHandle::current();
    let settings = Settings::with_connection(client.clone()).await.unwrap();
    spawn_watch(
        &provider.inner,
        &tokio,
        watch_portal_settings(weak.clone(), wake.clone(), settings),
    );
    spawn_watch(
        &provider.inner,
        &tokio,
        watch_reader_connection(weak.clone(), wake, client),
    );
    wait_for(&provider, |p| {
        p.always_use_24_hour_format == Some(false)
            && p.reduced_motion == Some(true)
            && p.high_contrast == Some(true)
            && p.accessible_navigation == Some(false)
    })
    .await;
    assert!(provider.take_change());

    let portal_iface = portal
        .object_server()
        .interface::<_, FakePortal>("/org/freedesktop/portal/desktop")
        .await
        .unwrap();
    {
        let mut values = portal_values.lock().unwrap();
        values.use_24 = true;
        values.standard_motion = Some(0);
        values.reader = false;
    }
    FakePortal::setting_changed(
        portal_iface.signal_emitter(),
        INTERFACE,
        CLOCK_KEY,
        Value::from("24h"),
    )
    .await
    .unwrap();
    FakePortal::setting_changed(
        portal_iface.signal_emitter(),
        APPEARANCE,
        MOTION_KEY,
        Value::from(0u32),
    )
    .await
    .unwrap();
    FakePortal::setting_changed(
        portal_iface.signal_emitter(),
        A11Y_APPLICATIONS,
        READER_KEY,
        Value::from(false),
    )
    .await
    .unwrap();
    let reader_iface = reader
        .object_server()
        .interface::<_, FakeStatus>(A11Y_PATH)
        .await
        .unwrap();
    reader_value.store(true, Ordering::Release);
    reader_iface
        .get()
        .await
        .screen_reader_enabled_changed(reader_iface.signal_emitter())
        .await
        .unwrap();
    wait_for(&provider, |p| {
        p.always_use_24_hour_format == Some(true)
            && p.reduced_motion == Some(false)
            && p.accessible_navigation == Some(true)
    })
    .await;
    assert!(provider.take_change());

    // The explicit reader flag wins while its owner exists. Owner loss
    // falls back to the portal's false flag, not the generic IsEnabled.
    reader.release_name(A11Y_BUS).await.unwrap();
    wait_for(&provider, |p| p.accessible_navigation == Some(false)).await;
    portal
        .release_name("org.freedesktop.portal.Desktop")
        .await
        .unwrap();
    wait_for(&provider, |p| {
        p.accessible_navigation.is_none()
            && p.always_use_24_hour_format.is_none()
            && p.reduced_motion.is_none()
    })
    .await;
    drop(provider);
    timeout(REQUEST_LIMIT, async {
        while weak.upgrade().is_some() {
            tokio::task::yield_now().await;
        }
    })
    .await
    .unwrap();
}
