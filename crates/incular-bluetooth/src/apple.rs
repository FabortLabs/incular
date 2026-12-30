//! iOS and macOS: Core Bluetooth, on the main thread, where its objects live.

use crate::{
    Advertisement, BluetoothCapabilities, BluetoothRequest, Characteristic, ConnectReply,
    ConnectionLink, ConnectionRequest, DeviceId, OperationReply, Properties, ScanSink, Uuid,
    permit, within_time,
};
use incular_platform::{
    device::{DeviceError, on_ui_thread, post_to_ui_thread, spawn},
    permissions::Permission,
};
use objc2::{
    AnyThread, define_class, msg_send,
    rc::Retained,
    runtime::{AnyObject, NSObject, NSObjectProtocol, ProtocolObject},
};
use objc2_core_bluetooth::{
    CBAdvertisementDataLocalNameKey, CBAdvertisementDataManufacturerDataKey,
    CBAdvertisementDataOverflowServiceUUIDsKey, CBAdvertisementDataServiceDataKey,
    CBAdvertisementDataServiceUUIDsKey, CBAdvertisementDataTxPowerLevelKey, CBCentralManager,
    CBCentralManagerDelegate, CBCentralManagerScanOptionAllowDuplicatesKey, CBCharacteristic,
    CBCharacteristicWriteType, CBManagerState, CBPeripheral, CBPeripheralDelegate,
    CBPeripheralState, CBService, CBUUID,
};
use objc2_foundation::{NSArray, NSData, NSDictionary, NSError, NSNumber, NSString, NSUUID};
use std::{cell::RefCell, collections::HashMap};
use tokio::sync::oneshot;

/// iOS and macOS want one for the whole app. It lives as long as the app.
struct Central {
    manager: Retained<CBCentralManager>,
    delegate: Retained<Delegate>,
    /// Who waits to hear whether Bluetooth is on.
    waiting: Vec<oneshot::Sender<Result<(), DeviceError>>>,
    scans: Vec<(u64, ScanSink)>,
    next_scan: u64,
    peers: HashMap<DeviceId, Peer>,
}

thread_local! {
    /// Never borrowed while the app is called, which may call back.
    static CENTRAL: RefCell<Option<Central>> = const { RefCell::new(None) };
}

/// A device that connects or is connected.
struct Peer {
    peripheral: Retained<CBPeripheral>,
    connecting: Option<oneshot::Sender<Result<Found, DeviceError>>>,
    /// Services whose characteristics are not known yet.
    undiscovered: usize,
    /// By the numbers the app knows them by.
    characteristics: Vec<Retained<CBCharacteristic>>,
    link: Option<ConnectionLink>,
    operation: Option<Operation>,
}

struct Found {
    characteristics: Vec<Characteristic>,
    max_write: usize,
}

enum Operation {
    /// The index of the characteristic comes with it.
    Read(usize, OperationReply<Vec<u8>>),
    Write(OperationReply<()>),
    Notify(OperationReply<()>),
    /// Waits until the system takes more values.
    Send(usize, Retained<NSData>, OperationReply<()>),
}

impl Operation {
    fn refuse(self, error: DeviceError) {
        match self {
            Self::Read(_, reply) => reply.send(Err(error)),
            Self::Write(reply) | Self::Notify(reply) | Self::Send(_, _, reply) => {
                reply.send(Err(error));
            }
        }
    }
}

pub(crate) fn answer(request: BluetoothRequest) {
    match request {
        BluetoothRequest::Capabilities { reply } => {
            reply.send(Ok(BluetoothCapabilities::new(true, false)));
        }
        BluetoothRequest::Choose { reply, .. } => reply.send(Err(DeviceError::Unsupported)),
        BluetoothRequest::Scan { sink } => drop(spawn(async move {
            match powered().await {
                Ok(()) => post_to_ui_thread(move || start_scan(sink)),
                Err(error) => sink.fail(error),
            }
            Ok(())
        })),
        BluetoothRequest::Connect { device, reply } => drop(spawn(async move {
            connect(device, reply).await;
            Ok(())
        })),
    }
}

/// Runs `work` with the central, on the main thread.
fn with<T>(work: impl FnOnce(&mut Central) -> T) -> T {
    CENTRAL.with_borrow_mut(|central| {
        work(central.get_or_insert_with(|| {
            // SAFETY: a plain `NSObject` subclass without ivars.
            let delegate: Retained<Delegate> = unsafe { msg_send![Delegate::alloc(), init] };
            // SAFETY: `Central` keeps the delegate. Without a queue the calls
            // come on the main thread.
            let manager = unsafe {
                CBCentralManager::initWithDelegate_queue(
                    CBCentralManager::alloc(),
                    Some(ProtocolObject::from_ref(&*delegate)),
                    None,
                )
            };
            Central {
                manager,
                delegate,
                waiting: Vec::new(),
                scans: Vec::new(),
                next_scan: 0,
                peers: HashMap::new(),
            }
        }))
    })
}

/// Waits until the system says whether the app can use Bluetooth. The central
/// may only be made once the user has allowed it, or it would ask by itself.
async fn powered() -> Result<(), DeviceError> {
    permit().await?;
    let (sender, answer) = oneshot::channel();
    on_ui_thread(move || {
        with(|central| match state(central) {
            // The app may have ended meanwhile.
            Some(state) => drop(sender.send(state)),
            None => central.waiting.push(sender),
        });
        Ok(())
    })
    .await?;
    answer.await.unwrap_or(Err(DeviceError::Stopped))
}

/// `None` while the system finds out.
fn state(central: &Central) -> Option<Result<(), DeviceError>> {
    // SAFETY: a plain getter.
    match unsafe { central.manager.state() } {
        CBManagerState::PoweredOn => Some(Ok(())),
        CBManagerState::Unauthorized => Some(Err(DeviceError::PermissionDenied {
            permission: Permission::Bluetooth,
            can_ask_again: false,
        })),
        CBManagerState::PoweredOff | CBManagerState::Unsupported => {
            Some(Err(DeviceError::Unavailable))
        }
        _ => None,
    }
}

fn state_changed() {
    let (state, waiting, scans, peers) = with(|central| {
        let state = state(central);
        let waiting = if state.is_some() {
            std::mem::take(&mut central.waiting)
        } else {
            Vec::new()
        };
        // Without the radio the system forgets both, and often says nothing.
        let (scans, peers) = if state == Some(Ok(())) {
            (Vec::new(), HashMap::new())
        } else {
            (
                std::mem::take(&mut central.scans),
                std::mem::take(&mut central.peers),
            )
        };
        (state, waiting, scans, peers)
    });
    if let Some(state) = state {
        for sender in waiting {
            let _ = sender.send(state.clone());
        }
    }
    for (_, sink) in scans {
        sink.fail(DeviceError::Unavailable);
    }
    for peer in peers.into_values() {
        lose(peer);
    }
}

fn lose(peer: Peer) {
    if let Some(link) = &peer.link {
        link.disconnected();
    }
    // With it the operation that ran, whose drop now says why, and the way to
    // answer an attempt to connect.
    drop(peer);
}

fn start_scan(sink: ScanSink) {
    let id = with(|central| {
        // The user may have turned it off just now, which nobody would tell
        // this scan later.
        if state(central) != Some(Ok(())) {
            return None;
        }
        let id = central.next_scan;
        central.next_scan += 1;
        central.scans.push((id, sink.clone()));
        scan_for_all(central);
        Some(id)
    });
    let Some(id) = id else {
        return sink.fail(DeviceError::Unavailable);
    };
    // Runs now if the app stopped meanwhile.
    sink.on_stop(move || {
        post_to_ui_thread(move || {
            let stopped = with(|central| {
                let index = central.scans.iter().position(|(scan, _)| *scan == id)?;
                let stopped = central.scans.remove(index);
                scan_for_all(central);
                Some(stopped)
            });
            drop(stopped);
        });
    });
}

/// The central has one scan, which must serve all of the app's.
fn scan_for_all(central: &Central) {
    if central.scans.is_empty() {
        // SAFETY: takes no arguments.
        return unsafe { central.manager.stopScan() };
    }
    let filters = || central.scans.iter().map(|(_, sink)| sink.filter());
    let services = filters()
        .all(|filter| !filter.services.is_empty())
        .then(|| {
            let services: Vec<_> = filters()
                .flat_map(|filter| &filter.services)
                .map(|service| {
                    // SAFETY: the text is a UUID, which this requires.
                    unsafe { CBUUID::UUIDWithString(&NSString::from_str(&service.to_string())) }
                })
                .collect();
            NSArray::from_retained_slice(&services)
        });
    // Otherwise the system reports each device once, whatever it says later. The
    // sinks leave out what is not news.
    let repeats = NSNumber::new_bool(true);
    // SAFETY: a constant string of Core Bluetooth.
    let key = unsafe { CBCentralManagerScanOptionAllowDuplicatesKey };
    let options = NSDictionary::<NSString, AnyObject>::from_slices(&[key], &[&**repeats]);
    // SAFETY: the option takes a boolean number. This replaces a running scan.
    unsafe {
        central
            .manager
            .scanForPeripheralsWithServices_options(services.as_deref(), Some(&options));
    }
}

fn read_advertisement(
    peripheral: &CBPeripheral,
    data: &NSDictionary<NSString, AnyObject>,
    rssi: &NSNumber,
) -> Advertisement {
    let mut advertisement = Advertisement::new(id_of(peripheral));
    // 127 stands for unknown.
    advertisement.rssi = Some(rssi.as_i16()).filter(|rssi| *rssi != 127);
    // SAFETY: constant strings of Core Bluetooth, and a plain getter.
    let (name_key, power_key, service_keys, service_data_key, manufacturer_key, known_name) = unsafe {
        (
            CBAdvertisementDataLocalNameKey,
            CBAdvertisementDataTxPowerLevelKey,
            // The second has those of iPhone apps in the background.
            [
                CBAdvertisementDataServiceUUIDsKey,
                CBAdvertisementDataOverflowServiceUUIDsKey,
            ],
            CBAdvertisementDataServiceDataKey,
            CBAdvertisementDataManufacturerDataKey,
            peripheral.name(),
        )
    };
    advertisement.name = data
        .objectForKey(name_key)
        .and_then(|name| name.downcast::<NSString>().ok())
        .or(known_name)
        .map(|name| name.to_string());
    advertisement.tx_power = data
        .objectForKey(power_key)
        .and_then(|power| power.downcast::<NSNumber>().ok())
        .map(|power| power.as_i16());
    advertisement.services = service_keys
        .into_iter()
        .filter_map(|key| data.objectForKey(key)?.downcast::<NSArray>().ok())
        .flat_map(|services| services.to_vec())
        .filter_map(|service| read_uuid(&*service.downcast::<CBUUID>().ok()?))
        .collect();
    if let Some(services) = data
        .objectForKey(service_data_key)
        .and_then(|services| services.downcast::<NSDictionary>().ok())
    {
        let (services, values) = services.to_vecs();
        advertisement.service_data = services
            .into_iter()
            .zip(values)
            .filter_map(|(service, value)| {
                Some((
                    read_uuid(&*service.downcast::<CBUUID>().ok()?)?,
                    value.downcast::<NSData>().ok()?.to_vec(),
                ))
            })
            .collect();
    }
    if let Some(data) = data
        .objectForKey(manufacturer_key)
        .and_then(|data| data.downcast::<NSData>().ok())
        && let Some((company, data)) = data.to_vec().split_first_chunk()
    {
        advertisement.manufacturer_data = vec![(u16::from_le_bytes(*company), data.to_vec())];
    }
    advertisement
}

fn id_of(peripheral: &CBPeripheral) -> DeviceId {
    // SAFETY: a plain getter.
    let id = unsafe { peripheral.identifier() };
    DeviceId::new(Uuid::from_u128(u128::from_be_bytes(id.as_bytes())).to_string())
}

/// 2, 4 or 16 bytes.
fn read_uuid(uuid: &CBUUID) -> Option<Uuid> {
    // SAFETY: a plain getter.
    let bytes = unsafe { uuid.data() }.to_vec();
    let number = bytes
        .iter()
        .fold(0, |number, byte| number << 8 | u128::from(*byte));
    match bytes.len() {
        2 | 4 => u32::try_from(number).ok().map(Uuid::short),
        16 => Some(Uuid::from_u128(number)),
        _ => None,
    }
}

async fn connect(id: DeviceId, reply: ConnectReply) {
    // Written as `id_of` does, by which the system's news find the device.
    let Ok(uuid) = id.as_str().parse::<Uuid>() else {
        return reply.fail(DeviceError::Unavailable);
    };
    let id = DeviceId::new(uuid.to_string());
    if let Err(error) = powered().await {
        return reply.fail(error);
    }
    if reply.is_abandoned() {
        return reply.fail(DeviceError::Stopped);
    }
    let attempt = async {
        let (connecting, found) = oneshot::channel();
        let id = id.clone();
        on_ui_thread(move || with(|central| start_connecting(central, id, uuid, connecting)))
            .await?;
        // Dropped unsent when the device disconnects.
        found.await.unwrap_or(Err(DeviceError::Unavailable))
    };
    let found = match within_time(&reply, attempt).await {
        Ok(found) => found,
        Err(error) => {
            // In this order, so that a new attempt comes after.
            post_to_ui_thread(move || {
                drop(disconnect(&id));
                reply.fail(error);
            });
            return;
        }
    };
    post_to_ui_thread(move || {
        let mut kept_link = None;
        reply.connected(found.characteristics, found.max_write, |link| {
            kept_link = Some(link);
            let id = id.clone();
            move |request| {
                let id = id.clone();
                post_to_ui_thread(move || operate(&id, request));
            }
        });
        // It may have disconnected before the link was there to tell.
        let lost = with(|central| match central.peers.get_mut(&id) {
            Some(peer) => {
                peer.link = kept_link.take();
                None
            }
            None => kept_link.take(),
        });
        if let Some(link) = lost {
            link.disconnected();
        }
    });
}

fn start_connecting(
    central: &mut Central,
    id: DeviceId,
    uuid: Uuid,
    connecting: oneshot::Sender<Result<Found, DeviceError>>,
) -> Result<(), DeviceError> {
    let uuid = NSUUID::from_bytes(uuid.as_u128().to_be_bytes());
    // SAFETY: plain calls on the main thread; `Central` keeps the delegate,
    // which outlives every peripheral here.
    let peripheral = unsafe {
        let known = central
            .manager
            .retrievePeripheralsWithIdentifiers(&NSArray::from_retained_slice(&[uuid]));
        let peripheral = known.iter().next().ok_or(DeviceError::Unavailable)?;
        peripheral.setDelegate(Some(ProtocolObject::from_ref(&*central.delegate)));
        central.manager.connectPeripheral_options(&peripheral, None);
        peripheral
    };
    central.peers.insert(
        id,
        Peer {
            peripheral,
            connecting: Some(connecting),
            undiscovered: 0,
            characteristics: Vec::new(),
            link: None,
            operation: None,
        },
    );
    Ok(())
}

fn disconnect(id: &DeviceId) -> Option<Peer> {
    with(|central| {
        let peer = central.peers.remove(id)?;
        // SAFETY: plain calls on the main thread. This also ends an attempt.
        unsafe { central.manager.cancelPeripheralConnection(&peer.peripheral) };
        Some(peer)
    })
}

/// Takes what the system says about `peripheral` to its peer, if the app still
/// has one.
fn with_peer<T>(peripheral: &CBPeripheral, work: impl FnOnce(&mut Peer) -> Option<T>) -> Option<T> {
    let id = id_of(peripheral);
    with(|central| central.peers.get_mut(&id).and_then(work))
}

fn disconnected(peripheral: &CBPeripheral) {
    // SAFETY: a plain getter.
    if unsafe { peripheral.state() } == CBPeripheralState::Connecting {
        // The end of an earlier connection, after the app asked for a new one.
        return;
    }
    let id = id_of(peripheral);
    if let Some(peer) = with(|central| central.peers.remove(&id)) {
        lose(peer);
    }
}

/// `connect` disconnects then.
fn discovery_failed(peripheral: &CBPeripheral, error: &NSError) {
    if let Some(connecting) = with_peer(peripheral, |peer| peer.connecting.take()) {
        let _ = connecting.send(Err(system_error(error)));
    }
}

/// The app would otherwise wait for characteristics that are gone.
fn services_changed(peripheral: &CBPeripheral, gone: &NSArray<CBService>) {
    let id = id_of(peripheral);
    let is_used = with(|central| {
        let peer = central.peers.get(&id);
        !gone.is_empty() && peer.is_some_and(|peer| !peer.characteristics.is_empty())
    });
    if is_used && let Some(peer) = disconnect(&id) {
        lose(peer);
    }
}

fn services_discovered(peripheral: &CBPeripheral) {
    // SAFETY: plain calls on the main thread.
    let services = unsafe { peripheral.services() }.map_or_else(Vec::new, |list| list.to_vec());
    with_peer(peripheral, |peer| {
        // Not for a change of the services later.
        peer.connecting.as_ref()?;
        peer.undiscovered = services.len();
        for service in &services {
            // SAFETY: as above; the service is the peripheral's.
            unsafe { peripheral.discoverCharacteristics_forService(None, service) };
        }
        Some(())
    });
    if services.is_empty() {
        all_discovered(peripheral);
    }
}

fn characteristics_discovered(peripheral: &CBPeripheral) {
    let is_last = with_peer(peripheral, |peer| {
        peer.undiscovered = peer.undiscovered.saturating_sub(1);
        Some(peer.undiscovered == 0)
    });
    if is_last == Some(true) {
        all_discovered(peripheral);
    }
}

fn all_discovered(peripheral: &CBPeripheral) {
    let connected = with_peer(peripheral, |peer| {
        let connecting = peer.connecting.take()?;
        let mut found = Vec::new();
        // SAFETY: plain getters on the main thread.
        unsafe {
            for service in peripheral.services().iter().flat_map(|list| list.iter()) {
                let Some(service_uuid) = read_uuid(&service.UUID()) else {
                    continue;
                };
                let characteristics = service.characteristics();
                for characteristic in characteristics.iter().flat_map(|list| list.iter()) {
                    let Some(uuid) = read_uuid(&characteristic.UUID()) else {
                        continue;
                    };
                    // The bits are those of the standard.
                    let [bits, ..] = characteristic.properties().0.to_le_bytes();
                    let properties = Properties::from_bits_truncate(bits);
                    found.push(Characteristic::new(service_uuid, uuid, properties));
                    peer.characteristics.push(characteristic);
                }
            }
        }
        // SAFETY: a plain getter.
        let max_write = unsafe {
            peripheral.maximumWriteValueLengthForType(CBCharacteristicWriteType::WithoutResponse)
        };
        let found = Found {
            characteristics: found,
            max_write,
        };
        Some((connecting, found))
    });
    if let Some((connecting, found)) = connected {
        // Should nobody wait, `connect` has disconnected.
        let _ = connecting.send(Ok(found));
    }
}

fn operate(id: &DeviceId, request: ConnectionRequest) {
    if let ConnectionRequest::Disconnect(until_done) = request {
        drop(disconnect(id));
        return drop(until_done);
    }
    // Without a peer the request is dropped, which says that the device is
    // gone. Not under the borrow: the app may hear of it at once.
    let left = with(|central| match central.peers.get_mut(id) {
        Some(peer) => start_operation(peer, request),
        None => Some(request),
    });
    drop(left);
    send_waiting(id);
}

fn start_operation(peer: &mut Peer, request: ConnectionRequest) -> Option<ConnectionRequest> {
    let peripheral = &peer.peripheral;
    let operation = match request {
        ConnectionRequest::Read {
            characteristic,
            reply,
        } => {
            let index = characteristic.index();
            // SAFETY: here and below, the characteristic is the peripheral's.
            unsafe { peripheral.readValueForCharacteristic(&peer.characteristics[index]) };
            Operation::Read(index, reply)
        }
        ConnectionRequest::Write {
            characteristic,
            value,
            with_response,
            reply,
        } => {
            let index = characteristic.index();
            let value = NSData::from_vec(value);
            if with_response {
                // SAFETY: as above.
                unsafe {
                    peripheral.writeValue_forCharacteristic_type(
                        &value,
                        &peer.characteristics[index],
                        CBCharacteristicWriteType::WithResponse,
                    );
                }
                Operation::Write(reply)
            } else {
                Operation::Send(index, value, reply)
            }
        }
        ConnectionRequest::Notify {
            characteristic,
            enabled,
            reply,
        } => {
            let characteristic = &peer.characteristics[characteristic.index()];
            // SAFETY: as above.
            unsafe { peripheral.setNotifyValue_forCharacteristic(enabled, characteristic) };
            Operation::Notify(reply)
        }
        ConnectionRequest::Disconnect(_) => return Some(request),
    };
    peer.operation = Some(operation);
    None
}

/// Sends the value that waits, if the system takes it now.
fn send_waiting(id: &DeviceId) {
    let sent = with(|central| {
        let peer = central.peers.get_mut(id)?;
        // SAFETY: a plain getter.
        if !unsafe { peer.peripheral.canSendWriteWithoutResponse() } {
            return None;
        }
        let Operation::Send(index, value, reply) = peer
            .operation
            .take_if(|operation| matches!(operation, Operation::Send(..)))?
        else {
            return None;
        };
        // SAFETY: the characteristic is the peripheral's.
        unsafe {
            peer.peripheral.writeValue_forCharacteristic_type(
                &value,
                &peer.characteristics[index],
                CBCharacteristicWriteType::WithoutResponse,
            );
        }
        Some(reply)
    });
    if let Some(reply) = sent {
        reply.send(Ok(()));
    }
}

/// A read or a change brought a value. The system does not say which; when it
/// could be both, the next one is there for the other.
fn value_updated(
    peripheral: &CBPeripheral,
    characteristic: &CBCharacteristic,
    error: Option<&NSError>,
) {
    enum Target {
        Read(OperationReply<Vec<u8>>),
        Change(ConnectionLink, u32),
    }
    let target = with_peer(peripheral, |peer| {
        let index = peer
            .characteristics
            .iter()
            .position(|known| std::ptr::eq(&**known, characteristic))?;
        let read = peer
            .operation
            .take_if(|operation| matches!(operation, Operation::Read(read, _) if *read == index));
        if let Some(Operation::Read(_, reply)) = read {
            return Some(Target::Read(reply));
        }
        Some(Target::Change(
            peer.link.clone()?,
            u32::try_from(index).ok()?,
        ))
    });
    let value = || {
        // SAFETY: a plain getter.
        unsafe { characteristic.value() }.map_or_else(Vec::new, |value| value.to_vec())
    };
    match target {
        Some(Target::Read(reply)) => {
            reply.send(error.map_or_else(|| Ok(value()), |error| Err(system_error(error))))
        }
        Some(Target::Change(link, index)) if error.is_none() => link.changed_at(index, value()),
        _ => {}
    }
}

/// The write or the subscription ended.
fn operation_ended(peripheral: &CBPeripheral, error: Option<&NSError>) {
    let operation = with_peer(peripheral, |peer| {
        peer.operation
            .take_if(|operation| matches!(operation, Operation::Write(_) | Operation::Notify(_)))
    });
    match (operation, error) {
        (Some(operation), Some(error)) => operation.refuse(system_error(error)),
        (Some(Operation::Write(reply) | Operation::Notify(reply)), None) => reply.send(Ok(())),
        _ => {}
    }
}

fn system_error(error: &NSError) -> DeviceError {
    DeviceError::Platform {
        code: error.code() as i64,
        message: error.localizedDescription().to_string(),
    }
}

define_class!(
    #[unsafe(super(NSObject))]
    #[name = "IncularBluetoothDelegate"]
    struct Delegate;

    unsafe impl NSObjectProtocol for Delegate {}

    unsafe impl CBCentralManagerDelegate for Delegate {
        #[unsafe(method(centralManagerDidUpdateState:))]
        fn state(&self, _central: &CBCentralManager) {
            state_changed();
        }

        #[unsafe(method(centralManager:didDiscoverPeripheral:advertisementData:RSSI:))]
        fn discovered(
            &self,
            _central: &CBCentralManager,
            peripheral: &CBPeripheral,
            data: &NSDictionary<NSString, AnyObject>,
            rssi: &NSNumber,
        ) {
            let advertisement = read_advertisement(peripheral, data, rssi);
            let sinks: Vec<_> =
                with(|central| central.scans.iter().map(|(_, sink)| sink.clone()).collect());
            for sink in sinks {
                sink.found(advertisement.clone());
            }
        }

        #[unsafe(method(centralManager:didConnectPeripheral:))]
        fn connected(&self, _central: &CBCentralManager, peripheral: &CBPeripheral) {
            with_peer(peripheral, |peer| {
                // SAFETY: a plain call on the main thread.
                unsafe { peer.peripheral.discoverServices(None) };
                Some(())
            });
        }

        #[unsafe(method(centralManager:didFailToConnectPeripheral:error:))]
        fn failed(
            &self,
            _central: &CBCentralManager,
            peripheral: &CBPeripheral,
            _error: Option<&NSError>,
        ) {
            disconnected(peripheral);
        }

        #[unsafe(method(centralManager:didDisconnectPeripheral:error:))]
        fn disconnected(
            &self,
            _central: &CBCentralManager,
            peripheral: &CBPeripheral,
            _error: Option<&NSError>,
        ) {
            disconnected(peripheral);
        }
    }

    unsafe impl CBPeripheralDelegate for Delegate {
        #[unsafe(method(peripheral:didDiscoverServices:))]
        fn services(&self, peripheral: &CBPeripheral, error: Option<&NSError>) {
            match error {
                Some(error) => discovery_failed(peripheral, error),
                None => services_discovered(peripheral),
            }
        }

        #[unsafe(method(peripheral:didModifyServices:))]
        fn services_changed(&self, peripheral: &CBPeripheral, gone: &NSArray<CBService>) {
            services_changed(peripheral, gone);
        }

        #[unsafe(method(peripheral:didDiscoverCharacteristicsForService:error:))]
        fn characteristics(
            &self,
            peripheral: &CBPeripheral,
            _service: &CBService,
            error: Option<&NSError>,
        ) {
            match error {
                Some(error) => discovery_failed(peripheral, error),
                None => characteristics_discovered(peripheral),
            }
        }

        #[unsafe(method(peripheral:didUpdateValueForCharacteristic:error:))]
        fn value(
            &self,
            peripheral: &CBPeripheral,
            characteristic: &CBCharacteristic,
            error: Option<&NSError>,
        ) {
            value_updated(peripheral, characteristic, error);
        }

        #[unsafe(method(peripheral:didWriteValueForCharacteristic:error:))]
        fn written(
            &self,
            peripheral: &CBPeripheral,
            _characteristic: &CBCharacteristic,
            error: Option<&NSError>,
        ) {
            operation_ended(peripheral, error);
        }

        #[unsafe(method(peripheral:didUpdateNotificationStateForCharacteristic:error:))]
        fn notifying(
            &self,
            peripheral: &CBPeripheral,
            _characteristic: &CBCharacteristic,
            error: Option<&NSError>,
        ) {
            operation_ended(peripheral, error);
        }

        #[unsafe(method(peripheralIsReadyToSendWriteWithoutResponse:))]
        fn ready(&self, peripheral: &CBPeripheral) {
            send_waiting(&id_of(peripheral));
        }
    }
);
