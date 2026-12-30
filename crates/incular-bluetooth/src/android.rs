//! `dev.incular.bluetooth.Bluetooth` in Kotlin talks to Android. It answers on
//! threads of the system.

use crate::{
    BluetoothCapabilities, BluetoothRequest, Characteristic, ConnectReply, ConnectionLink,
    ConnectionRequest, DeviceId, OperationReply, Properties, ScanSink, permit, record, within_time,
};
use incular_android::native::with_env;
use incular_platform::{
    device::{DeviceError, on_ui_thread, post_to_ui_thread, spawn},
    permissions::{Permission, PermissionStatus, request},
};
use jni::{
    Env, NativeMethod, jni_sig, jni_str, native_method,
    objects::{JByteArray, JClass, JObject, JString, JValue},
    refs::Global,
    strings::JNIString,
    sys::{jint, jlong},
};
use std::{
    collections::HashMap,
    sync::{
        LazyLock, Mutex, MutexGuard, OnceLock, PoisonError,
        atomic::{AtomicI64, Ordering},
    },
};
use tokio::sync::oneshot;

static NEXT: AtomicI64 = AtomicI64::new(1);
static SCANS: Shared<ScanSink> = LazyLock::new(Mutex::default);
static PEERS: Shared<Peer> = LazyLock::new(Mutex::default);

/// By the number that Kotlin knows it by. Neither Kotlin nor the app is called
/// under the lock.
type Shared<T> = LazyLock<Mutex<HashMap<jlong, T>>>;

fn lock<T>(shared: &'static Shared<T>) -> MutexGuard<'static, HashMap<jlong, T>> {
    shared.lock().unwrap_or_else(PoisonError::into_inner)
}

/// A device that connects or is connected.
#[derive(Default)]
struct Peer {
    connecting: Option<oneshot::Sender<Found>>,
    link: Option<ConnectionLink>,
    operation: Option<Operation>,
}

struct Found {
    mtu: jint,
    characteristics: Vec<Characteristic>,
}

enum Operation {
    Read(OperationReply<Vec<u8>>),
    Other(OperationReply<()>),
}

impl Operation {
    fn finish(self, result: Result<Vec<u8>, DeviceError>) {
        match self {
            Self::Read(reply) => reply.send(result),
            Self::Other(reply) => reply.send(result.map(drop)),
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
            if let Err(error) = scan(&sink).await {
                sink.fail(error);
            }
            Ok(())
        })),
        BluetoothRequest::Connect { device, reply } => drop(spawn(async move {
            connect(device, reply).await;
            Ok(())
        })),
    }
}

/// Android gives an app no results, and no error, without the location where a
/// scan could tell it.
async fn permit_location() -> Result<(), DeviceError> {
    if !ask("scansTellLocation")? {
        return Ok(());
    }
    let status = request(Permission::Location).await?;
    status.require(Permission::Location)?;
    // The approximate location is not enough.
    if status == PermissionStatus::Limited {
        return Err(DeviceError::PermissionDenied {
            permission: Permission::Location,
            can_ask_again: true,
        });
    }
    if ask("isLocationOn")? {
        return Ok(());
    }
    Err(DeviceError::Platform {
        code: 0,
        message: "Android finds devices only while the location is turned on".into(),
    })
}

/// Calls a method of the Kotlin class that takes the context and answers yes or
/// no.
fn ask(method: &str) -> Result<bool, DeviceError> {
    call(|env, class, context| {
        env.call_static_method(
            class,
            JNIString::new(method),
            jni_sig!("(Landroid/content/Context;)Z"),
            &[JValue::Object(context)],
        )?
        .z()
    })
}

async fn scan(sink: &ScanSink) -> Result<(), DeviceError> {
    permit().await?;
    permit_location().await?;
    let id = NEXT.fetch_add(1, Ordering::Relaxed);
    let services: Vec<_> = sink
        .filter()
        .services
        .iter()
        .map(ToString::to_string)
        .collect();
    let services = services.join(",");
    lock(&SCANS).insert(id, sink.clone());
    let started = on_ui_thread(move || {
        call(|env, class, context| {
            let services = env.new_string(services)?;
            env.call_static_method(
                class,
                jni_str!("startScan"),
                jni_sig!("(Landroid/content/Context;JLjava/lang/String;)Z"),
                &[
                    JValue::Object(context),
                    JValue::Long(id),
                    JValue::Object(&services),
                ],
            )?
            .z()
        })
    })
    .await;
    match started {
        Ok(true) => {
            // Runs now if the app stopped meanwhile.
            sink.on_stop(move || stop_scan(id));
            Ok(())
        }
        Ok(false) => {
            lock(&SCANS).remove(&id);
            Err(DeviceError::Unavailable)
        }
        Err(error) => {
            stop_scan(id);
            Err(error)
        }
    }
}

fn stop_scan(id: jlong) {
    let sink = lock(&SCANS).remove(&id);
    drop(sink);
    drop(on_ui_thread(move || {
        call(|env, class, context| {
            env.call_static_method(
                class,
                jni_str!("stopScan"),
                jni_sig!("(Landroid/content/Context;J)V"),
                &[JValue::Object(context), JValue::Long(id)],
            )?;
            Ok(())
        })
    }));
}

async fn connect(device: DeviceId, reply: ConnectReply) {
    let id = NEXT.fetch_add(1, Ordering::Relaxed);
    let permitted = match ask("connectionsNeedPermission") {
        Ok(true) => permit().await,
        Ok(false) => Ok(()),
        Err(error) => Err(error),
    };
    if let Err(error) = permitted {
        return reply.fail(error);
    }
    if reply.is_abandoned() {
        return reply.fail(DeviceError::Stopped);
    }
    let attempt = async {
        let (connecting, found) = oneshot::channel();
        let peer = Peer {
            connecting: Some(connecting),
            ..Peer::default()
        };
        lock(&PEERS).insert(id, peer);
        let is_started = on_ui_thread(move || {
            call(|env, class, context| {
                let address = env.new_string(device.as_str().to_uppercase())?;
                env.call_static_method(
                    class,
                    jni_str!("connect"),
                    jni_sig!("(Landroid/content/Context;JLjava/lang/String;)Z"),
                    &[
                        JValue::Object(context),
                        JValue::Long(id),
                        JValue::Object(&address),
                    ],
                )?
                .z()
            })
        })
        .await?;
        if !is_started {
            return Err(DeviceError::Unavailable);
        }
        // Dropped unsent when the device disconnects.
        found.await.map_err(|_| DeviceError::Unavailable)
    };
    let found = match within_time(&reply, attempt).await {
        Ok(found) => found,
        Err(error) => {
            // In this order, so that it comes after the start of the attempt
            // and before a new one.
            post_to_ui_thread(move || {
                disconnect(id);
                reply.fail(error);
            });
            return;
        }
    };
    let max_write = usize::try_from(found.mtu).unwrap_or(0).saturating_sub(3);
    let mut kept_link = None;
    reply.connected(found.characteristics, max_write, |link| {
        kept_link = Some(link.clone());
        if let Some(peer) = lock(&PEERS).get_mut(&id) {
            peer.link = Some(link);
        }
        move |request| operate(id, request)
    });
    // It may have disconnected just before the link was there to tell.
    let is_gone = !lock(&PEERS).contains_key(&id);
    if let Some(link) = kept_link.filter(|_| is_gone) {
        link.disconnected();
    }
}

fn operate(id: jlong, request: ConnectionRequest) {
    // Kotlin may answer before it returns, so the reply goes first.
    let expect = |operation| {
        if let Some(peer) = lock(&PEERS).get_mut(&id) {
            peer.operation = Some(operation);
        }
    };
    let index = |characteristic: Characteristic| {
        jint::try_from(characteristic.index()).unwrap_or(jint::MAX)
    };
    let started = match request {
        ConnectionRequest::Read {
            characteristic,
            reply,
        } => {
            expect(Operation::Read(reply));
            call(|env, class, _| {
                env.call_static_method(
                    class,
                    jni_str!("read"),
                    jni_sig!("(JI)Z"),
                    &[JValue::Long(id), JValue::Int(index(characteristic))],
                )?
                .z()
            })
        }
        ConnectionRequest::Write {
            characteristic,
            value,
            with_response,
            reply,
        } => {
            expect(Operation::Other(reply));
            call(|env, class, _| {
                let value = env.byte_array_from_slice(&value)?;
                env.call_static_method(
                    class,
                    jni_str!("write"),
                    jni_sig!("(JI[BZ)Z"),
                    &[
                        JValue::Long(id),
                        JValue::Int(index(characteristic)),
                        JValue::Object(&value),
                        JValue::Bool(with_response),
                    ],
                )?
                .z()
            })
        }
        ConnectionRequest::Notify {
            characteristic,
            enabled,
            reply,
        } => {
            expect(Operation::Other(reply));
            call(|env, class, _| {
                env.call_static_method(
                    class,
                    jni_str!("notify"),
                    jni_sig!("(JIZ)Z"),
                    &[
                        JValue::Long(id),
                        JValue::Int(index(characteristic)),
                        JValue::Bool(enabled),
                    ],
                )?
                .z()
            })
        }
        ConnectionRequest::Disconnect(until_done) => {
            disconnect(id);
            return drop(until_done);
        }
    };
    let error = match started {
        Ok(true) => return,
        Ok(false) => DeviceError::Platform {
            code: 0,
            message: "Android did not start the operation".into(),
        },
        Err(error) => error,
    };
    finish(id, Err(error));
}

/// Answers the operation that runs.
fn finish(id: jlong, result: Result<Vec<u8>, DeviceError>) {
    let operation = lock(&PEERS)
        .get_mut(&id)
        .and_then(|peer| peer.operation.take());
    if let Some(operation) = operation {
        operation.finish(result);
    }
}

fn disconnect(id: jlong) {
    let peer = lock(&PEERS).remove(&id);
    drop(peer);
    // Nobody waits for the end of a connection.
    let _ = call(|env, class, _| {
        env.call_static_method(
            class,
            jni_str!("disconnect"),
            jni_sig!("(J)V"),
            &[JValue::Long(id)],
        )?;
        Ok(())
    });
}

/// Runs `work` with the Kotlin class and the application context, on any
/// thread.
fn call<T>(
    work: impl for<'local> FnOnce(
        &mut Env<'local>,
        &JClass<'static>,
        &JObject<'local>,
    ) -> jni::errors::Result<T>,
) -> Result<T, DeviceError> {
    static CLASS: OnceLock<Global<JClass<'static>>> = OnceLock::new();
    with_env(|env| {
        let class = match CLASS.get() {
            Some(class) => class,
            None => {
                // Twice at worst, which does no harm.
                let class = load(env)?;
                CLASS.get_or_init(|| class)
            }
        };
        let context = ndk_context::android_context().context();
        // SAFETY: the shell published a global reference to the application
        // context there, which it never deletes. `JObject` does not either.
        let context = unsafe { JObject::from_raw(env, context.cast()) };
        work(env, class, &context)
    })
}

#[allow(deprecated, reason = "code that jni's `native_method!` writes")]
fn load(env: &mut Env<'_>) -> jni::errors::Result<Global<JClass<'static>>> {
    const METHODS: [NativeMethod<'static>; 6] = [
        native_method! {
            static fn native_found(scan: jlong, address: JString, rssi: jint, record: [jbyte]),
            fn = native_found,
        },
        native_method! {
            static fn native_scan_failed(scan: jlong, code: jint),
            fn = native_scan_failed,
        },
        native_method! {
            static fn native_connected(connection: jlong, mtu: jint, characteristics: JString),
            fn = native_connected,
        },
        native_method! {
            static fn native_done(connection: jlong, status: jint, value: [jbyte]),
            fn = native_done,
        },
        native_method! {
            static fn native_changed(connection: jlong, characteristic: jint, value: [jbyte]),
            fn = native_changed,
        },
        native_method! {
            static fn native_disconnected(connection: jlong),
            fn = native_disconnected,
        },
    ];
    let class = env.load_class(jni_str!("dev.incular.bluetooth.Bluetooth"))?;
    // SAFETY: all are static methods of the class, with these signatures.
    unsafe { env.register_native_methods(&class, &METHODS)? };
    env.new_global_ref(&class)
}

fn bytes(env: &Env<'_>, array: &JByteArray<'_>) -> jni::errors::Result<Vec<u8>> {
    if array.is_null() {
        return Ok(Vec::new());
    }
    env.convert_byte_array(array)
}

fn native_found<'local>(
    env: &mut Env<'local>,
    _class: JClass<'local>,
    scan: jlong,
    address: JString<'local>,
    rssi: jint,
    record: JByteArray<'local>,
) -> jni::errors::Result<()> {
    let sink = lock(&SCANS).get(&scan).cloned();
    if let Some(sink) = sink {
        let id = DeviceId::new(address.try_to_string(env)?);
        let record = bytes(env, &record)?;
        // 127 stands for unknown.
        let rssi = i16::try_from(rssi).unwrap_or(127);
        sink.found(record::advertisement(id, rssi, &record));
    }
    Ok(())
}

fn native_scan_failed<'local>(
    _env: &mut Env<'local>,
    _class: JClass<'local>,
    scan: jlong,
    code: jint,
) -> jni::errors::Result<()> {
    let sink = lock(&SCANS).remove(&scan);
    if let Some(sink) = sink {
        sink.fail(match code {
            // The user turned Bluetooth off.
            -1 => DeviceError::Unavailable,
            // SCAN_FAILED_FEATURE_UNSUPPORTED.
            4 => DeviceError::Unsupported,
            // SCAN_FAILED_SCANNING_TOO_FREQUENTLY.
            6 => DeviceError::Platform {
                code: 6,
                message: "Android allows five scans in 30 seconds".into(),
            },
            _ => DeviceError::Platform {
                code: code.into(),
                message: "the scan failed".into(),
            },
        });
    }
    Ok(())
}

fn native_connected<'local>(
    env: &mut Env<'local>,
    _class: JClass<'local>,
    connection: jlong,
    mtu: jint,
    characteristics: JString<'local>,
) -> jni::errors::Result<()> {
    let text = characteristics.try_to_string(env)?;
    let characteristics = text.split(',').filter_map(read_characteristic).collect();
    let connecting = lock(&PEERS)
        .get_mut(&connection)
        .and_then(|peer| peer.connecting.take());
    if let Some(connecting) = connecting {
        // The app may no longer wait; `connect` cleans up then.
        let _ = connecting.send(Found {
            mtu,
            characteristics,
        });
    }
    Ok(())
}

/// `service/characteristic/properties`, whose bits are those of the standard.
fn read_characteristic(text: &str) -> Option<Characteristic> {
    let mut parts = text.split('/');
    let service = parts.next()?.parse().ok()?;
    let uuid = parts.next()?.parse().ok()?;
    let bits: i32 = parts.next()?.parse().ok()?;
    let [bits, ..] = bits.to_le_bytes();
    let properties = Properties::from_bits_truncate(bits);
    Some(Characteristic::new(service, uuid, properties))
}

fn native_done<'local>(
    env: &mut Env<'local>,
    _class: JClass<'local>,
    connection: jlong,
    status: jint,
    value: JByteArray<'local>,
) -> jni::errors::Result<()> {
    let result = if status == 0 {
        bytes(env, &value).map_err(|error| DeviceError::Platform {
            code: 0,
            message: error.to_string(),
        })
    } else {
        Err(DeviceError::Platform {
            code: status.into(),
            message: "the device or Android refused the operation".into(),
        })
    };
    finish(connection, result);
    Ok(())
}

fn native_changed<'local>(
    env: &mut Env<'local>,
    _class: JClass<'local>,
    connection: jlong,
    characteristic: jint,
    value: JByteArray<'local>,
) -> jni::errors::Result<()> {
    let link = lock(&PEERS)
        .get(&connection)
        .and_then(|peer| peer.link.clone());
    if let (Some(link), Ok(index)) = (link, u32::try_from(characteristic)) {
        link.changed_at(index, bytes(env, &value)?);
    }
    Ok(())
}

fn native_disconnected<'local>(
    _env: &mut Env<'local>,
    _class: JClass<'local>,
    connection: jlong,
) -> jni::errors::Result<()> {
    let peer = lock(&PEERS).remove(&connection);
    if let Some(link) = peer.as_ref().and_then(|peer| peer.link.as_ref()) {
        link.disconnected();
    }
    // With it the operation that ran, whose drop now says why.
    drop(peer);
    Ok(())
}
