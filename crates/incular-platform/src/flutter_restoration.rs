//! Flutter's optional binary restoration channel, independent of the
//! native application's versioned restoration store.

use std::{
    cell::RefCell,
    collections::BTreeMap,
    future::Future,
    pin::Pin,
    rc::{Rc, Weak},
    task::{Context, Poll, Waker},
};

use crate::flutter_restoration_session::{
    FlutterRestorationBucketHandle, FlutterRestorationSession,
};
use crate::message_codecs::{
    MessageCodecError, MessageValue, MethodCall, MethodCodecError, StandardMessageCodec,
    StandardMethodCodec,
};

#[derive(Debug, thiserror::Error)]
pub enum FlutterRestorationError {
    #[error(transparent)]
    Method(#[from] MethodCodecError),
    #[error(transparent)]
    Message(#[from] MessageCodecError),
    #[error("restoration update requires an enabled flag and optional binary bucket data")]
    InvalidUpdate,
    #[error("invalid Flutter restoration bucket")]
    InvalidBucket,
}

/// Read-only tree delivered by the Flutter engine. Native application
/// restoration scopes keep their separate ownership and storage rules.
#[derive(Debug, Default)]
pub struct FlutterRestorationBucket {
    pub(crate) values: BTreeMap<String, MessageValue>,
    pub(crate) children: BTreeMap<String, FlutterRestorationBucket>,
}

impl FlutterRestorationBucket {
    #[must_use]
    pub fn read(&self, key: &str) -> Option<&MessageValue> {
        self.values.get(key)
    }

    #[must_use]
    pub fn child(&self, key: &str) -> Option<&Self> {
        self.children.get(key)
    }

    fn decode(value: MessageValue) -> Result<Self, FlutterRestorationError> {
        let MessageValue::Map(fields) = value else {
            return Err(FlutterRestorationError::InvalidBucket);
        };
        let mut result = Self::default();
        for (key, field) in fields {
            match key {
                MessageValue::String(key) if key == "v" => {
                    result.values = string_map(field)?;
                }
                MessageValue::String(key) if key == "c" => {
                    for (key, child) in string_map(field)? {
                        result.children.insert(key, Self::decode(child)?);
                    }
                }
                _ => return Err(FlutterRestorationError::InvalidBucket),
            }
        }
        Ok(result)
    }
}

fn string_map(
    data: MessageValue,
) -> Result<BTreeMap<String, MessageValue>, FlutterRestorationError> {
    let MessageValue::Map(fields) = data else {
        return Err(FlutterRestorationError::InvalidBucket);
    };
    fields
        .into_iter()
        .map(|(key, value)| match key {
            MessageValue::String(key) => Ok((key, value)),
            _ => Err(FlutterRestorationError::InvalidBucket),
        })
        .collect()
}

struct PublishedRoot {
    snapshot: Rc<FlutterRestorationBucket>,
    writable: FlutterRestorationSession,
}

type Root = Option<Rc<PublishedRoot>>;

#[derive(Default)]
struct PendingRoot {
    value: RefCell<Option<Root>>,
    waiters: RefCell<Vec<Waker>>,
}

impl PendingRoot {
    fn complete(&self, value: Root) -> Vec<Waker> {
        *self.value.borrow_mut() = Some(value);
        std::mem::take(&mut *self.waiters.borrow_mut())
    }
}

/// Repeated root reads share the same in-flight completion.
pub struct FlutterRestorationRoot {
    pending: Rc<PendingRoot>,
}

impl FlutterRestorationRoot {
    #[must_use]
    pub fn shares_completion_with(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.pending, &other.pending)
    }

    /// Views the same completion as a stable, writable bucket handle.
    #[must_use]
    pub fn into_writable(self) -> FlutterRestorationWritableRoot {
        FlutterRestorationWritableRoot(self)
    }
}

impl Future for FlutterRestorationRoot {
    type Output = Option<Rc<FlutterRestorationBucket>>;

    fn poll(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Self::Output> {
        self.poll_root(cx)
            .map(|value| value.map(|root| root.snapshot.clone()))
    }
}

impl FlutterRestorationRoot {
    fn poll_root(&self, cx: &mut Context<'_>) -> Poll<Root> {
        if let Some(value) = self.pending.value.borrow().as_ref() {
            return Poll::Ready(value.clone());
        }
        let mut waiters = self.pending.waiters.borrow_mut();
        if !waiters.iter().any(|waiter| waiter.will_wake(cx.waker())) {
            waiters.push(cx.waker().clone());
        }
        Poll::Pending
    }
}

/// A writable view of the channel's shared root completion.
pub struct FlutterRestorationWritableRoot(FlutterRestorationRoot);

impl FlutterRestorationWritableRoot {
    #[must_use]
    pub fn shares_completion_with(&self, other: &Self) -> bool {
        self.0.shares_completion_with(&other.0)
    }
}

impl Future for FlutterRestorationWritableRoot {
    type Output = Option<FlutterRestorationBucketHandle>;

    fn poll(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Self::Output> {
        self.0
            .poll_root(cx)
            .map(|value| value.map(|root| root.writable.root()))
    }
}

/// The outgoing get call and identity needed to apply its eventual reply.
pub struct FlutterRestorationGet {
    pending: Weak<PendingRoot>,
    payload: Vec<u8>,
}

impl FlutterRestorationGet {
    #[must_use]
    pub fn payload(&self) -> &[u8] {
        &self.payload
    }
}

#[derive(Default)]
enum RootState {
    #[default]
    Unrequested,
    Pending(Rc<PendingRoot>),
    Ready(Root),
}

type Listener = Rc<dyn Fn()>;

/// Owns one opt-in flutter/restoration state machine. It does not read
/// or write the native application restoration store.
#[derive(Default)]
pub struct FlutterRestorationChannel {
    state: RefCell<RootState>,
    listeners: RefCell<Vec<Listener>>,
    replacing: std::cell::Cell<bool>,
}

impl FlutterRestorationChannel {
    pub const CHANNEL: &str = "flutter/restoration";

    /// The first unknown root returns a get command. Subsequent reads of
    /// the same outstanding root return a shared completion without
    /// issuing another platform message.
    pub fn root_bucket(
        &self,
    ) -> Result<(FlutterRestorationRoot, Option<FlutterRestorationGet>), FlutterRestorationError>
    {
        let mut state = self.state.borrow_mut();
        match &*state {
            RootState::Unrequested => {
                let payload = StandardMethodCodec::encode_method_call(&MethodCall {
                    method: "get".into(),
                    arguments: MessageValue::Null,
                })?;
                let pending = Rc::new(PendingRoot::default());
                let request = FlutterRestorationGet {
                    pending: Rc::downgrade(&pending),
                    payload,
                };
                *state = RootState::Pending(pending.clone());
                Ok((FlutterRestorationRoot { pending }, Some(request)))
            }
            RootState::Pending(pending) => Ok((
                FlutterRestorationRoot {
                    pending: pending.clone(),
                },
                None,
            )),
            RootState::Ready(root) => {
                let pending = Rc::new(PendingRoot {
                    value: RefCell::new(Some(root.clone())),
                    ..PendingRoot::default()
                });
                Ok((FlutterRestorationRoot { pending }, None))
            }
        }
    }

    /// Reads the live root using the same get command and shared completion
    /// as the read-only snapshot API, without issuing a second request.
    pub fn writable_root_bucket(
        &self,
    ) -> Result<
        (
            FlutterRestorationWritableRoot,
            Option<FlutterRestorationGet>,
        ),
        FlutterRestorationError,
    > {
        let (root, get) = self.root_bucket()?;
        Ok((root.into_writable(), get))
    }

    /// A push supersedes the active get. Foreign and stale replies do
    /// not change the root or wake any listeners.
    pub fn complete_get(
        &self,
        request: &FlutterRestorationGet,
        reply: Option<&[u8]>,
    ) -> Result<bool, FlutterRestorationError> {
        let Some(pending) = request.pending.upgrade() else {
            return Ok(false);
        };
        if !matches!(&*self.state.borrow(), RootState::Pending(current) if Rc::ptr_eq(current, &pending))
        {
            return Ok(false);
        }
        let value = reply
            .map(StandardMethodCodec::decode_envelope)
            .transpose()?
            .unwrap_or(MessageValue::Null);
        self.commit(decode_update(value)?);
        Ok(true)
    }

    /// Applies an incoming engine push and returns the standard success
    /// envelope. Unrelated methods are left to the embedder.
    pub fn handle_platform_message(
        &self,
        bytes: &[u8],
    ) -> Result<Option<Vec<u8>>, FlutterRestorationError> {
        let call = StandardMethodCodec::decode_method_call(bytes)?;
        if call.method != "push" {
            return Ok(None);
        }
        let root = decode_update(call.arguments)?;
        let reply = StandardMethodCodec::encode_success_envelope(&MessageValue::Null)?;
        self.commit(root);
        Ok(Some(reply))
    }

    /// Reads the synchronous replacement marker used for the first frame
    /// after an already-known root is replaced by an enabled root.
    #[must_use]
    pub fn is_replacing(&self) -> bool {
        self.replacing.get()
    }

    /// Acknowledges completion of the host frame after a replacement.
    pub fn finish_frame(&self) {
        self.replacing.set(false);
    }

    /// Observes root changes. Listeners live as long as this channel.
    pub fn on_root_changed(&self, listener: impl Fn() + 'static) {
        self.listeners.borrow_mut().push(Rc::new(listener));
    }

    fn commit(&self, root: Root) {
        let old = self.state.replace(RootState::Ready(root.clone()));
        self.replacing
            .set(matches!(old, RootState::Ready(_)) && root.is_some());
        let (previous, waiters) = match old {
            RootState::Pending(pending) => (None, pending.complete(root.clone())),
            RootState::Ready(previous) => (previous, Vec::new()),
            RootState::Unrequested => (None, Vec::new()),
        };
        if root.is_some() || previous.is_some() {
            let listeners = self.listeners.borrow().clone();
            for listener in listeners {
                listener();
            }
        }
        if let Some(previous) = previous {
            previous.writable.retire();
        }
        for waiter in waiters {
            waiter.wake();
        }
    }
}

impl Drop for FlutterRestorationChannel {
    fn drop(&mut self) {
        if let RootState::Ready(Some(current)) = self.state.get_mut() {
            current.writable.retire();
        }
    }
}

fn decode_update(update: MessageValue) -> Result<Root, FlutterRestorationError> {
    let entries = match update {
        MessageValue::Null => return Ok(None),
        MessageValue::Map(entries) => entries,
        _ => return Err(FlutterRestorationError::InvalidUpdate),
    };
    let mut enabled = None;
    let mut data = None;
    for (key, value) in entries {
        match key {
            MessageValue::String(key) if key == "enabled" => enabled = Some(value),
            MessageValue::String(key) if key == "data" => data = Some(value),
            _ => (),
        }
    }
    let data = match data {
        Some(MessageValue::Bytes(data)) => Some(data),
        None | Some(MessageValue::Null) => None,
        _ => return Err(FlutterRestorationError::InvalidUpdate),
    };
    match enabled {
        Some(MessageValue::Bool(false)) if data.is_none() => Ok(None),
        Some(MessageValue::Bool(true)) => {
            let root = match data {
                Some(data) => match StandardMessageCodec::decode_message(Some(&data))? {
                    MessageValue::Null => FlutterRestorationBucket::default(),
                    bucket => FlutterRestorationBucket::decode(bucket)?,
                },
                None => FlutterRestorationBucket::default(),
            };
            let writable = FlutterRestorationSession::new(Some(&root), None);
            Ok(Some(Rc::new(PublishedRoot {
                snapshot: Rc::new(root),
                writable,
            })))
        }
        _ => Err(FlutterRestorationError::InvalidUpdate),
    }
}
