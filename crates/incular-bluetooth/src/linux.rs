//! Linux: the BlueZ service, over the system's D-Bus.
//!
//! Every scan and every connection has a bus connection of its own. BlueZ
//! counts scans and subscriptions by it, so they neither mix with each other
//! nor outlive this process, however it ends.

use crate::{
    Advertisement, BluetoothCapabilities, BluetoothRequest, Characteristic, ConnectReply,
    ConnectionLink, ConnectionRequest, DeviceId, OperationReply, Properties, ScanFilter, ScanSink,
    Uuid, within_time,
};
use futures_util::{StreamExt as _, stream::SelectAll};
use incular_platform::device::{DeviceError, spawn};
use std::{
    collections::{BTreeMap, HashMap},
    os::fd::OwnedFd,
    sync::{Arc, Mutex, PoisonError},
};
use tokio::{io::Interest, net::UnixDatagram, sync::oneshot};
use zbus::{
    Connection as Bus, MatchRule, Message, MessageStream,
    message::Type,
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
        let services: Vec<String> = filter.services.iter().map(Uuid::to_string).collect();
        let options = HashMap::from([
            ("Transport", Value::from("le")),
            ("UUIDs", Value::from(services)),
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
    let peer = match within_time(&reply, Peer::connect(&device)).await {
        Ok(peer) => peer,
        Err(error) => return reply.fail(error),
    };
    let (disconnect, mut asked_to_disconnect) = oneshot::channel::<()>();
    let disconnect = Mutex::new(Some(disconnect));
    let paths: Arc<[OwnedObjectPath]> = peer.paths.into();
    let bus = peer.bus.clone();
    let mut kept_link = None;
    reply.connected(peer.characteristics, peer.max_write, |link| {
        kept_link = Some(link.clone());
        let subscriptions = Arc::new(Mutex::new(BTreeMap::new()));
        move |request| match request {
            ConnectionRequest::Disconnect => {
                let mut disconnect = disconnect.lock().unwrap_or_else(PoisonError::into_inner);
                drop(disconnect.take());
            }
            request => run(operate(
                bus.clone(),
                paths.clone(),
                subscriptions.clone(),
                link.clone(),
                request,
            )),
        }
    });
    let mut signals = peer.signals;
    loop {
        let signal = tokio::select! {
            _ = &mut asked_to_disconnect => break,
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
    }
    peer.attempt.end().await;
}

/// Subscriptions by the index of their characteristic. Dropping the sender
/// ends one.
type Subscriptions = Arc<Mutex<BTreeMap<usize, oneshot::Sender<()>>>>;

async fn operate(
    bus: Bus,
    paths: Arc<[OwnedObjectPath]>,
    subscriptions: Subscriptions,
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
            subscribe(&bus, path, &subscriptions, &link, characteristic, reply).await;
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
            drop(ended);
            reply.send(Ok(()));
        }
        ConnectionRequest::Disconnect => {}
    }
}

/// BlueZ writes each value to a socket of its own. Its other way, a changed
/// property, also happens when any program reads the value.
async fn subscribe(
    bus: &Bus,
    path: &OwnedObjectPath,
    subscriptions: &Subscriptions,
    link: &ConnectionLink,
    characteristic: Characteristic,
    reply: OperationReply<()>,
) {
    let options = HashMap::<&str, Value<'_>>::new();
    let socket = call(bus, path, CHARACTERISTIC, "AcquireNotify", &(options,))
        .await
        .and_then(|message| {
            let (socket, _mtu): (zvariant::OwnedFd, u16) = body(&message)?;
            values_socket(socket.into())
        });
    let socket = match socket {
        Ok(socket) => socket,
        Err(error) => return reply.send(Err(error)),
    };
    let (stop, mut stopped) = oneshot::channel::<()>();
    subscriptions
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .insert(characteristic.index(), stop);
    let link = link.clone();
    run(async move {
        let mut buffer = [0; 517];
        loop {
            let ready = tokio::select! {
                _ = &mut stopped => return,
                ready = socket.ready(Interest::READABLE) => ready,
            };
            let Ok(ready) = ready else {
                return;
            };
            match socket.try_recv(&mut buffer) {
                // BlueZ closed it, or the device sent an empty value.
                Ok(0) if ready.is_read_closed() => return,
                Ok(length) => link.changed(characteristic, buffer[..length].to_vec()),
                Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {}
                Err(_) => return,
            }
        }
    });
    reply.send(Ok(()));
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
    async fn connect(id: &DeviceId) -> Result<Self, DeviceError> {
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
        let attempt = Attempt {
            bus: bus.clone(),
            path: path.clone(),
            // Another program connected to it, and may still use it.
            disconnects: !was_connected,
        };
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
            let (bus, path) = (self.bus.clone(), self.path.clone());
            run(async move {
                let _ = call(&bus, &path, DEVICE, "Disconnect", &()).await;
            });
        }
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

fn system_error(error: zbus::Error) -> DeviceError {
    match bluez_error(&error) {
        Some(("InProgress", _)) => DeviceError::Busy,
        Some(("NotReady" | "NotConnected", _)) => DeviceError::Unavailable,
        Some((name, message)) => DeviceError::Platform {
            // "Operation failed with ATT error: 0x0e"
            code: message
                .rsplit_once("0x")
                .and_then(|(_, code)| i64::from_str_radix(code.trim(), 16).ok())
                .unwrap_or(0),
            message: format!("{name}: {message}"),
        },
        None => match &error {
            // BlueZ is not installed or does not run.
            zbus::Error::MethodError(name, ..)
                if matches!(
                    name.as_str(),
                    "org.freedesktop.DBus.Error.ServiceUnknown"
                        | "org.freedesktop.DBus.Error.NameHasNoOwner"
                        | "org.freedesktop.DBus.Error.NoReply"
                ) =>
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
