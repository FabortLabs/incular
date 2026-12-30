//! The Linux code against a D-Bus of its own, with a BlueZ that the test
//! plays. It behaves as `doc/org.bluez.*.rst` of BlueZ says.

use incular_bluetooth::{self as bluetooth, DeviceId, Properties, ScanFilter, Uuid};
use incular_platform::device::{BackgroundWork, DeviceError, install_background};
use std::{
    collections::HashMap,
    fs::File,
    io::{BufRead as _, BufReader, Write as _},
    os::fd::{FromRawFd as _, OwnedFd},
    process::{Child, Command, Stdio},
    sync::{Arc, Mutex},
    time::Duration,
};
use zbus::{
    Connection as Bus, ObjectServer, fdo, interface,
    zvariant::{self, ObjectPath, OwnedObjectPath, OwnedValue, Value},
};

const HEART_RATE: Uuid = Uuid::short(0x180D);
const MEASUREMENT: Uuid = Uuid::short(0x2A37);
const CONTROL: Uuid = Uuid::short(0x2A39);

const ADDRESS: &str = "C0:FF:EE:00:00:01";
const ADAPTER: &str = "/org/bluez/hci1";
const DEVICE: &str = "/org/bluez/hci1/dev_C0_FF_EE_00_00_01";
const SERVICE: &str = "/org/bluez/hci1/dev_C0_FF_EE_00_00_01/service000a";

/// What the app did, in words.
type Log = Arc<Mutex<Vec<String>>>;

fn note(log: &Log, entry: impl Into<String>) {
    log.lock().unwrap().push(entry.into());
}

struct Adapter {
    powered: bool,
    log: Log,
}

#[interface(name = "org.bluez.Adapter1")]
impl Adapter {
    #[zbus(property)]
    fn powered(&self) -> bool {
        self.powered
    }

    #[zbus(property)]
    fn set_powered(&mut self, powered: bool) {
        self.powered = powered;
    }

    fn set_discovery_filter(&self, filter: HashMap<String, OwnedValue>) {
        let transport: String = filter["Transport"].try_clone().unwrap().try_into().unwrap();
        let services: Vec<String> = filter["UUIDs"].try_clone().unwrap().try_into().unwrap();
        note(&self.log, format!("filter {transport} {}", services.len()));
    }

    async fn start_discovery(
        &self,
        #[zbus(object_server)] server: &ObjectServer,
    ) -> fdo::Result<()> {
        note(&self.log, "start discovery");
        let device = Device {
            connected: false,
            rssi: -70,
            log: self.log.clone(),
        };
        server.at(DEVICE, device).await?;
        Ok(())
    }

    fn stop_discovery(&self) {
        note(&self.log, "stop discovery");
    }
}

struct Device {
    connected: bool,
    rssi: i16,
    log: Log,
}

#[interface(name = "org.bluez.Device1")]
impl Device {
    #[zbus(property)]
    fn address(&self) -> &str {
        ADDRESS
    }

    #[zbus(property)]
    fn name(&self) -> &str {
        "Pulse"
    }

    #[zbus(property, name = "RSSI")]
    fn rssi(&self) -> i16 {
        self.rssi
    }

    #[zbus(property, name = "UUIDs")]
    fn uuids(&self) -> Vec<String> {
        vec![HEART_RATE.to_string()]
    }

    #[zbus(property)]
    fn manufacturer_data(&self) -> HashMap<u16, Value<'_>> {
        HashMap::from([(0x004C, Value::from(vec![1_u8, 2]))])
    }

    #[zbus(property)]
    fn connected(&self) -> bool {
        self.connected
    }

    /// Later than `connected`, as with a real device.
    #[zbus(property)]
    fn services_resolved(&self) -> bool {
        self.connected
    }

    async fn connect(
        &mut self,
        #[zbus(object_server)] server: &ObjectServer,
        #[zbus(signal_emitter)] emitter: zbus::object_server::SignalEmitter<'_>,
    ) -> fdo::Result<()> {
        note(&self.log, "connect");
        self.connected = true;
        self.connected_changed(&emitter).await?;
        server.at(SERVICE, Service).await?;
        let value = |uuid, flags| Value1 {
            uuid,
            flags,
            log: self.log.clone(),
            socket: None,
        };
        // In the other order than their paths.
        server
            .at(
                format!("{SERVICE}/char000d"),
                value(CONTROL, vec!["read", "write", "write-without-response"]),
            )
            .await?;
        server
            .at(
                format!("{SERVICE}/char000b"),
                value(MEASUREMENT, vec!["notify"]),
            )
            .await?;
        self.services_resolved_changed(&emitter).await?;
        Ok(())
    }

    async fn disconnect(
        &mut self,
        #[zbus(signal_emitter)] emitter: zbus::object_server::SignalEmitter<'_>,
    ) -> fdo::Result<()> {
        note(&self.log, "disconnect");
        self.connected = false;
        self.connected_changed(&emitter).await?;
        Ok(())
    }
}

struct Service;

#[interface(name = "org.bluez.GattService1")]
impl Service {
    #[zbus(property, name = "UUID")]
    fn uuid(&self) -> String {
        HEART_RATE.to_string()
    }
}

struct Value1 {
    uuid: Uuid,
    flags: Vec<&'static str>,
    log: Log,
    socket: Option<File>,
}

#[interface(name = "org.bluez.GattCharacteristic1")]
impl Value1 {
    #[zbus(property, name = "UUID")]
    fn uuid(&self) -> String {
        self.uuid.to_string()
    }

    #[zbus(property)]
    fn service(&self) -> OwnedObjectPath {
        ObjectPath::try_from(SERVICE).unwrap().into()
    }

    #[zbus(property)]
    fn flags(&self) -> Vec<String> {
        self.flags.iter().map(ToString::to_string).collect()
    }

    #[zbus(property, name = "MTU")]
    fn mtu(&self) -> u16 {
        247
    }

    fn read_value(&self, _options: HashMap<String, OwnedValue>) -> fdo::Result<Vec<u8>> {
        note(&self.log, "read");
        Ok(vec![7])
    }

    fn write_value(
        &self,
        value: Vec<u8>,
        options: HashMap<String, OwnedValue>,
    ) -> Result<(), Refusal> {
        let kind: String = options["type"].try_clone().unwrap().try_into().unwrap();
        note(&self.log, format!("write {value:?} {kind}"));
        if value == [0xFF] {
            return Err(Refusal::Failed(
                "Operation failed with ATT error: 0x80".into(),
            ));
        }
        Ok(())
    }

    fn acquire_notify(
        &mut self,
        _options: HashMap<String, OwnedValue>,
    ) -> fdo::Result<(zvariant::OwnedFd, u16)> {
        note(&self.log, "notify");
        let mut sockets = [0; 2];
        // SAFETY: the array has room for the two sockets.
        let made = unsafe {
            libc::socketpair(libc::AF_UNIX, libc::SOCK_SEQPACKET, 0, sockets.as_mut_ptr())
        };
        assert_eq!(made, 0);
        // SAFETY: both are new and belong to nobody else.
        let [ours, theirs] = sockets.map(|socket| unsafe { OwnedFd::from_raw_fd(socket) });
        let mut ours = File::from(ours);
        // Two values at once must not run into one.
        ours.write_all(&[0, 72]).unwrap();
        ours.write_all(&[0, 73, 9]).unwrap();
        self.socket = Some(ours);
        Ok((theirs.into(), 247))
    }
}

#[derive(Debug, zbus::DBusError)]
#[zbus(prefix = "org.bluez.Error")]
enum Refusal {
    #[zbus(error)]
    ZBus(zbus::Error),
    Failed(String),
}

/// Ends with the test.
struct Daemon(Child);

impl Drop for Daemon {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

/// A bus where anyone may be BlueZ, and its address.
fn start_bus(directory: &std::path::Path) -> std::io::Result<(Daemon, String)> {
    let config = directory.join("bus.conf");
    std::fs::write(
        &config,
        format!(
            r#"<!DOCTYPE busconfig PUBLIC "-//freedesktop//DTD D-Bus Bus Configuration 1.0//EN"
 "http://www.freedesktop.org/standards/dbus/1.0/busconfig.dtd">
<busconfig>
  <listen>unix:path={}/bus</listen>
  <policy context="default">
    <allow send_destination="*" eavesdrop="true"/>
    <allow eavesdrop="true"/>
    <allow own="*"/>
  </policy>
</busconfig>"#,
            directory.display()
        ),
    )?;
    let mut daemon = Command::new("dbus-daemon")
        .arg(format!("--config-file={}", config.display()))
        .args(["--nofork", "--print-address"])
        .stdout(Stdio::piped())
        .spawn()?;
    let mut address = String::new();
    BufReader::new(daemon.stdout.take().expect("a pipe")).read_line(&mut address)?;
    Ok((Daemon(daemon), address.trim().into()))
}

async fn start_bluez(address: &str, log: &Log) -> zbus::Result<Bus> {
    let adapter = |powered| Adapter {
        powered,
        log: log.clone(),
    };
    zbus::connection::Builder::address(address)?
        .serve_at("/", fdo::ObjectManager)?
        .serve_at("/org/bluez/hci0", adapter(false))?
        .serve_at(ADAPTER, adapter(true))?
        .name("org.bluez")?
        .build()
        .await
}

async fn in_time<T>(work: impl Future<Output = T>) -> T {
    tokio::time::timeout(Duration::from_secs(20), work)
        .await
        .expect("it does not hang")
}

/// Waits for what happens after a handle was dropped.
async fn logged(log: &Log, entry: &str) {
    in_time(async {
        while !log.lock().unwrap().iter().any(|known| known == entry) {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    })
    .await;
}

fn take(log: &Log) -> Vec<String> {
    std::mem::take(&mut log.lock().unwrap())
}

#[test]
fn talks_to_bluez() {
    let directory = tempfile::tempdir().unwrap();
    let (_daemon, address) = match start_bus(directory.path()) {
        Ok(started) => started,
        Err(error) => {
            eprintln!("skipped: no dbus-daemon here ({error})");
            return;
        }
    };
    // SAFETY: tests run in processes of their own, or one at a time, and this
    // one has no other thread yet.
    unsafe { std::env::set_var("DBUS_SYSTEM_BUS_ADDRESS", &address) };
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let handle = runtime.handle().clone();
    install_background(move |work| match work {
        BackgroundWork::Future(work) => drop(handle.spawn(work)),
        BackgroundWork::Blocking(work) => drop(handle.spawn_blocking(work)),
    });
    runtime.block_on(scenario(&address));
}

async fn scenario(address: &str) {
    let mut events = bluetooth::scan(ScanFilter::new());
    let without_bluez = in_time(events.try_next()).await;
    assert_eq!(without_bluez, Err(DeviceError::Unavailable));

    let log = Log::default();
    let bluez = start_bluez(address, &log).await.unwrap();
    let id = DeviceId::new(ADDRESS);

    // BlueZ does not know the device yet, so this looks for it first.
    drop(in_time(bluetooth::connect(&id)).await.unwrap());
    logged(&log, "disconnect").await;
    assert_eq!(
        take(&log),
        [
            "filter le 0",
            "start discovery",
            "stop discovery",
            "connect",
            "disconnect"
        ]
    );

    let mut events = bluetooth::scan(ScanFilter::new().service(HEART_RATE));
    let found = in_time(events.try_next()).await.unwrap().unwrap();
    assert_eq!(found.id, id);
    assert_eq!(found.name.as_deref(), Some("Pulse"));
    assert_eq!(found.rssi, Some(-70));
    assert_eq!(found.services, [HEART_RATE]);
    assert_eq!(found.manufacturer_data, [(0x004C, vec![1, 2])]);
    logged(&log, "start discovery").await;
    drop(events);
    logged(&log, "stop discovery").await;
    assert_eq!(take(&log)[0], "filter le 1");

    let connection = in_time(bluetooth::connect(&id)).await.unwrap();
    let uuids: Vec<_> = connection
        .characteristics()
        .iter()
        .map(|characteristic| characteristic.uuid())
        .collect();
    assert_eq!(uuids, [MEASUREMENT, CONTROL], "in the device's order");
    assert_eq!(connection.max_write_without_response(), 244);
    let control = connection.characteristic(HEART_RATE, CONTROL).unwrap();
    assert_eq!(
        control.properties(),
        Properties::READ | Properties::WRITE | Properties::WRITE_WITHOUT_RESPONSE
    );
    take(&log);
    let measurement = connection.characteristic(HEART_RATE, MEASUREMENT).unwrap();
    let mut rates = connection.subscribe(measurement);
    assert_eq!(in_time(connection.read(control)).await, Ok(vec![7]));
    assert_eq!(in_time(connection.write(control, [1])).await, Ok(()));
    let sent = connection.write_without_response(control, [2]);
    assert_eq!(in_time(sent).await, Ok(()));
    assert!(matches!(
        in_time(connection.write(control, [0xFF])).await,
        Err(DeviceError::Platform { code: 0x80, .. })
    ));
    assert_eq!(in_time(rates.try_next()).await, Ok(Some(vec![0, 72])));
    assert_eq!(in_time(rates.try_next()).await, Ok(Some(vec![0, 73, 9])));
    assert_eq!(
        take(&log),
        [
            "notify",
            "read",
            "write [1] request",
            "write [2] command",
            "write [255] request"
        ]
    );

    let device = bluez
        .object_server()
        .interface::<_, Device>(DEVICE)
        .await
        .unwrap();
    device.get_mut().await.connected = false;
    let emitter = device.signal_emitter();
    device.get().await.connected_changed(emitter).await.unwrap();
    assert_eq!(
        in_time(rates.try_next()).await,
        Err(DeviceError::Unavailable)
    );
    assert_eq!(in_time(connection.disconnected()).await, Ok(()));

    let mut events = bluetooth::scan(ScanFilter::new());
    in_time(events.try_next()).await.unwrap();
    logged(&log, "start discovery").await;
    let adapter = bluez
        .object_server()
        .interface::<_, Adapter>(ADAPTER)
        .await
        .unwrap();
    adapter.get_mut().await.powered = false;
    let emitter = adapter.signal_emitter();
    adapter.get().await.powered_changed(emitter).await.unwrap();
    assert_eq!(
        in_time(events.try_next()).await,
        Err(DeviceError::Unavailable)
    );
}
