//! Windows: the WinRT Bluetooth classes, which need no package identity.

use crate::{
    Advertisement, BluetoothCapabilities, BluetoothRequest, Characteristic, ConnectReply,
    ConnectionLink, ConnectionRequest, DeviceId, Disconnecting, Properties, ScanSink, Uuid, record,
    within_time,
};
use incular_platform::device::{DeviceError, spawn};
use std::{
    collections::BTreeMap,
    future::IntoFuture,
    sync::{Arc, Mutex, PoisonError},
};
use tokio::sync::{mpsc, watch};
use windows::{
    Devices::Bluetooth::{
        Advertisement::{
            BluetoothLEAdvertisementReceivedEventArgs, BluetoothLEAdvertisementWatcher,
            BluetoothLEAdvertisementWatcherStoppedEventArgs, BluetoothLEScanningMode,
        },
        BluetoothAddressType, BluetoothCacheMode, BluetoothConnectionStatus, BluetoothError,
        BluetoothLEDevice,
        GenericAttributeProfile::{
            GattCharacteristic, GattClientCharacteristicConfigurationDescriptorValue,
            GattCommunicationStatus, GattDeviceService, GattSession, GattValueChangedEventArgs,
            GattWriteOption, GattWriteResult,
        },
    },
    Foundation::{IReference, TypedEventHandler},
    Storage::Streams::{DataReader, DataWriter, IBuffer},
    core::{HRESULT, Ref},
};

pub(crate) fn answer(request: BluetoothRequest) {
    match request {
        BluetoothRequest::Capabilities { reply } => {
            reply.send(Ok(BluetoothCapabilities::new(true, false)));
        }
        BluetoothRequest::Choose { reply, .. } => reply.send(Err(DeviceError::Unsupported)),
        BluetoothRequest::Scan { sink } => scan(sink),
        BluetoothRequest::Connect { device, reply } => run(connect(device, reply)),
    }
}

fn run(work: impl Future<Output = ()> + Send + 'static) {
    drop(spawn(async move {
        work.await;
        Ok(())
    }));
}

fn scan(sink: ScanSink) {
    let (heard, ended) = (sink.clone(), sink.clone());
    let watcher = Watcher::start(
        move |advertisement| heard.found(advertisement),
        move |error| ended.fail(error),
    );
    match watcher {
        Ok(watcher) => sink.on_stop(move || drop(watcher)),
        Err(error) => sink.fail(error),
    }
}

/// Listens until dropped.
///
/// It takes every device: a filter of Windows looks at each packet by itself,
/// and devices spread what they say over two.
struct Watcher(BluetoothLEAdvertisementWatcher);

impl Watcher {
    fn start(
        heard: impl Fn(Advertisement) + Send + 'static,
        ended: impl Fn(DeviceError) + Send + 'static,
    ) -> Result<Self, DeviceError> {
        let watcher = BluetoothLEAdvertisementWatcher::new().map_err(system_error)?;
        let start = || {
            // Asks the devices for the second packet, often the one with the
            // name.
            watcher.SetScanningMode(BluetoothLEScanningMode::Active)?;
            // Since Windows 10 2004, and only some radios can.
            let _ = watcher.SetAllowExtendedAdvertisements(true);
            watcher.Received(&TypedEventHandler::new(
                move |_, packet: Ref<'_, BluetoothLEAdvertisementReceivedEventArgs>| {
                    if let Some(advertisement) = packet.as_ref().and_then(read_packet) {
                        heard(advertisement);
                    }
                    Ok(())
                },
            ))?;
            watcher.Stopped(&TypedEventHandler::new(
                move |_, stopped: Ref<'_, BluetoothLEAdvertisementWatcherStoppedEventArgs>| {
                    let error = stopped.ok()?.Error()?;
                    if error != BluetoothError::Success {
                        ended(bluetooth_error(error));
                    }
                    Ok(())
                },
            ))?;
            watcher.Start()
        };
        start().map_err(system_error)?;
        Ok(Self(watcher))
    }
}

impl Drop for Watcher {
    fn drop(&mut self) {
        // Fails when Windows stopped it before.
        let _ = self.0.Stop();
    }
}

/// `None` for a device that hides its address, which nothing could connect to.
fn read_packet(packet: &BluetoothLEAdvertisementReceivedEventArgs) -> Option<Advertisement> {
    let read = || {
        // Windows 10 tells the type since version 2004.
        let kind = packet
            .BluetoothAddressType()
            .unwrap_or(BluetoothAddressType::Unspecified);
        let id = device_id(packet.BluetoothAddress()?, kind);
        let mut fields = Vec::with_capacity(64);
        for section in packet.Advertisement()?.DataSections()? {
            let data = bytes(&section.Data()?)?;
            // The length counts the type, and always fits: it came as a byte.
            if let Ok(length) = u8::try_from(data.len() + 1) {
                fields.extend([length, section.DataType()?]);
                fields.extend(data);
            }
        }
        let strength = packet.RawSignalStrengthInDBm()?;
        Ok::<_, windows::core::Error>(record::advertisement(id, strength, &fields))
    };
    let is_anonymous = packet.IsAnonymous().unwrap_or(false);
    (!is_anonymous).then(read)?.ok()
}

/// Ends the address of a device that made it up itself. The same number could
/// be the real address of another, and Windows wants to know.
const RANDOM: &str = "-random";

/// Ends an address of which Windows did not say that.
const UNSPECIFIED: &str = "-unspecified";

fn device_id(address: u64, kind: BluetoothAddressType) -> DeviceId {
    let [_, _, a, b, c, d, e, f] = address.to_be_bytes();
    let end = match kind {
        BluetoothAddressType::Random => RANDOM,
        BluetoothAddressType::Unspecified => UNSPECIFIED,
        _ => "",
    };
    DeviceId::new(format!(
        "{a:02X}:{b:02X}:{c:02X}:{d:02X}:{e:02X}:{f:02X}{end}"
    ))
}

fn address(id: &DeviceId) -> Option<(u64, BluetoothAddressType)> {
    let id = id.as_str();
    let (address, kind) = if let Some(address) = id.strip_suffix(RANDOM) {
        (address, BluetoothAddressType::Random)
    } else if let Some(address) = id.strip_suffix(UNSPECIFIED) {
        (address, BluetoothAddressType::Unspecified)
    } else {
        (id, BluetoothAddressType::Public)
    };
    let address = u64::from_str_radix(&address.replace(':', ""), 16).ok()?;
    Some((address, kind))
}

async fn connect(id: DeviceId, reply: ConnectReply) {
    let peer = match within_time(&reply, Peer::connect(&id)).await {
        Ok(peer) => peer,
        Err(error) => return reply.fail(error),
    };
    let Peer {
        open,
        mut state,
        characteristics,
        natives,
        max_write,
    } = peer;
    let natives: Arc<[GattCharacteristic]> = natives.into();
    let (disconnect, mut asked_to_disconnect) = mpsc::unbounded_channel::<Disconnecting>();
    let mut kept_link = None;
    reply.connected(characteristics, max_write, |link| {
        kept_link = Some(link.clone());
        let subscriptions = Subscriptions::default();
        move |request| match request {
            ConnectionRequest::Disconnect(until_done) => {
                let _ = disconnect.send(until_done);
            }
            request => run(operate(
                natives.clone(),
                subscriptions.clone(),
                link.clone(),
                request,
            )),
        }
    });
    let mut until_done = None;
    tokio::select! {
        asked = asked_to_disconnect.recv() => until_done = asked,
        // An error would mean that Windows dropped the handler.
        _ = state.wait_for(|is_lost| *is_lost) => {
            if let Some(link) = kept_link {
                link.disconnected();
            }
        }
    }
    drop(open);
    drop(until_done);
}

/// The handlers of changed values, by the index of their characteristic.
type Subscriptions = Arc<Mutex<BTreeMap<usize, i64>>>;

async fn operate(
    natives: Arc<[GattCharacteristic]>,
    subscriptions: Subscriptions,
    link: ConnectionLink,
    request: ConnectionRequest,
) {
    match request {
        ConnectionRequest::Read {
            characteristic,
            reply,
        } => reply.send(read(&natives[characteristic.index()]).await),
        ConnectionRequest::Write {
            characteristic,
            value,
            with_response,
            reply,
        } => {
            let native = &natives[characteristic.index()];
            reply.send(write(native, &value, with_response).await);
        }
        ConnectionRequest::Notify {
            characteristic,
            enabled: true,
            reply,
        } => {
            let native = &natives[characteristic.index()];
            let index = characteristic.index();
            // First, so that not even the first value is lost.
            let handler = match listen(native, characteristic, link) {
                Ok(handler) => handler,
                Err(error) => return reply.send(Err(system_error(error))),
            };
            let kind = if characteristic.properties().contains(Properties::NOTIFY) {
                GattClientCharacteristicConfigurationDescriptorValue::Notify
            } else {
                GattClientCharacteristicConfigurationDescriptorValue::Indicate
            };
            let configured = configure(native, kind).await;
            if configured.is_ok() {
                subscriptions
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .insert(index, handler);
            } else {
                let _ = native.RemoveValueChanged(handler);
            }
            reply.send(configured);
        }
        ConnectionRequest::Notify {
            characteristic,
            reply,
            ..
        } => {
            let native = &natives[characteristic.index()];
            let handler = subscriptions
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .remove(&characteristic.index());
            // Without one the subscription had failed.
            let Some(handler) = handler else {
                return reply.send(Ok(()));
            };
            let _ = native.RemoveValueChanged(handler);
            let off = GattClientCharacteristicConfigurationDescriptorValue::None;
            reply.send(configure(native, off).await);
        }
        ConnectionRequest::Disconnect(_) => {}
    }
}

/// Passes on changed values, once the device sends them.
fn listen(
    native: &GattCharacteristic,
    characteristic: Characteristic,
    link: ConnectionLink,
) -> windows::core::Result<i64> {
    native.ValueChanged(&TypedEventHandler::new(
        move |_, change: Ref<'_, GattValueChangedEventArgs>| {
            let value = bytes(&change.ok()?.CharacteristicValue()?)?;
            link.changed(characteristic, value);
            Ok(())
        },
    ))
}

async fn read(native: &GattCharacteristic) -> Result<Vec<u8>, DeviceError> {
    let read = wait(native.ReadValueWithCacheModeAsync(BluetoothCacheMode::Uncached)).await?;
    check(read.Status(), || read.ProtocolError())?;
    read.Value()
        .and_then(|value| bytes(&value))
        .map_err(system_error)
}

async fn write(
    native: &GattCharacteristic,
    value: &[u8],
    with_response: bool,
) -> Result<(), DeviceError> {
    let kind = if with_response {
        GattWriteOption::WriteWithResponse
    } else {
        GattWriteOption::WriteWithoutResponse
    };
    let written =
        buffer(value).and_then(|value| native.WriteValueWithResultAndOptionAsync(&value, kind));
    check_write(&wait(written).await?)
}

async fn configure(
    native: &GattCharacteristic,
    kind: GattClientCharacteristicConfigurationDescriptorValue,
) -> Result<(), DeviceError> {
    let written = native.WriteClientCharacteristicConfigurationDescriptorWithResultAsync(kind);
    check_write(&wait(written).await?)
}

/// What Windows disconnects by: it has no call for it, and waits until the last
/// of these closes.
struct Open {
    device: BluetoothLEDevice,
    session: Option<GattSession>,
    services: Vec<GattDeviceService>,
}

impl Drop for Open {
    fn drop(&mut self) {
        for service in &self.services {
            let _ = service.Close();
        }
        if let Some(session) = &self.session {
            let _ = session.Close();
        }
        let _ = self.device.Close();
    }
}

/// A connected device.
struct Peer {
    open: Open,
    /// Becomes true when the device disconnects.
    state: watch::Receiver<bool>,
    characteristics: Vec<Characteristic>,
    natives: Vec<GattCharacteristic>,
    max_write: usize,
}

impl Peer {
    async fn connect(id: &DeviceId) -> Result<Self, DeviceError> {
        let mut open = Open {
            device: find(id).await?,
            session: None,
            services: Vec::new(),
        };
        let state = watch_state(&open.device).map_err(system_error)?;
        let session = open.device.BluetoothDeviceId().map_err(system_error)?;
        let session = wait(GattSession::FromDeviceIdAsync(&session)).await?;
        let session = open.session.insert(session);
        // Without it Windows disconnects a few seconds after the last
        // operation.
        session.SetMaintainConnection(true).map_err(system_error)?;

        // This connects, too. What Windows remembers may be from an older
        // version of the device.
        let uncached = BluetoothCacheMode::Uncached;
        let found = wait(open.device.GetGattServicesWithCacheModeAsync(uncached)).await?;
        check(found.Status(), || found.ProtocolError())?;
        open.services = found
            .Services()
            .map_err(system_error)?
            .into_iter()
            .collect();
        let mut characteristics = Vec::new();
        let mut natives = Vec::new();
        for service in &open.services {
            let uuid = service.Uuid().map_err(system_error)?;
            let found = wait(service.GetCharacteristicsWithCacheModeAsync(uncached)).await?;
            let status = found.Status().map_err(system_error)?;
            // Windows keeps some to itself, such as those of keyboards.
            if status == GattCommunicationStatus::AccessDenied {
                continue;
            }
            check(Ok(status), || found.ProtocolError())?;
            for native in found.Characteristics().map_err(system_error)? {
                let described = native.Uuid().and_then(|characteristic| {
                    let bits = native.CharacteristicProperties()?.0;
                    Ok(Characteristic::new(
                        Uuid::from_u128(uuid.to_u128()),
                        Uuid::from_u128(characteristic.to_u128()),
                        // The bits of the standard, and others above them.
                        Properties::from_bits_truncate(bits.to_le_bytes()[0]),
                    ))
                });
                characteristics.push(described.map_err(system_error)?);
                natives.push(native);
            }
        }
        let largest_packet = open
            .session
            .as_ref()
            .and_then(|session| session.MaxPduSize().ok())
            .unwrap_or(23);
        if *state.borrow() {
            return Err(DeviceError::Unavailable);
        }
        Ok(Self {
            open,
            state,
            characteristics,
            natives,
            max_write: usize::from(largest_packet).saturating_sub(3),
        })
    }
}

/// Becomes true when the device disconnects.
fn watch_state(device: &BluetoothLEDevice) -> windows::core::Result<watch::Receiver<bool>> {
    let (lost, state) = watch::channel(false);
    device.ConnectionStatusChanged(&TypedEventHandler::new(
        move |device: Ref<'_, BluetoothLEDevice>, _| {
            if device.ok()?.ConnectionStatus()? == BluetoothConnectionStatus::Disconnected {
                let _ = lost.send(true);
            }
            Ok(())
        },
    ))?;
    Ok(state)
}

async fn find(id: &DeviceId) -> Result<BluetoothLEDevice, DeviceError> {
    let (address, kind) = address(id).ok_or(DeviceError::Unavailable)?;
    let open = || {
        if kind == BluetoothAddressType::Unspecified {
            return BluetoothLEDevice::FromBluetoothAddressAsync(address);
        }
        BluetoothLEDevice::FromBluetoothAddressWithBluetoothAddressTypeAsync(address, kind)
    };
    // Windows knows the devices that are paired or were heard lately, and has
    // no object for others.
    if let Ok(device) = wait(open()).await {
        return Ok(device);
    }
    let (heard, mut news) = mpsc::unbounded_channel();
    let ended = heard.clone();
    let wanted = id.clone();
    let watcher = Watcher::start(
        move |advertisement| {
            if advertisement.id == wanted {
                let _ = heard.send(Ok(()));
            }
        },
        move |error| {
            let _ = ended.send(Err(error));
        },
    )?;
    news.recv().await.unwrap_or(Err(DeviceError::Unavailable))?;
    let device = wait(open()).await;
    drop(watcher);
    device
}

async fn wait<T, O>(operation: windows::core::Result<O>) -> Result<T, DeviceError>
where
    O: IntoFuture<Output = windows::core::Result<T>>,
{
    operation
        .map_err(system_error)?
        .into_future()
        .await
        .map_err(system_error)
}

fn check_write(written: &GattWriteResult) -> Result<(), DeviceError> {
    check(written.Status(), || written.ProtocolError())
}

fn check(
    status: windows::core::Result<GattCommunicationStatus>,
    protocol_error: impl FnOnce() -> windows::core::Result<IReference<u8>>,
) -> Result<(), DeviceError> {
    let status = status.map_err(system_error)?;
    if status == GattCommunicationStatus::Success {
        return Ok(());
    }
    let code = protocol_error()
        .and_then(|code| code.Value())
        .map_or(0, i64::from);
    let message = match status {
        GattCommunicationStatus::Unreachable => return Err(DeviceError::Unavailable),
        GattCommunicationStatus::AccessDenied => "Windows denies access to the characteristic",
        // Windows does not pair by itself, unlike other systems.
        _ if matches!(code, 0x05 | 0x08 | 0x0C | 0x0F) => {
            "the Bluetooth device refused; it may first have to be paired in the settings of \
             Windows"
        }
        _ => "the Bluetooth device refused",
    };
    Err(DeviceError::Platform {
        code,
        message: message.into(),
    })
}

fn bytes(buffer: &IBuffer) -> windows::core::Result<Vec<u8>> {
    let mut bytes = vec![0; buffer.Length()? as usize];
    // Windows gives an empty buffer no memory.
    if !bytes.is_empty() {
        DataReader::FromBuffer(buffer)?.ReadBytes(&mut bytes)?;
    }
    Ok(bytes)
}

fn buffer(bytes: &[u8]) -> windows::core::Result<IBuffer> {
    let writer = DataWriter::new()?;
    writer.WriteBytes(bytes)?;
    writer.DetachBuffer()
}

fn bluetooth_error(error: BluetoothError) -> DeviceError {
    match error {
        BluetoothError::RadioNotAvailable
        | BluetoothError::DeviceNotConnected
        | BluetoothError::DisabledByPolicy
        | BluetoothError::DisabledByUser => DeviceError::Unavailable,
        BluetoothError::ResourceInUse => DeviceError::Busy,
        BluetoothError::NotSupported | BluetoothError::TransportNotSupported => {
            DeviceError::Unsupported
        }
        _ => DeviceError::Platform {
            code: error.0.into(),
            message: "Bluetooth failed".into(),
        },
    }
}

/// No radio, or it is off: `ERROR_DEVICE_NOT_AVAILABLE` and `ERROR_NOT_READY`.
const NO_RADIO: [HRESULT; 2] = [
    HRESULT(0x8007_10DF_u32.cast_signed()),
    HRESULT(0x8007_0015_u32.cast_signed()),
];

/// `RO_E_CLOSED`, after the connection ended.
const CLOSED: HRESULT = HRESULT(0x8000_0013_u32.cast_signed());

fn system_error(error: windows::core::Error) -> DeviceError {
    let code = error.code();
    // An answer without an object is an error without a code.
    if code.is_ok() || code == CLOSED || NO_RADIO.contains(&code) {
        return DeviceError::Unavailable;
    }
    DeviceError::Platform {
        code: code.0.into(),
        message: error.message(),
    }
}
