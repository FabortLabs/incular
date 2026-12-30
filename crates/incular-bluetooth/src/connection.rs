//! A connection as the app sees it, and the host's end of it.
//!
//! Hosts get one operation at a time: Android refuses a second one, and the
//! others gain nothing from it. They also hear only of the first subscription
//! to a characteristic and the end of the last, because a device knows no more
//! than on and off.

use crate::{BluetoothRequest, DeviceId, Uuid, events::EventSink, host};
use incular_platform::device::{DeviceError, DeviceEvents, DeviceFuture, DeviceReply};
use std::{
    collections::{BTreeMap, VecDeque, btree_map::Entry},
    fmt,
    sync::{Arc, Mutex, MutexGuard, PoisonError, Weak},
};

/// Values that wait for the app in one subscription.
const QUEUE: usize = 256;

/// The longest value Bluetooth allows.
const LONGEST_VALUE: usize = 512;

bitflags::bitflags! {
    /// What a [`Characteristic`] allows.
    #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
    pub struct Properties: u8 {
        const READ = 1 << 1;
        const WRITE_WITHOUT_RESPONSE = 1 << 2;
        const WRITE = 1 << 3;
        /// The device sends changes.
        const NOTIFY = 1 << 4;
        /// The device sends changes and waits until each has arrived.
        const INDICATE = 1 << 5;
    }
}

/// A value of a connected device. [`Connection::characteristic`] finds it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Characteristic {
    service: Uuid,
    uuid: Uuid,
    properties: Properties,
    index: u32,
}

impl Characteristic {
    /// For hosts and tests, to pass to [`ConnectReply::connected`].
    #[must_use]
    pub const fn new(service: Uuid, uuid: Uuid, properties: Properties) -> Self {
        Self {
            service,
            uuid,
            properties,
            index: 0,
        }
    }

    /// The service it belongs to.
    #[must_use]
    pub const fn service(&self) -> Uuid {
        self.service
    }

    #[must_use]
    pub const fn uuid(&self) -> Uuid {
        self.uuid
    }

    #[must_use]
    pub const fn properties(&self) -> Properties {
        self.properties
    }

    /// The place in the list the host passed to [`ConnectReply::connected`].
    #[must_use]
    pub const fn index(&self) -> usize {
        self.index as usize
    }
}

/// A connected device. Dropping it disconnects, without waiting for operations
/// whose answers have not come. End with a [`write`](Self::write) that you
/// await when its value must arrive.
///
/// The operations start with the call and run one after another in that order,
/// so a subscription is on before a later write reaches the device.
#[must_use = "dropping this disconnects"]
pub struct Connection(Arc<Link>);

impl Connection {
    #[must_use]
    pub fn device(&self) -> &DeviceId {
        &self.0.device
    }

    /// What the device offers. A browser leaves out the services that the
    /// filter of [`choose`](crate::choose) did not name.
    #[must_use]
    pub fn characteristics(&self) -> &[Characteristic] {
        &self.0.characteristics
    }

    /// The first characteristic with these numbers.
    ///
    /// # Errors
    ///
    /// [`DeviceError::Platform`] when the device has none.
    pub fn characteristic(
        &self,
        service: Uuid,
        characteristic: Uuid,
    ) -> Result<Characteristic, DeviceError> {
        self.0
            .characteristics
            .iter()
            .find(|known| known.service == service && known.uuid == characteristic)
            .copied()
            .ok_or_else(|| {
                refused(format!(
                    "the device has no characteristic {characteristic} in a service {service}"
                ))
            })
    }

    /// The value now.
    pub fn read(&self, characteristic: Characteristic) -> DeviceFuture<Vec<u8>> {
        if let Err(error) = self.check(characteristic, Properties::READ, "read") {
            return DeviceFuture::ready(Err(error));
        }
        let (reply, answer) = DeviceFuture::channel();
        self.0.enqueue(Queued::Read(characteristic, reply));
        answer
    }

    /// Writes up to 512 bytes. The answer comes when the device has them.
    pub fn write(
        &self,
        characteristic: Characteristic,
        value: impl Into<Vec<u8>>,
    ) -> DeviceFuture<()> {
        self.send(
            characteristic,
            value.into(),
            Properties::WRITE,
            LONGEST_VALUE,
        )
    }

    /// Writes without asking the device whether the value arrived, which is
    /// several times faster. Takes up to
    /// [`max_write_without_response`](Self::max_write_without_response) bytes.
    /// The answer comes when the system can take more, which is before the
    /// device has the value.
    pub fn write_without_response(
        &self,
        characteristic: Characteristic,
        value: impl Into<Vec<u8>>,
    ) -> DeviceFuture<()> {
        self.send(
            characteristic,
            value.into(),
            Properties::WRITE_WITHOUT_RESPONSE,
            self.0.max_write_without_response,
        )
    }

    /// The longest value for [`write_without_response`](Self::write_without_response),
    /// at least 20 bytes.
    #[must_use]
    pub fn max_write_without_response(&self) -> usize {
        self.0.max_write_without_response
    }

    fn send(
        &self,
        characteristic: Characteristic,
        value: Vec<u8>,
        kind: Properties,
        longest: usize,
    ) -> DeviceFuture<()> {
        let action = if kind == Properties::WRITE {
            "written"
        } else {
            "written without a response"
        };
        if let Err(error) = self.check(characteristic, kind, action) {
            return DeviceFuture::ready(Err(error));
        }
        // Some systems would send only the start.
        if value.len() > longest {
            return DeviceFuture::ready(Err(refused(format!(
                "a value of {} bytes is too long, at most {longest} fit",
                value.len()
            ))));
        }
        let (reply, answer) = DeviceFuture::channel();
        self.0.enqueue(Queued::Write {
            characteristic,
            value,
            with_response: kind == Properties::WRITE,
            reply,
        });
        answer
    }

    /// The values the device sends when they change. Dropping the stream tells
    /// the device to stop. It ends with [`DeviceError::Unavailable`] when the
    /// device disconnects.
    pub fn subscribe(&self, characteristic: Characteristic) -> DeviceEvents<Vec<u8>> {
        let sends_changes = Properties::NOTIFY | Properties::INDICATE;
        if let Err(error) = self.check(characteristic, sends_changes, "subscribed to") {
            return DeviceEvents::failed(error);
        }
        self.0.subscribe(characteristic)
    }

    #[must_use]
    pub fn is_connected(&self) -> bool {
        !self.0.lock().closed
    }

    /// Answers when the device disconnects, because it went out of range for
    /// example. Then [`connect`](crate::connect) again.
    pub fn disconnected(&self) -> DeviceFuture<()> {
        let (reply, answer) = DeviceFuture::channel();
        let mut state = self.0.lock();
        if state.closed {
            drop(state);
            reply.send(Ok(()));
        } else {
            state.watchers.retain(|watcher| !watcher.is_abandoned());
            state.watchers.push(reply);
        }
        answer
    }

    fn check(
        &self,
        characteristic: Characteristic,
        needed: Properties,
        action: &str,
    ) -> Result<(), DeviceError> {
        if self.0.characteristics.get(characteristic.index()) != Some(&characteristic) {
            return Err(refused(
                "the characteristic is from another connection".into(),
            ));
        }
        if !characteristic.properties.intersects(needed) {
            return Err(refused(format!(
                "the characteristic {} cannot be {action}",
                characteristic.uuid
            )));
        }
        Ok(())
    }
}

/// An error of the app's making, in the system's place: no system says it as
/// clearly.
fn refused(message: String) -> DeviceError {
    DeviceError::Platform { code: 0, message }
}

impl Drop for Connection {
    fn drop(&mut self) {
        if let Some(claim) = self.0.close(None) {
            (self.0.host)(ConnectionRequest::Disconnect(Disconnecting(claim)));
        }
    }
}

impl fmt::Debug for Connection {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_tuple("Connection")
            .field(&self.0.device)
            .finish()
    }
}

type Host = Box<dyn Fn(ConnectionRequest) + Send + Sync>;

struct Link {
    device: DeviceId,
    characteristics: Vec<Characteristic>,
    max_write_without_response: usize,
    host: Host,
    /// Neither the host nor the app is called under the lock.
    state: Mutex<State>,
}

struct State {
    waiting: VecDeque<Queued>,
    /// The host works on an operation.
    busy: bool,
    /// A caller hands operations to the host.
    pumping: bool,
    closed: bool,
    subscriptions: BTreeMap<u32, Vec<Subscriber>>,
    next_subscriber: u64,
    watchers: Vec<DeviceReply<()>>,
    claim: Option<Claim>,
}

struct Subscriber {
    id: u64,
    values: EventSink<Vec<u8>>,
}

enum Queued {
    Read(Characteristic, DeviceReply<Vec<u8>>),
    Write {
        characteristic: Characteristic,
        value: Vec<u8>,
        with_response: bool,
        reply: DeviceReply<()>,
    },
    Notify(Characteristic, bool),
}

impl Queued {
    fn refuse(self) {
        match self {
            Self::Read(_, reply) => reply.send(Err(DeviceError::Unavailable)),
            Self::Write { reply, .. } => reply.send(Err(DeviceError::Unavailable)),
            Self::Notify(..) => {}
        }
    }
}

impl Link {
    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn enqueue(self: &Arc<Self>, operation: Queued) {
        {
            let mut state = self.lock();
            if state.closed {
                drop(state);
                return operation.refuse();
            }
            state.waiting.push_back(operation);
        }
        self.pump();
    }

    /// Hands the next operation to the host, unless it is busy. A loop, since
    /// a host may answer at once.
    fn pump(self: &Arc<Self>) {
        loop {
            let operation = {
                let mut state = self.lock();
                if state.busy || state.pumping || state.closed {
                    return;
                }
                let Some(operation) = state.waiting.pop_front() else {
                    return;
                };
                if matches!(&operation, Queued::Read(_, reply) if reply.is_abandoned()) {
                    continue;
                }
                state.busy = true;
                state.pumping = true;
                operation
            };
            (self.host)(self.request(operation));
            self.lock().pumping = false;
        }
    }

    fn request(self: &Arc<Self>, operation: Queued) -> ConnectionRequest {
        match operation {
            Queued::Read(characteristic, reply) => ConnectionRequest::Read {
                characteristic,
                reply: self.reply(move |_, value| reply.send(value)),
            },
            Queued::Write {
                characteristic,
                value,
                with_response,
                reply,
            } => ConnectionRequest::Write {
                characteristic,
                value,
                with_response,
                reply: self.reply(move |_, done| reply.send(done)),
            },
            Queued::Notify(characteristic, enabled) => ConnectionRequest::Notify {
                characteristic,
                enabled,
                reply: self.reply(move |link, done| {
                    if let (true, Err(error)) = (enabled, done) {
                        link.end_subscriptions(characteristic, &error);
                    }
                }),
            },
        }
    }

    fn reply<T>(
        self: &Arc<Self>,
        done: impl FnOnce(&Self, Result<T, DeviceError>) + Send + 'static,
    ) -> OperationReply<T> {
        OperationReply(Some((self.clone(), Box::new(done))))
    }

    fn subscribe(self: &Arc<Self>, characteristic: Characteristic) -> DeviceEvents<Vec<u8>> {
        let (sender, events) = DeviceEvents::channel(QUEUE);
        let (id, is_first) = {
            let mut state = self.lock();
            if state.closed {
                return DeviceEvents::failed(DeviceError::Unavailable);
            }
            let id = state.next_subscriber;
            state.next_subscriber += 1;
            let subscribers = state.subscriptions.entry(characteristic.index).or_default();
            subscribers.push(Subscriber {
                id,
                values: EventSink::new(sender),
            });
            let is_first = subscribers.len() == 1;
            if is_first {
                state
                    .waiting
                    .push_back(Queued::Notify(characteristic, true));
            }
            (id, is_first)
        };
        if is_first {
            self.pump();
        }
        let link = Arc::downgrade(self);
        events.on_stop(move || {
            if let Some(link) = link.upgrade() {
                link.unsubscribe(characteristic, id);
            }
        })
    }

    fn unsubscribe(self: &Arc<Self>, characteristic: Characteristic, id: u64) {
        let removed = {
            let mut state = self.lock();
            // Gone already after an error.
            let Some(subscribers) = state.subscriptions.get_mut(&characteristic.index) else {
                return;
            };
            let Some(index) = subscribers.iter().position(|known| known.id == id) else {
                return;
            };
            let removed = subscribers.remove(index);
            if subscribers.is_empty() {
                state.subscriptions.remove(&characteristic.index);
                state
                    .waiting
                    .push_back(Queued::Notify(characteristic, false));
            }
            removed
        };
        drop(removed);
        self.pump();
    }

    fn end_subscriptions(&self, characteristic: Characteristic, error: &DeviceError) {
        let ended = self.lock().subscriptions.remove(&characteristic.index);
        for subscriber in ended.into_iter().flatten() {
            subscriber.values.fail(error.clone());
        }
    }

    /// Ends everything, once. With an `error`, which the subscriptions get, the
    /// device is gone. Without one the host must still disconnect it, and gets
    /// the claim to hold until then.
    fn close(&self, error: Option<&DeviceError>) -> Option<Claim> {
        let (waiting, subscriptions, watchers, claim) = {
            let mut state = self.lock();
            if std::mem::replace(&mut state.closed, true) {
                return None;
            }
            (
                std::mem::take(&mut state.waiting),
                std::mem::take(&mut state.subscriptions),
                std::mem::take(&mut state.watchers),
                state.claim.take(),
            )
        };
        // First, so that whoever wakes below can connect again.
        let claim = claim.filter(|claim| {
            claim.end();
            error.is_none()
        });
        waiting.into_iter().for_each(Queued::refuse);
        for subscriber in subscriptions.into_values().flatten() {
            if let Some(error) = error {
                subscriber.values.fail(error.clone());
            }
        }
        for watcher in watchers {
            watcher.send(Ok(()));
        }
        claim
    }
}

/// What the app wants from a connected device. The next operation comes when
/// this one is answered.
#[derive(Debug)]
pub enum ConnectionRequest {
    Read {
        characteristic: Characteristic,
        reply: OperationReply<Vec<u8>>,
    },
    Write {
        characteristic: Characteristic,
        value: Vec<u8>,
        with_response: bool,
        reply: OperationReply<()>,
    },
    /// Turn the changes on or off, which the host passes to
    /// [`ConnectionLink::changed`].
    Notify {
        characteristic: Characteristic,
        enabled: bool,
        reply: OperationReply<()>,
    },
    /// The app dropped the [`Connection`]. Does not wait for the operation
    /// before it, and is the last request. Drop what comes with it once the
    /// device is disconnected.
    Disconnect(Disconnecting),
}

/// Holds back the app's next connection to a device until the last one has
/// ended, which could otherwise end the new one. It begins when the host drops
/// this.
#[derive(Debug)]
pub struct Disconnecting(#[allow(dead_code, reason = "its drop matters")] Claim);

type Done<T> = Box<dyn FnOnce(&Link, Result<T, DeviceError>) + Send>;

/// Where a host sends the result of an operation, from any thread. Dropping it
/// is an answer too: [`DeviceError::Unavailable`] when the device disconnected,
/// and otherwise [`DeviceError::Stopped`].
pub struct OperationReply<T>(Option<(Arc<Link>, Done<T>)>);

impl<T> OperationReply<T> {
    pub fn send(mut self, result: Result<T, DeviceError>) {
        self.answer(result);
    }

    fn answer(&mut self, result: Result<T, DeviceError>) {
        if let Some((link, done)) = self.0.take() {
            done(&link, result);
            link.lock().busy = false;
            link.pump();
        }
    }
}

impl<T> Drop for OperationReply<T> {
    fn drop(&mut self) {
        let Some((link, _)) = &self.0 else {
            return;
        };
        let error = if link.lock().closed {
            DeviceError::Unavailable
        } else {
            DeviceError::Stopped
        };
        self.answer(Err(error));
    }
}

impl<T> fmt::Debug for OperationReply<T> {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("OperationReply")
    }
}

/// Where a host reports what a connected device does by itself, from any
/// thread. It does not keep the connection.
#[derive(Clone)]
pub struct ConnectionLink(Weak<Link>);

impl ConnectionLink {
    /// The device sent a new value.
    pub fn changed(&self, characteristic: Characteristic, value: Vec<u8>) {
        self.changed_at(characteristic.index, value);
    }

    pub(crate) fn changed_at(&self, index: u32, value: Vec<u8>) {
        let Some(link) = self.0.upgrade() else {
            return;
        };
        let mut sinks: smallvec::SmallVec<[EventSink<Vec<u8>>; 2]> = {
            let state = link.lock();
            let subscribers = state.subscriptions.get(&index);
            subscribers
                .into_iter()
                .flatten()
                .map(|subscriber| subscriber.values.clone())
                .collect()
        };
        // Not under the lock: it wakes the app.
        if let Some(last) = sinks.pop() {
            for sink in sinks {
                sink.send(value.clone());
            }
            last.send(value);
        }
    }

    /// The device sends no more changes of `characteristic`.
    #[cfg(target_os = "linux")]
    pub(crate) fn subscription_ended(&self, characteristic: Characteristic) {
        if let Some(link) = self.0.upgrade() {
            link.end_subscriptions(characteristic, &DeviceError::Unavailable);
        }
    }

    /// The device disconnected. Call it before dropping the reply of an
    /// operation that this interrupts.
    pub fn disconnected(&self) {
        if let Some(link) = self.0.upgrade() {
            drop(link.close(Some(&DeviceError::Unavailable)));
        }
    }
}

impl fmt::Debug for ConnectionLink {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("ConnectionLink")
    }
}

/// Where a host answers a request to connect. Dropping it answers
/// [`DeviceError::Stopped`].
#[derive(Debug)]
pub struct ConnectReply {
    /// Dropped before `reply`, so that the app can try again at once.
    claim: Claim,
    device: DeviceId,
    reply: SharedReply,
}

/// Starts to connect, or waits for the end of a connection or an attempt that
/// the app gave up.
pub(crate) fn connect(device: DeviceId, reply: DeviceReply<Connection>) {
    let reply = {
        let mut claimed = claimed();
        match claimed.entry(device.clone()) {
            Entry::Vacant(entry) => {
                let reply = Arc::new(Mutex::new(Some(reply)));
                entry.insert(Held {
                    ending: false,
                    reply: reply.clone(),
                    next: None,
                });
                reply
            }
            Entry::Occupied(mut entry) => {
                let held = entry.get_mut();
                let is_free = held.next.as_ref().is_none_or(DeviceReply::is_abandoned);
                let refused = if held.is_given_up() && is_free {
                    held.next.replace(reply)
                } else {
                    Some(reply)
                };
                // Not under the lock: it wakes the app. One that nobody waits
                // for does not mind the answer.
                drop(claimed);
                if let Some(refused) = refused {
                    refused.send(Err(DeviceError::Busy));
                }
                return;
            }
        }
    };
    let claim = Claim(device.clone());
    host().send(BluetoothRequest::Connect {
        device: device.clone(),
        reply: ConnectReply {
            claim,
            device,
            reply,
        },
    });
}

impl ConnectReply {
    /// The device is connected and has these characteristics. `host` makes the
    /// function that handles the app's requests, on the thread of each caller.
    /// `max_write_without_response` is at least 20.
    ///
    /// If the app no longer waits, the function gets
    /// [`ConnectionRequest::Disconnect`] at once.
    pub fn connected<H>(
        self,
        characteristics: impl IntoIterator<Item = Characteristic>,
        max_write_without_response: usize,
        host: impl FnOnce(ConnectionLink) -> H,
    ) where
        H: Fn(ConnectionRequest) + Send + Sync + 'static,
    {
        let characteristics = (0..)
            .zip(characteristics)
            .map(|(index, characteristic)| Characteristic {
                index,
                ..characteristic
            })
            .collect();
        let link = Arc::new_cyclic(|link| Link {
            device: self.device,
            characteristics,
            max_write_without_response: max_write_without_response.clamp(20, LONGEST_VALUE),
            host: Box::new(host(ConnectionLink(link.clone()))),
            state: Mutex::new(State {
                waiting: VecDeque::new(),
                busy: false,
                pumping: false,
                closed: false,
                subscriptions: BTreeMap::new(),
                next_subscriber: 0,
                watchers: Vec::new(),
                claim: Some(self.claim),
            }),
        });
        answer(&self.reply, Ok(Connection(link)));
    }

    pub fn fail(self, error: DeviceError) {
        // First, so that the app can try again.
        drop(self.claim);
        answer(&self.reply, Err(error));
    }

    /// Whether the app no longer waits, so that the host may give up.
    #[must_use]
    pub fn is_abandoned(&self) -> bool {
        is_abandoned(&self.reply)
    }
}

/// `None` once answered. [`CLAIMED`] has it too, to see whether the app still
/// waits.
type SharedReply = Arc<Mutex<Option<DeviceReply<Connection>>>>;

fn answer(reply: &SharedReply, result: Result<Connection, DeviceError>) {
    let reply = reply.lock().unwrap_or_else(PoisonError::into_inner).take();
    if let Some(reply) = reply {
        reply.send(result);
    }
}

fn is_abandoned(reply: &SharedReply) -> bool {
    let reply = reply.lock().unwrap_or_else(PoisonError::into_inner);
    reply.as_ref().is_some_and(DeviceReply::is_abandoned)
}

/// The devices the app is connected to, or connects to or disconnects from.
static CLAIMED: Mutex<BTreeMap<DeviceId, Held>> = Mutex::new(BTreeMap::new());

fn claimed() -> MutexGuard<'static, BTreeMap<DeviceId, Held>> {
    CLAIMED.lock().unwrap_or_else(PoisonError::into_inner)
}

struct Held {
    /// The app dropped the connection, and the host still works on it.
    ending: bool,
    reply: SharedReply,
    /// Connects when this ends.
    next: Option<DeviceReply<Connection>>,
}

impl Held {
    /// Whether this ends without the app doing anything more.
    fn is_given_up(&self) -> bool {
        self.ending || is_abandoned(&self.reply)
    }
}

/// The right to connect to a device. Two connections of one app would share
/// the system's one and end each other.
#[derive(Debug)]
struct Claim(DeviceId);

impl Claim {
    fn end(&self) {
        if let Some(held) = claimed().get_mut(&self.0) {
            held.ending = true;
        }
    }
}

impl Drop for Claim {
    fn drop(&mut self) {
        let held = claimed().remove(&self.0);
        let next = held.and_then(|held| held.next);
        if let Some(next) = next.filter(|next| !next.is_abandoned()) {
            connect(self.0.clone(), next);
        }
    }
}
