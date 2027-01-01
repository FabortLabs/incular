//! Linux: the BlueZ service, over the system's D-Bus.
//!
//! Every scan and every connection has a bus connection of its own. BlueZ
//! counts scans and subscriptions by it, so they neither mix with each other
//! nor outlive this process, however it ends. Connections to devices do: they
//! end with the application's runtime, but not after a crash.

use crate::{
    Advertisement, BluetoothCapabilities, BluetoothRequest, Characteristic, ConnectReply,
    ConnectionLink, ConnectionRequest, DeviceId, Disconnecting, Properties, ScanFilter, ScanSink,
    Uuid, within_time,
};
use futures_util::{StreamExt as _, stream::SelectAll};
use incular_platform::device::{DeviceError, spawn};
use std::{
    collections::{BTreeMap, HashMap},
    os::fd::OwnedFd,
    sync::{Arc, Mutex, PoisonError},
    time::Duration,
};
use tokio::{
    io::Interest,
    net::UnixDatagram,
    sync::{oneshot, watch},
    time::timeout,
};
use zbus::{
    Connection as Bus, MatchRule, Message, MessageStream,
    message::{Flags, Type},
    zvariant::{self, OwnedObjectPath, OwnedValue, Value},
};

const BLUEZ: &str = "org.bluez";
const ADAPTER: &str = "org.bluez.Adapter1";
const DEVICE: &str = "org.bluez.Device1";
const SERVICE: &str = "org.bluez.GattService1";
const CHARACTERISTIC: &str = "org.bluez.GattCharacteristic1";
const OBJECTS: &str = "org.freedesktop.DBus.ObjectManager";
const PROPERTIES: &str = "org.freedesktop.DBus.Properties";
const DBUS: &str = "org.freedesktop.DBus";

/// Signals that wait while a task works. Crowded places send hundreds a
/// second.
const SIGNALS: usize = 256;

type Fields = HashMap<String, OwnedValue>;
type Interfaces = HashMap<String, Fields>;
type Objects = HashMap<OwnedObjectPath, Interfaces>;

pub(crate) fn answer(request: BluetoothRequest) {
    match request {
        BluetoothRequest::Capabilities { reply } => {
            reply.send(Ok(BluetoothCapabilities::new(true, false)));
        }
        BluetoothRequest::Choose { reply, .. } => reply.send(Err(DeviceError::Unsupported)),
        BluetoothRequest::Scan { sink } => run(async move {
            if let Err(error) = scan(&sink).await {
                sink.fail(error);
            }
        }),
        BluetoothRequest::Connect { device, reply } => run(connect(device, reply)),
    }
}

fn run(work: impl Future<Output = ()> + Send + 'static) {
    drop(spawn(async move {
        work.await;
        Ok(())
    }));
}

/// Until the app stops it.
async fn scan(sink: &ScanSink) -> Result<(), DeviceError> {
    let (stop, mut stopped) = oneshot::channel::<()>();
    sink.on_stop(move || drop(stop));
    let mut discovery = Discovery::start(sink.filter()).await?;
    loop {
        let heard = tokio::select! {
            _ = &mut stopped => break,
            heard = discovery.next() => heard?,
        };
        sink.found(heard);
    }
    discovery.stop().await;
    Ok(())
}

struct Discovery {
    bus: Bus,
    adapter: OwnedObjectPath,
    signals: SelectAll<MessageStream>,
    /// What BlueZ remembers of devices it does not hear now.
    known: HashMap<OwnedObjectPath, Advertisement>,
    /// Those that another program's scan already hears.
    heard: Vec<Advertisement>,
}

impl Discovery {
    async fn start(filter: &ScanFilter) -> Result<Self, DeviceError> {
        let bus = system_bus().await?;
        let adapter = powered_adapter(&objects(&bus).await?)?;
        // Before the question what is known already, so that nothing falls
        // between the two.
        let signals = listen(
            &bus,
            [
                signal(OBJECTS, "InterfacesAdded")?.build(),
                signal(PROPERTIES, "PropertiesChanged")?
                    .path_namespace(adapter.clone())
                    .map_err(system_error)?
                    .build(),
            ],
        )
        .await?;
        let mut heard = Vec::new();
        let mut known = HashMap::new();
        for (path, interfaces) in objects(&bus).await? {
            let Some(device) = interfaces.get(DEVICE) else {
                continue;
            };
            if let Some(advertisement) = advertisement(&path, &adapter, device) {
                // BlueZ removes the strength when it no longer hears a device.
                if advertisement.rssi.is_some() {
                    heard.push(advertisement);
                } else {
                    known.insert(path, advertisement);
                }
            }
        }
        // Without the services: BlueZ would leave out devices that name one
        // only in its data.
        let options = HashMap::from([
            ("Transport", Value::from("le")),
            ("DuplicateData", Value::from(filter.every_advertisement)),
        ]);
        call(&bus, &adapter, ADAPTER, "SetDiscoveryFilter", &(options,)).await?;
        call(&bus, &adapter, ADAPTER, "StartDiscovery", &()).await?;
        Ok(Self {
            bus,
            adapter,
            signals,
            known,
            heard,
        })
    }

    async fn next(&mut self) -> Result<Advertisement, DeviceError> {
        if let Some(heard) = self.heard.pop() {
            return Ok(heard);
        }
        loop {
            match next_signal(&mut self.signals).await? {
                Signal::Added(path, interfaces) => {
                    let device = interfaces.get(DEVICE);
                    if let Some(heard) =
                        device.and_then(|fields| advertisement(&path, &self.adapter, fields))
                    {
                        return Ok(heard);
                    }
                }
                Signal::Changed(path, interface, fields) => {
                    if path == self.adapter && is(&fields, "Powered", false) {
                        return Err(DeviceError::Unavailable);
                    }
                    // Other changes, such as a connection, are not from the air.
                    let is_heard = ["RSSI", "ManufacturerData", "ServiceData", "TxPower"]
                        .iter()
                        .any(|name| fields.contains_key(*name));
                    if interface != DEVICE || !is_heard {
                        continue;
                    }
                    if let Some(news) = advertisement(&path, &self.adapter, &fields) {
                        return Ok(match self.known.remove(&path) {
                            Some(mut known) => {
                                known.update(news);
                                known
                            }
                            None => news,
                        });
                    }
                }
            }
        }
    }

    async fn stop(self) {
        // First, since a full queue would hold back the answer.
        drop(self.signals);
        // The end of the bus connection would do it too, but not at once.
        let _ = call(&self.bus, &self.adapter, ADAPTER, "StopDiscovery", &()).await;
    }
}

/// `fields` may be a part of the properties of the device at `path`. BlueZ
/// names the path after the address.
fn advertisement(path: &str, adapter: &str, fields: &Fields) -> Option<Advertisement> {
    let address = path
        .strip_prefix(adapter)?
        .strip_prefix("/dev_")
        .filter(|address| !address.contains('/'))?
        .replace('_', ":");
    let mut advertisement = Advertisement::new(DeviceId::new(address));
    advertisement.name = get(fields, "Name");
    advertisement.rssi = get(fields, "RSSI");
    advertisement.tx_power = get(fields, "TxPower");
    advertisement.services = uuids(fields);
    let manufacturers: HashMap<u16, OwnedValue> =
        get(fields, "ManufacturerData").unwrap_or_default();
    advertisement.manufacturer_data = manufacturers
        .into_iter()
        .filter_map(|(company, data)| Some((company, bytes(data)?)))
        .collect();
    let services: HashMap<String, OwnedValue> = get(fields, "ServiceData").unwrap_or_default();
    advertisement.service_data = services
        .into_iter()
        .filter_map(|(service, data)| Some((service.parse().ok()?, bytes(data)?)))
        .collect();
    // A map has no order; the app sees the same one each time.
    advertisement.manufacturer_data.sort_unstable();
    advertisement.service_data.sort_unstable();
    Some(advertisement)
}

fn uuids(fields: &Fields) -> Vec<Uuid> {
    let names: Vec<String> = get(fields, "UUIDs").unwrap_or_default();
    names.iter().filter_map(|name| name.parse().ok()).collect()
}

fn bytes(value: OwnedValue) -> Option<Vec<u8>> {
    value.try_into().ok()
}

fn get<T: TryFrom<OwnedValue>>(fields: &Fields, name: &str) -> Option<T> {
    fields.get(name)?.try_clone().ok()?.try_into().ok()
}

fn is(fields: &Fields, name: &str, value: bool) -> bool {
    get(fields, name) == Some(value)
}

async fn connect(device: DeviceId, reply: ConnectReply) {
    let mut attempt = None;
    let peer = match within_time(&reply, Peer::connect(&device, &mut attempt)).await {
        Ok(peer) => peer,
        Err(error) => {
            // BlueZ takes two seconds. A new attempt meanwhile would end with
            // this one.
            if let Some(attempt) = attempt {
                attempt.end().await;
            }
            return reply.fail(error);
        }
    };
    let (disconnect, mut asked_to_disconnect) = oneshot::channel::<Disconnecting>();
    // Dropped with the connection. BlueZ may never answer what runs then.
    let (alive, ended) = watch::channel(());
    let disconnect = Mutex::new(Some(disconnect));
    let paths: Arc<[OwnedObjectPath]> = peer.paths.into();
    let bus = peer.bus.clone();
    let mut kept_link = None;
    reply.connected(peer.characteristics, peer.max_write, |link| {
        kept_link = Some(link.clone());
        let subscriptions = Arc::new(Mutex::new(BTreeMap::new()));
        move |request| match request {
            ConnectionRequest::Disconnect(until_done) => {
                let mut disconnect = disconnect.lock().unwrap_or_else(PoisonError::into_inner);
                if let Some(disconnect) = disconnect.take() {
                    let _ = disconnect.send(until_done);
                }
            }
            request => {
                let mut over = ended.clone();
                let operation = operate(
                    bus.clone(),
                    paths.clone(),
                    subscriptions.clone(),
                    ended.clone(),
                    link.clone(),
                    request,
                );
                run(async move {
                    tokio::select! {
                        () = operation => {}
                        _ = over.changed() => {}
                    }
                });
            }
        }
    });
    let mut signals = peer.signals;
    let until_done = loop {
        let signal = tokio::select! {
            until_done = &mut asked_to_disconnect => break until_done,
            signal = next_signal(&mut signals) => signal,
        };
        let is_lost = match signal {
            Ok(Signal::Changed(path, interface, fields)) => {
                path == peer.attempt.path && interface == DEVICE && is(&fields, "Connected", false)
            }
            Ok(Signal::Added(..)) => false,
            Err(_) => true,
        };
        if is_lost {
            if let Some(link) = kept_link {
                link.disconnected();
            }
            peer.attempt.forget();
            return;
        }
    };
    drop(alive);
    // BlueZ takes two seconds. A new connection meanwhile would end with this.
    peer.attempt.end().await;
    drop(until_done);
}

/// By the index of the characteristic.
type Subscriptions = Arc<Mutex<BTreeMap<usize, Subscription>>>;

struct Subscription {
    /// Dropping it ends the subscription.
    stop: oneshot::Sender<()>,
    /// Answers when BlueZ can start another.
    stopped: oneshot::Receiver<()>,
}

async fn operate(
    bus: Bus,
    paths: Arc<[OwnedObjectPath]>,
    subscriptions: Subscriptions,
    over: watch::Receiver<()>,
    link: ConnectionLink,
    request: ConnectionRequest,
) {
    match request {
        ConnectionRequest::Read {
            characteristic,
            reply,
        } => {
            let path = &paths[characteristic.index()];
            let options = HashMap::<&str, Value<'_>>::new();
            let value = call(&bus, path, CHARACTERISTIC, "ReadValue", &(options,)).await;
            reply.send(value.and_then(|message| body(&message)));
        }
        ConnectionRequest::Write {
            characteristic,
            value,
            with_response,
            reply,
        } => {
            let path = &paths[characteristic.index()];
            let kind = if with_response { "request" } else { "command" };
            let options = HashMap::from([("type", Value::from(kind))]);
            let written = call(&bus, path, CHARACTERISTIC, "WriteValue", &(value, options)).await;
            reply.send(written.map(drop));
        }
        ConnectionRequest::Notify {
            characteristic,
            enabled: true,
            reply,
        } => {
            let path = &paths[characteristic.index()];
            let started = subscribe(
                bus,
                path.clone(),
                &subscriptions,
                over,
                link,
                characteristic,
            );
            reply.send(started.await);
        }
        ConnectionRequest::Notify {
            characteristic,
            reply,
            ..
        } => {
            let ended = subscriptions
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .remove(&characteristic.index());
            if let Some(Subscription { stop, stopped }) = ended {
                drop(stop);
                let _ = stopped.await;
            }
            reply.send(Ok(()));
        }
        ConnectionRequest::Disconnect(_) => {}
    }
}

async fn subscribe(
    bus: Bus,
    path: OwnedObjectPath,
    subscriptions: &Subscriptions,
    mut over: watch::Receiver<()>,
    link: ConnectionLink,
    characteristic: Characteristic,
) -> Result<(), DeviceError> {
    let mut values = Values::start(&bus, &path, characteristic).await?;
    let (stop, mut asked_to_stop) = oneshot::channel::<()>();
    let (has_stopped, stopped) = oneshot::channel::<()>();
    subscriptions
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .insert(characteristic.index(), Subscription { stop, stopped });
    run(async move {
        loop {
            let value = tokio::select! {
                _ = &mut asked_to_stop => break,
                _ = over.changed() => return,
                value = values.next() => value,
            };
            match value {
                Some(value) => link.changed(characteristic, value),
                // The device took the characteristic away, for example.
                None => return link.subscription_ended(characteristic),
            }
        }
        if matches!(values, Values::Signals(_)) {
            let _ = call(&bus, &path, CHARACTERISTIC, "StopNotify", &()).await;
        }
        drop(values);
        drop(has_stopped);
    });
    Ok(())
}

/// The ways of BlueZ to pass on changed values.
enum Values {
    /// Each value is a packet.
    Socket(UnixDatagram),
    /// The signals of the characteristic. They also come when any program
    /// reads the value, so only where BlueZ has no socket: before version 5.80
    /// for values that the device only indicates.
    Signals(SelectAll<MessageStream>),
}

impl Values {
    async fn start(
        bus: &Bus,
        path: &OwnedObjectPath,
        characteristic: Characteristic,
    ) -> Result<Self, DeviceError> {
        if characteristic.properties().contains(Properties::NOTIFY) {
            let options = HashMap::<&str, Value<'_>>::new();
            let options = (options,);
            let asked = send(bus, path, CHARACTERISTIC, "AcquireNotify", &options);
            // Before version 5.84 BlueZ says nothing when the device refuses.
            // A device has 30 seconds for each answer.
            let Ok(answer) = timeout(Duration::from_secs(30), asked).await else {
                return Err(DeviceError::Platform {
                    code: 0,
                    message: "the device did not accept the subscription".into(),
                });
            };
            let message = answer.map_err(system_error)?;
            let (socket, _mtu): (zvariant::OwnedFd, u16) = body(&message)?;
            return values_socket(socket.into()).map(Self::Socket);
        }
        let changes = signal(PROPERTIES, "PropertiesChanged")?
            .path(path.clone())
            .map_err(system_error)?
            .build();
        let signals = listen(bus, [changes]).await?;
        call(bus, path, CHARACTERISTIC, "StartNotify", &()).await?;
        Ok(Self::Signals(signals))
    }

    /// `None` at the end.
    async fn next(&mut self) -> Option<Vec<u8>> {
        match self {
            Self::Socket(socket) => loop {
                let mut buffer = [0; 517];
                let ready = socket.ready(Interest::READABLE).await.ok()?;
                match socket.try_recv(&mut buffer) {
                    // BlueZ closed it, or the device sent an empty value.
                    Ok(0) if ready.is_read_closed() => return None,
                    Ok(length) => return Some(buffer[..length].to_vec()),
                    Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {}
                    Err(_) => return None,
                }
            },
            Self::Signals(signals) => loop {
                if let Signal::Changed(_, interface, mut fields) =
                    next_signal(signals).await.ok()?
                    && interface == CHARACTERISTIC
                    && let Some(value) = fields.remove("Value")
                {
                    return bytes(value);
                }
            },
        }
    }
}

/// A `SOCK_SEQPACKET` socket, which keeps values apart like a datagram one.
fn values_socket(socket: OwnedFd) -> Result<UnixDatagram, DeviceError> {
    let open = |socket: std::os::unix::net::UnixDatagram| {
        socket.set_nonblocking(true)?;
        UnixDatagram::from_std(socket)
    };
    open(socket.into()).map_err(|error| DeviceError::Platform {
        code: error.raw_os_error().unwrap_or(0).into(),
        message: error.to_string(),
    })
}

/// A connected device.
struct Peer {
    bus: Bus,
    attempt: Attempt,
    signals: SelectAll<MessageStream>,
    characteristics: Vec<Characteristic>,
    /// Where BlueZ has them.
    paths: Vec<OwnedObjectPath>,
    max_write: usize,
}

impl Peer {
    /// Leaves in `attempt` what must end if this fails or is dropped.
    async fn connect(id: &DeviceId, attempt: &mut Option<Attempt>) -> Result<Self, DeviceError> {
        let bus = system_bus().await?;
        let known = objects(&bus).await?;
        let adapter = powered_adapter(&known)?;
        let is_device = |path: &str, fields: &Fields| {
            advertisement(path, &adapter, fields).is_some_and(|device| device.id == *id)
        };
        let path = known.iter().find_map(|(path, interfaces)| {
            interfaces
                .get(DEVICE)
                .filter(|fields| is_device(path, fields))
                .map(|fields| (path.clone(), is(fields, "Connected", true)))
        });
        let (path, was_connected) = match path {
            Some(known) => known,
            // BlueZ forgets devices half a minute after a scan.
            None => (find(id).await?, false),
        };
        let mut signals = listen(
            &bus,
            [signal(PROPERTIES, "PropertiesChanged")?
                .path_namespace(path.clone())
                .map_err(system_error)?
                .build()],
        )
        .await?;
        *attempt = Some(Attempt {
            bus: bus.clone(),
            path: path.clone(),
            // Another program connected to it, and may still use it.
            disconnects: !was_connected,
        });
        connect_device(&bus, &path).await?;
        let known = loop {
            let known = objects(&bus).await?;
            let device = known.get(&path).and_then(|device| device.get(DEVICE));
            let device = device.ok_or(DeviceError::Unavailable)?;
            if !is(device, "Connected", true) {
                return Err(DeviceError::Unavailable);
            }
            if is(device, "ServicesResolved", true) {
                break known;
            }
            // Whatever changed, look again.
            next_signal(&mut signals).await?;
        };
        let start = format!("{}/", path.as_str());
        let mut found: Vec<_> = known
            .iter()
            .filter(|(path, _)| path.starts_with(&start))
            .filter_map(|(path, interfaces)| Some((path, interfaces.get(CHARACTERISTIC)?)))
            .collect();
        // The paths end with the place in the device, in fixed width.
        found.sort_unstable_by_key(|(path, _)| path.as_str());
        let mut characteristics = Vec::new();
        let mut paths = Vec::new();
        let mut mtu: Option<u16> = None;
        for (path, fields) in found {
            let Some((service, uuid)) = service_of(&known, fields).zip(uuid(fields)) else {
                continue;
            };
            characteristics.push(Characteristic::new(service, uuid, flags(fields)));
            paths.push(path.clone());
            mtu = mtu.or_else(|| get(fields, "MTU"));
        }
        let attempt = attempt.take().ok_or(DeviceError::Stopped)?;
        Ok(Self {
            bus,
            attempt,
            signals,
            characteristics,
            paths,
            max_write: usize::from(mtu.unwrap_or(23)).saturating_sub(3),
        })
    }
}

/// Finds a device that BlueZ does not know, for as long as the caller waits.
async fn find(id: &DeviceId) -> Result<OwnedObjectPath, DeviceError> {
    let mut discovery = Discovery::start(&ScanFilter::new()).await?;
    while discovery.next().await?.id != *id {}
    // BlueZ connects sooner when it does not scan, and keeps the device for a
    // while.
    let adapter = discovery.adapter.clone();
    discovery.stop().await;
    let path = format!("{}/dev_{}", adapter.as_str(), id.as_str().replace(':', "_"));
    path.try_into()
        .map_err(|error: zvariant::Error| system_error(error.into()))
}

async fn connect_device(bus: &Bus, path: &OwnedObjectPath) -> Result<(), DeviceError> {
    match send(bus, path, DEVICE, "Connect", &()).await {
        Ok(_) => Ok(()),
        Err(error) => match bluez_error(&error) {
            Some(("AlreadyConnected", _)) => Ok(()),
            // Out of range, off, or not taking connections: the text differs
            // by controller and kernel.
            Some(("Failed" | "ConnectionAttemptFailed", _)) => Err(DeviceError::Unavailable),
            _ => Err(system_error(error)),
        },
    }
}

/// Disconnects the device when dropped, also halfway to a connection.
struct Attempt {
    bus: Bus,
    path: OwnedObjectPath,
    disconnects: bool,
}

impl Attempt {
    /// The device is gone already.
    fn forget(mut self) {
        self.disconnects = false;
    }

    async fn end(mut self) {
        if std::mem::take(&mut self.disconnects) {
            let _ = call(&self.bus, &self.path, DEVICE, "Disconnect", &()).await;
        }
    }
}

impl Drop for Attempt {
    fn drop(&mut self) {
        if std::mem::take(&mut self.disconnects) {
            let bus = self.bus.clone();
            let mut last_chance = LastChance(Some(self.path.clone()));
            run(async move {
                if let Some(path) = last_chance.0.take() {
                    let _ = call(&bus, &path, DEVICE, "Disconnect", &()).await;
                }
            });
        }
    }
}

/// Disconnects the device if the application's runtime ends before it gets to
/// it. Unlike scans, BlueZ keeps connections when a program ends.
struct LastChance(Option<OwnedObjectPath>);

impl Drop for LastChance {
    fn drop(&mut self) {
        let Some(path) = self.0.take() else {
            return;
        };
        let send = async {
            let bus = Bus::system().await?;
            let disconnect = Message::method_call(path, "Disconnect")?
                .destination(BLUEZ)?
                .interface(DEVICE)?
                // The answer would take two seconds.
                .with_flags(Flags::NoReplyExpected)?
                .build(&())?;
            bus.send(&disconnect).await
        };
        // The runtime that ends can do nothing more.
        let sender = std::thread::spawn(move || {
            let runtime = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build();
            if let Ok(runtime) = runtime {
                let _ = runtime.block_on(async { timeout(Duration::from_secs(1), send).await });
            }
        });
        let _ = sender.join();
    }
}

fn service_of(known: &Objects, characteristic: &Fields) -> Option<Uuid> {
    let service: OwnedObjectPath = get(characteristic, "Service")?;
    uuid(known.get(&service)?.get(SERVICE)?)
}

fn uuid(fields: &Fields) -> Option<Uuid> {
    get::<String>(fields, "UUID")?.parse().ok()
}

fn flags(fields: &Fields) -> Properties {
    let names: Vec<String> = get(fields, "Flags").unwrap_or_default();
    names
        .iter()
        .map(|name| match name.as_str() {
            "read" => Properties::READ,
            "write" => Properties::WRITE,
            "write-without-response" => Properties::WRITE_WITHOUT_RESPONSE,
            "notify" => Properties::NOTIFY,
            "indicate" => Properties::INDICATE,
            _ => Properties::empty(),
        })
        .collect()
}

async fn system_bus() -> Result<Bus, DeviceError> {
    // Containers and small systems have none.
    Bus::system().await.map_err(|_| DeviceError::Unavailable)
}

async fn objects(bus: &Bus) -> Result<Objects, DeviceError> {
    let root = OwnedObjectPath::default();
    body(&call(bus, &root, OBJECTS, "GetManagedObjects", &()).await?)
}

fn powered_adapter(objects: &Objects) -> Result<OwnedObjectPath, DeviceError> {
    objects
        .iter()
        .filter(|(_, interfaces)| {
            interfaces
                .get(ADAPTER)
                .is_some_and(|adapter| is(adapter, "Powered", true))
        })
        .map(|(path, _)| path)
        .min_by_key(|path| path.as_str())
        .cloned()
        .ok_or(DeviceError::Unavailable)
}

enum Signal {
    Added(OwnedObjectPath, Interfaces),
    /// The interface and what it changed to.
    Changed(OwnedObjectPath, String, Fields),
}

fn signal(
    interface: &'static str,
    member: &'static str,
) -> Result<zbus::match_rule::Builder<'static>, DeviceError> {
    MatchRule::builder()
        .msg_type(Type::Signal)
        .sender(BLUEZ)
        .and_then(|rule| rule.interface(interface))
        .and_then(|rule| rule.member(member))
        .map_err(system_error)
}

/// Listens to `rules`, and to the end of BlueZ itself.
async fn listen<const N: usize>(
    bus: &Bus,
    rules: [MatchRule<'static>; N],
) -> Result<SelectAll<MessageStream>, DeviceError> {
    let owner = MatchRule::builder()
        .msg_type(Type::Signal)
        .sender(DBUS)
        .and_then(|rule| rule.interface(DBUS))
        .and_then(|rule| rule.member("NameOwnerChanged"))
        .and_then(|rule| rule.arg(0, BLUEZ))
        .map_err(system_error)?
        .build();
    let mut signals = SelectAll::new();
    for rule in rules.into_iter().chain([owner]) {
        let stream = MessageStream::for_match_rule(rule, bus, Some(SIGNALS)).await;
        signals.push(stream.map_err(system_error)?);
    }
    Ok(signals)
}

/// Fails when BlueZ or the bus ended.
async fn next_signal(signals: &mut SelectAll<MessageStream>) -> Result<Signal, DeviceError> {
    loop {
        let message = signals
            .next()
            .await
            .ok_or(DeviceError::Unavailable)?
            .map_err(system_error)?;
        let header = message.header();
        match header.member().map(|member| member.as_str()) {
            Some("InterfacesAdded") => {
                let (path, interfaces) = body(&message)?;
                return Ok(Signal::Added(path, interfaces));
            }
            Some("PropertiesChanged") => {
                let (interface, fields, _): (String, Fields, Vec<String>) = body(&message)?;
                if let Some(path) = header.path() {
                    return Ok(Signal::Changed(path.to_owned().into(), interface, fields));
                }
            }
            _ => return Err(DeviceError::Unavailable),
        }
    }
}

async fn call<B: serde::Serialize + zvariant::DynamicType>(
    bus: &Bus,
    path: &OwnedObjectPath,
    interface: &str,
    method: &str,
    body: &B,
) -> Result<Message, DeviceError> {
    send(bus, path, interface, method, body)
        .await
        .map_err(system_error)
}

async fn send<B: serde::Serialize + zvariant::DynamicType>(
    bus: &Bus,
    path: &OwnedObjectPath,
    interface: &str,
    method: &str,
    body: &B,
) -> zbus::Result<Message> {
    bus.call_method(Some(BLUEZ), path, Some(interface), method, body)
        .await
}

fn body<T>(message: &Message) -> Result<T, DeviceError>
where
    T: for<'de> serde::Deserialize<'de> + zvariant::Type,
{
    message.body().deserialize().map_err(system_error)
}

/// The end of the name of a BlueZ error, and its message.
fn bluez_error(error: &zbus::Error) -> Option<(&str, &str)> {
    let zbus::Error::MethodError(name, message, _) = error else {
        return None;
    };
    let name = name.as_str().strip_prefix("org.bluez.Error.")?;
    Some((name, message.as_deref().unwrap_or(name)))
}

/// The number in the Bluetooth standard. BlueZ says some of them in words.
fn code(name: &str, message: &str) -> i64 {
    match (name, message) {
        (_, "Read not permitted") => 0x02,
        (_, "Write not permitted") => 0x03,
        (_, "Not paired") => 0x05,
        (_, "Invalid offset") => 0x07,
        ("NotAuthorized", _) => 0x08,
        (_, "Invalid Length") => 0x0D,
        // "Operation failed with ATT error: 0x0e"
        _ => message
            .rsplit_once("0x")
            .and_then(|(_, code)| i64::from_str_radix(code.trim(), 16).ok())
            .unwrap_or(0),
    }
}

fn system_error(error: zbus::Error) -> DeviceError {
    match bluez_error(&error) {
        // Another program is subscribed.
        Some(("InProgress", _) | ("NotPermitted", "Notify acquired")) => DeviceError::Busy,
        Some(("NotReady" | "NotConnected", _) | (_, "Not connected")) => DeviceError::Unavailable,
        Some((name, message)) => DeviceError::Platform {
            code: code(name, message),
            message: format!("{name}: {message}"),
        },
        None => match &error {
            // BlueZ is not installed, does not run, or the computer has no
            // Bluetooth, for which the bus cannot start it.
            zbus::Error::MethodError(name, ..)
                if matches!(
                    name.as_str(),
                    "org.freedesktop.DBus.Error.ServiceUnknown"
                        | "org.freedesktop.DBus.Error.NameHasNoOwner"
                        | "org.freedesktop.DBus.Error.NoReply"
                        | "org.freedesktop.DBus.Error.TimedOut"
                ) || name.starts_with("org.freedesktop.DBus.Error.Spawn.")
                    || name.starts_with("org.freedesktop.systemd1.") =>
            {
                DeviceError::Unavailable
            }
            _ => DeviceError::Platform {
                code: 0,
                message: error.to_string(),
            },
        },
    }
}
