//! Browsers: Web Bluetooth, which only those based on Chromium have. The page
//! sees a device after the user picked it in the browser's dialog.

use crate::{
    BluetoothCapabilities, BluetoothRequest, Characteristic, ChosenDevice, ConnectReply,
    ConnectionLink, ConnectionRequest, DeviceId, Properties, ScanFilter, Uuid, within_time,
};
use incular_platform::{
    device::{DeviceError, DeviceReply},
    permissions::Permission,
};
use js_sys::{Array, DataView, Object, Promise, Reflect, Uint8Array};
use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    rc::Rc,
};
use wasm_bindgen::prelude::*;
use wasm_bindgen_futures::{JsFuture, spawn_local};

// `web-sys` has these only behind a compiler flag that every app would need.
#[wasm_bindgen]
extern "C" {
    type Bluetooth;

    #[wasm_bindgen(method, catch, js_name = requestDevice)]
    fn request_device(this: &Bluetooth, options: &Object) -> Result<Promise, JsValue>;
    #[wasm_bindgen(method, catch, js_name = getAvailability)]
    fn get_availability(this: &Bluetooth) -> Result<Promise, JsValue>;

    #[wasm_bindgen(extends = web_sys::EventTarget)]
    #[derive(Clone)]
    type BluetoothDevice;

    #[wasm_bindgen(method, getter)]
    fn id(this: &BluetoothDevice) -> String;
    #[wasm_bindgen(method, getter)]
    fn name(this: &BluetoothDevice) -> Option<String>;
    #[wasm_bindgen(method, getter)]
    fn gatt(this: &BluetoothDevice) -> Server;

    type Server;

    #[wasm_bindgen(method, getter)]
    fn connected(this: &Server) -> bool;
    #[wasm_bindgen(method, catch)]
    fn connect(this: &Server) -> Result<Promise, JsValue>;
    #[wasm_bindgen(method)]
    fn disconnect(this: &Server);
    #[wasm_bindgen(method, catch, js_name = getPrimaryServices)]
    fn get_primary_services(this: &Server) -> Result<Promise, JsValue>;

    type Service;

    #[wasm_bindgen(method, getter)]
    fn uuid(this: &Service) -> String;
    #[wasm_bindgen(method, catch, js_name = getCharacteristics)]
    fn get_characteristics(this: &Service) -> Result<Promise, JsValue>;

    #[wasm_bindgen(extends = web_sys::EventTarget)]
    #[derive(Clone)]
    type RemoteCharacteristic;

    #[wasm_bindgen(method, getter)]
    fn uuid(this: &RemoteCharacteristic) -> String;
    #[wasm_bindgen(method, getter)]
    fn properties(this: &RemoteCharacteristic) -> JsValue;
    #[wasm_bindgen(method, getter)]
    fn value(this: &RemoteCharacteristic) -> Option<DataView>;
    #[wasm_bindgen(method, catch, js_name = readValue)]
    fn read_value(this: &RemoteCharacteristic) -> Result<Promise, JsValue>;
    #[wasm_bindgen(method, catch, js_name = writeValueWithResponse)]
    fn write_with_response(
        this: &RemoteCharacteristic,
        value: &Uint8Array,
    ) -> Result<Promise, JsValue>;
    #[wasm_bindgen(method, catch, js_name = writeValueWithoutResponse)]
    fn write_without_response(
        this: &RemoteCharacteristic,
        value: &Uint8Array,
    ) -> Result<Promise, JsValue>;
    #[wasm_bindgen(method, catch, js_name = startNotifications)]
    fn start_notifications(this: &RemoteCharacteristic) -> Result<Promise, JsValue>;
    #[wasm_bindgen(method, catch, js_name = stopNotifications)]
    fn stop_notifications(this: &RemoteCharacteristic) -> Result<Promise, JsValue>;
}

/// Browsers don't tell how much fits, so what always does.
const MAX_WRITE_WITHOUT_RESPONSE: usize = 20;

const VALUE_CHANGED: &str = "characteristicvaluechanged";
const DISCONNECTED: &str = "gattserverdisconnected";

thread_local! {
    /// What the user picked since the page opened.
    static DEVICES: RefCell<HashMap<DeviceId, BluetoothDevice>> = RefCell::default();
    static CONNECTIONS: RefCell<HashMap<u64, Rc<Peer>>> = RefCell::default();
    static NEXT: Cell<u64> = const { Cell::new(0) };
}

/// Runs at once, so that a click still counts.
pub(crate) fn answer(request: BluetoothRequest) {
    match request {
        BluetoothRequest::Capabilities { reply } => {
            reply.send(Ok(BluetoothCapabilities::new(false, bluetooth().is_some())));
        }
        BluetoothRequest::Scan { sink } => sink.fail(DeviceError::Unsupported),
        BluetoothRequest::Choose { filter, reply } => choose(&filter, reply),
        BluetoothRequest::Connect { device, reply } => spawn_local(connect(device, reply)),
    }
}

fn bluetooth() -> Option<Bluetooth> {
    let navigator = web_sys::window()?.navigator();
    get(&navigator, "bluetooth").map(JsValue::unchecked_into)
}

fn choose(filter: &ScanFilter, reply: DeviceReply<Option<ChosenDevice>>) {
    let Some(bluetooth) = bluetooth() else {
        return reply.send(Err(DeviceError::Unsupported));
    };
    let is_clicked = web_sys::window()
        .and_then(|window| get(&window.navigator(), "userActivation"))
        .and_then(|activation| get(&activation, "isActive"))
        .is_none_or(|active| active.is_truthy());
    let asked = bluetooth.request_device(&options(filter));
    spawn_local(async move {
        let error = match settle(asked).await {
            Ok(device) => {
                let device: BluetoothDevice = device.unchecked_into();
                let chosen = ChosenDevice {
                    id: DeviceId::new(device.id()),
                    name: device.name(),
                };
                DEVICES.with_borrow_mut(|devices| devices.insert(chosen.id.clone(), device));
                return reply.send(Ok(Some(chosen)));
            }
            Err(error) => error,
        };
        reply.send(match name(&error).as_deref() {
            // The user closed the dialog, or there was nothing to choose with.
            Some("NotFoundError") => {
                let available = settle(bluetooth.get_availability()).await;
                if available.is_ok_and(|available| available.is_truthy()) {
                    Ok(None)
                } else {
                    Err(DeviceError::Unavailable)
                }
            }
            Some("SecurityError") if !is_clicked => Err(DeviceError::NeedsUserGesture),
            Some("NotAllowedError") => Err(DeviceError::PermissionDenied {
                permission: Permission::Bluetooth,
                can_ask_again: false,
            }),
            _ => Err(js_error(&error)),
        });
    });
}

fn options(filter: &ScanFilter) -> Object {
    // Browsers refuse an empty one, which matches every name.
    let name_prefix = filter
        .name_prefix
        .as_ref()
        .filter(|prefix| !prefix.is_empty());
    let describe = |service: Option<&Uuid>| {
        let wanted = Object::new();
        if let Some(service) = service {
            set(&wanted, "services", &uuids([service]));
        }
        if let Some(prefix) = name_prefix {
            set(&wanted, "namePrefix", &prefix.into());
        }
        if let Some(company) = filter.manufacturer {
            let data = Object::new();
            set(&data, "companyIdentifier", &company.into());
            set(&wanted, "manufacturerData", &Array::of1(&data));
        }
        wanted
    };
    let options = Object::new();
    let allowed = uuids(filter.services.iter().chain(&filter.also_uses));
    set(&options, "optionalServices", &allowed);
    if !filter.services.is_empty() {
        // A device must match all of one entry, which one service is enough
        // for.
        let wanted: Array = filter
            .services
            .iter()
            .map(|service| describe(Some(service)))
            .collect();
        set(&options, "filters", &wanted);
    } else if name_prefix.is_some() || filter.manufacturer.is_some() {
        set(&options, "filters", &Array::of1(&describe(None)));
    } else {
        set(&options, "acceptAllDevices", &JsValue::TRUE);
    }
    options
}

fn uuids<'a>(uuids: impl IntoIterator<Item = &'a Uuid>) -> JsValue {
    uuids
        .into_iter()
        .map(|uuid| JsValue::from(uuid.to_string()))
        .collect::<Array>()
        .into()
}

type Listener = Closure<dyn FnMut()>;

/// A connected device.
struct Peer {
    device: BluetoothDevice,
    characteristics: Vec<RemoteCharacteristic>,
    /// By the index of the characteristic.
    subscriptions: RefCell<HashMap<usize, Listener>>,
    /// A read also reports its value as a change. The events of the same
    /// characteristic meanwhile wait here, behind its index, until it is known
    /// which one that was.
    during_read: RefCell<Option<(usize, Vec<DataView>)>>,
    on_disconnect: RefCell<Option<Listener>>,
}

impl Peer {
    /// Not left to the drop: an operation that runs keeps this, and would end
    /// the app's next connection to the device.
    fn end(&self) {
        self.stop_listening();
        self.device.gatt().disconnect();
    }

    fn stop_listening(&self) {
        if let Some(listener) = self.on_disconnect.take() {
            unlisten(&self.device, DISCONNECTED, &listener);
        }
        for (index, listener) in self.subscriptions.take() {
            unlisten(&self.characteristics[index], VALUE_CHANGED, &listener);
        }
    }
}

async fn connect(id: DeviceId, reply: ConnectReply) {
    let Some(device) = DEVICES.with_borrow(|devices| devices.get(&id).cloned()) else {
        return reply.fail(DeviceError::Unavailable);
    };
    let mut peer = Peer {
        device: device.clone(),
        characteristics: Vec::new(),
        subscriptions: RefCell::default(),
        during_read: RefCell::default(),
        on_disconnect: RefCell::default(),
    };
    let attempt = async {
        match find_characteristics(&device, &mut peer.characteristics).await {
            Ok(found) if device.gatt().connected() => Ok(found),
            Ok(_) => Err(DeviceError::Unavailable),
            Err(error) => Err(match name(&error).as_deref() {
                Some("NetworkError") => DeviceError::Unavailable,
                _ => js_error(&error),
            }),
        }
    };
    // Browsers wait for a device without end.
    let found = match within_time(&reply, attempt).await {
        Ok(found) => found,
        Err(error) => {
            peer.end();
            return reply.fail(error);
        }
    };
    let key = NEXT.replace(NEXT.get() + 1);
    let peer = Rc::new(peer);
    CONNECTIONS.with_borrow_mut(|connections| connections.insert(key, peer.clone()));
    reply.connected(found, MAX_WRITE_WITHOUT_RESPONSE, |link| {
        let lost = link.clone();
        let listener = Closure::new(move || {
            lost.disconnected();
            // Not here: it would drop this closure while it runs.
            spawn_local(async move {
                if let Some(peer) = forget(key) {
                    peer.stop_listening();
                }
            });
        });
        listen(&device, DISCONNECTED, &listener);
        *peer.on_disconnect.borrow_mut() = Some(listener);
        move |request| operate(key, &link, request)
    });
}

fn forget(key: u64) -> Option<Rc<Peer>> {
    CONNECTIONS.with_borrow_mut(|connections| connections.remove(&key))
}

pub(crate) async fn half_a_second() {
    let timer = Promise::new(&mut |done, _| {
        if let Some(window) = web_sys::window() {
            // Fails only for a function that is none.
            let _ = window.set_timeout_with_callback_and_timeout_and_arguments_0(&done, 500);
        }
    });
    let _ = JsFuture::from(timer).await;
}

async fn find_characteristics(
    device: &BluetoothDevice,
    remote: &mut Vec<RemoteCharacteristic>,
) -> Result<Vec<Characteristic>, JsValue> {
    let server = device.gatt();
    settle(server.connect()).await?;
    let mut found = Vec::new();
    for service in list(server.get_primary_services()).await? {
        let service: Service = service.unchecked_into();
        let Ok(service_uuid) = service.uuid().parse() else {
            continue;
        };
        for characteristic in list(service.get_characteristics()).await? {
            let characteristic: RemoteCharacteristic = characteristic.unchecked_into();
            let Ok(uuid) = characteristic.uuid().parse() else {
                continue;
            };
            let properties = read_properties(&characteristic.properties());
            found.push(Characteristic::new(service_uuid, uuid, properties));
            remote.push(characteristic);
        }
    }
    Ok(found)
}

/// Browsers report an empty list as an error.
async fn list(asked: Result<Promise, JsValue>) -> Result<Array, JsValue> {
    match settle(asked).await {
        Ok(list) => Ok(list.unchecked_into()),
        Err(error) if name(&error).as_deref() == Some("NotFoundError") => Ok(Array::new()),
        Err(error) => Err(error),
    }
}

fn read_properties(properties: &JsValue) -> Properties {
    [
        ("read", Properties::READ),
        ("write", Properties::WRITE),
        ("writeWithoutResponse", Properties::WRITE_WITHOUT_RESPONSE),
        ("notify", Properties::NOTIFY),
        ("indicate", Properties::INDICATE),
    ]
    .into_iter()
    .filter(|(name, _)| get(properties, name).is_some_and(|allowed| allowed.is_truthy()))
    .map(|(_, property)| property)
    .collect()
}

fn operate(key: u64, link: &ConnectionLink, request: ConnectionRequest) {
    if let ConnectionRequest::Disconnect(until_done) = request {
        if let Some(peer) = forget(key) {
            peer.end();
        }
        return drop(until_done);
    }
    // Gone means disconnected, and the dropped request says so.
    let Some(peer) = CONNECTIONS.with_borrow(|connections| connections.get(&key).cloned()) else {
        return;
    };
    let link = link.clone();
    spawn_local(async move {
        match request {
            ConnectionRequest::Read {
                characteristic,
                reply,
            } => reply.send(read(&peer, &link, characteristic).await),
            ConnectionRequest::Write {
                characteristic,
                value,
                with_response,
                reply,
            } => {
                let remote = &peer.characteristics[characteristic.index()];
                let value = Uint8Array::from(value.as_slice());
                let written = if with_response {
                    remote.write_with_response(&value)
                } else {
                    remote.write_without_response(&value)
                };
                reply.send(peer.result(settle(written).await).map(drop));
            }
            ConnectionRequest::Notify {
                characteristic,
                enabled,
                reply,
            } => reply.send(notify(&peer, &link, characteristic, enabled).await),
            ConnectionRequest::Disconnect(_) => {}
        }
    });
}

async fn read(
    peer: &Rc<Peer>,
    link: &ConnectionLink,
    characteristic: Characteristic,
) -> Result<Vec<u8>, DeviceError> {
    let is_subscribed = peer
        .subscriptions
        .borrow()
        .contains_key(&characteristic.index());
    if is_subscribed {
        *peer.during_read.borrow_mut() = Some((characteristic.index(), Vec::new()));
    }
    let remote = &peer.characteristics[characteristic.index()];
    let value = settle(remote.read_value()).await;
    let events = peer.during_read.take();
    for event in events.into_iter().flat_map(|(_, events)| events) {
        let is_answer = value
            .as_ref()
            .is_ok_and(|value| Object::is(value, event.as_ref()));
        if !is_answer {
            link.changed(characteristic, bytes(&event));
        }
    }
    peer.result(value)
        .map(|value| bytes(value.unchecked_ref::<DataView>()))
}

async fn notify(
    peer: &Rc<Peer>,
    link: &ConnectionLink,
    characteristic: Characteristic,
    enabled: bool,
) -> Result<(), DeviceError> {
    let index = characteristic.index();
    let remote = &peer.characteristics[index];
    if enabled {
        let (link, of) = (link.clone(), Rc::downgrade(peer));
        let changed = Closure::new(move || {
            let Some(peer) = of.upgrade() else {
                return;
            };
            let Some(value) = peer.characteristics[index].value() else {
                return;
            };
            match &mut *peer.during_read.borrow_mut() {
                Some((read, events)) if *read == index => events.push(value),
                _ => link.changed(characteristic, bytes(&value)),
            }
        });
        // First, because values may come before the answer.
        listen(remote, VALUE_CHANGED, &changed);
        peer.subscriptions.borrow_mut().insert(index, changed);
        let started = peer.result(settle(remote.start_notifications()).await);
        if started.is_err() {
            unsubscribe(peer, index);
        }
        return started.map(drop);
    }
    unsubscribe(peer, index);
    peer.result(settle(remote.stop_notifications()).await)
        .map(drop)
}

fn unsubscribe(peer: &Peer, index: usize) {
    let listener = peer.subscriptions.borrow_mut().remove(&index);
    if let Some(listener) = listener {
        unlisten(&peer.characteristics[index], VALUE_CHANGED, &listener);
    }
}

impl Peer {
    fn result(&self, result: Result<JsValue, JsValue>) -> Result<JsValue, DeviceError> {
        result.map_err(|error| {
            if self.device.gatt().connected() {
                js_error(&error)
            } else {
                DeviceError::Unavailable
            }
        })
    }
}

fn listen(target: &web_sys::EventTarget, event: &str, listener: &Listener) {
    // Fails only for a listener that is no function.
    let _ = target.add_event_listener_with_callback(event, listener.as_ref().unchecked_ref());
}

fn unlisten(target: &web_sys::EventTarget, event: &str, listener: &Listener) {
    let _ = target.remove_event_listener_with_callback(event, listener.as_ref().unchecked_ref());
}

fn bytes(view: &DataView) -> Vec<u8> {
    let (start, length) = (view.byte_offset(), view.byte_length());
    Uint8Array::new_with_byte_offset_and_length(
        &view.buffer(),
        start.try_into().unwrap_or(0),
        length.try_into().unwrap_or(0),
    )
    .to_vec()
}

async fn settle(asked: Result<Promise, JsValue>) -> Result<JsValue, JsValue> {
    JsFuture::from(asked?).await
}

fn set(object: &Object, key: &str, value: &JsValue) {
    // Fails only for objects that refuse new keys.
    let _ = Reflect::set(object, &key.into(), value);
}

fn get(object: &JsValue, key: &str) -> Option<JsValue> {
    Reflect::get(object, &key.into())
        .ok()
        .filter(|value| !value.is_undefined())
}

fn name(error: &JsValue) -> Option<String> {
    get(error, "name")?.as_string()
}

fn js_error(error: &JsValue) -> DeviceError {
    DeviceError::Platform {
        code: 0,
        message: get(error, "message")
            .and_then(|message| message.as_string())
            .unwrap_or_else(|| format!("{error:?}")),
    }
}
