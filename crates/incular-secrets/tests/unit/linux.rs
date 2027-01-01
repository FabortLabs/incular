//! The Secret Service, played by a keyring in this process.
#![cfg(target_os = "linux")]

use crate::{Secrets, system::Keyring};
use incular_platform::device::DeviceError;
use std::{
    collections::HashMap,
    sync::{Arc, Mutex, MutexGuard},
};
use zbus::{
    Connection, Guid, ObjectServer, connection,
    object_server::SignalEmitter,
    zvariant::{ObjectPath, OwnedObjectPath, OwnedValue, Value},
};

type Attributes = HashMap<String, String>;
type Secret = (OwnedObjectPath, Vec<u8>, Vec<u8>, String);

const NONE: &str = "/";
const COLLECTION: &str = "/org/freedesktop/secrets/collection/login";
const SESSION: &str = "/org/freedesktop/secrets/session/1";
const PROMPT: &str = "/org/freedesktop/secrets/prompt/1";

fn path(path: &str) -> OwnedObjectPath {
    ObjectPath::try_from(path).expect("a path").into()
}

#[derive(Default)]
struct State {
    has_collection: bool,
    /// Another keyring has the earlier value.
    keeps_old: bool,
    is_locked: bool,
    /// The user closes the prompt.
    is_refused: bool,
    prompts: usize,
    items: Vec<(OwnedObjectPath, Attributes, Vec<u8>)>,
    made: usize,
}

#[derive(Clone)]
struct Fake(Arc<Mutex<State>>);

impl Fake {
    fn new() -> Self {
        Self(Arc::new(Mutex::new(State {
            has_collection: true,
            ..State::default()
        })))
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.0.lock().expect("no test panics with it")
    }

    async fn ask(&self, server: &ObjectServer) -> OwnedObjectPath {
        server
            .at(PROMPT, Prompt(self.clone()))
            .await
            .expect("a prompt");
        path(PROMPT)
    }
}

struct Service(Fake);

#[zbus::interface(name = "org.freedesktop.Secret.Service")]
impl Service {
    fn open_session(&self, algorithm: &str, _input: Value<'_>) -> (OwnedValue, OwnedObjectPath) {
        assert_eq!(algorithm, "plain");
        let output = Value::from("").try_into().expect("no descriptor");
        (output, path(SESSION))
    }

    fn read_alias(&self, name: &str) -> OwnedObjectPath {
        assert_eq!(name, "default");
        path(if self.0.state().has_collection {
            COLLECTION
        } else {
            NONE
        })
    }

    async fn create_collection(
        &self,
        _properties: HashMap<String, OwnedValue>,
        _alias: &str,
        #[zbus(object_server)] server: &ObjectServer,
    ) -> (OwnedObjectPath, OwnedObjectPath) {
        (path(NONE), self.0.ask(server).await)
    }

    fn search_items(&self, wanted: Attributes) -> (Vec<OwnedObjectPath>, Vec<OwnedObjectPath>) {
        let state = self.0.state();
        let fits = |has: &Attributes| {
            wanted
                .iter()
                .all(|(name, value)| has.get(name) == Some(value))
        };
        let items = state.items.iter().filter(|(_, has, _)| fits(has));
        let found = items.map(|(path, ..)| path.clone()).collect();
        if state.is_locked {
            (Vec::new(), found)
        } else {
            (found, Vec::new())
        }
    }

    async fn unlock(
        &self,
        objects: Vec<OwnedObjectPath>,
        #[zbus(object_server)] server: &ObjectServer,
    ) -> (Vec<OwnedObjectPath>, OwnedObjectPath) {
        if self.0.state().is_locked {
            (Vec::new(), self.0.ask(server).await)
        } else {
            (objects, path(NONE))
        }
    }
}

struct Collection(Fake);

#[zbus::interface(name = "org.freedesktop.Secret.Collection")]
impl Collection {
    async fn create_item(
        &self,
        properties: HashMap<String, OwnedValue>,
        secret: Secret,
        replace: bool,
        #[zbus(object_server)] server: &ObjectServer,
    ) -> (OwnedObjectPath, OwnedObjectPath) {
        assert!(replace);
        assert_eq!(secret.0.as_str(), SESSION);
        let property =
            |name: &str| properties[&format!("org.freedesktop.Secret.Item.{name}")].clone();
        assert_eq!(
            String::try_from(property("Label")).expect("a text"),
            "com.example.app: token"
        );
        let attributes = Attributes::try_from(property("Attributes")).expect("a map");
        let made = {
            let mut state = self.0.state();
            assert!(!state.is_locked);
            let keeps_old = state.keeps_old;
            state
                .items
                .retain(|(_, other, _)| keeps_old || *other != attributes);
            state.made += 1;
            let made = path(&format!("{COLLECTION}/{}", state.made));
            state.items.push((made.clone(), attributes, secret.2));
            made
        };
        let item = Item(self.0.clone(), made.clone());
        server.at(&made, item).await.expect("an item");
        (made, path(NONE))
    }
}

struct Item(Fake, OwnedObjectPath);

#[zbus::interface(name = "org.freedesktop.Secret.Item")]
impl Item {
    fn delete(&self) -> OwnedObjectPath {
        self.0.state().items.retain(|(path, ..)| *path != self.1);
        path(NONE)
    }

    fn get_secret(&self, session: OwnedObjectPath) -> (Secret,) {
        let state = self.0.state();
        assert!(!state.is_locked);
        let (_, _, value) = state
            .items
            .iter()
            .find(|(path, ..)| *path == self.1)
            .expect("kept");
        ((session, Vec::new(), value.clone(), "text/plain".into()),)
    }
}

struct Prompt(Fake);

#[zbus::interface(name = "org.freedesktop.Secret.Prompt")]
impl Prompt {
    async fn prompt(&self, _window: &str, #[zbus(signal_emitter)] emitter: SignalEmitter<'_>) {
        let is_refused = {
            let mut state = self.0.state();
            state.prompts += 1;
            if !state.is_refused {
                state.has_collection = true;
                state.is_locked = false;
            }
            state.is_refused
        };
        // Before the call has returned, as a quick user might.
        Self::completed(&emitter, is_refused, path(COLLECTION).into_inner().into())
            .await
            .expect("sent");
    }

    #[zbus(signal)]
    async fn completed(
        emitter: &SignalEmitter<'_>,
        dismissed: bool,
        result: Value<'_>,
    ) -> zbus::Result<()>;
}

/// Runs `test` with a keyring that talks to `fake`.
fn with_keyring(fake: &Fake, test: impl AsyncFnOnce(Keyring)) {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("a runtime");
    runtime.block_on(async {
        let (app, service) = tokio::net::UnixStream::pair().expect("two sockets");
        let guid = Guid::generate();
        let service = connection::Builder::unix_stream(service)
            .server(guid)
            .expect("a guid")
            .p2p()
            .serve_at("/org/freedesktop/secrets", Service(fake.clone()))
            .expect("a path")
            .serve_at(COLLECTION, Collection(fake.clone()))
            .expect("a path")
            .build();
        let app = connection::Builder::unix_stream(app).p2p().build();
        let (_service, app): (Connection, Connection) =
            tokio::try_join!(service, app).expect("they connect");
        test(Keyring::new(app).await.expect("a keyring")).await;
    });
}

#[test]
fn a_secret_stays_until_it_is_removed() {
    let fake = Fake::new();
    let secrets = Secrets::open("com.example.app");
    let other = Secrets::open_named("com.example.app", "other");
    with_keyring(&fake, async |keyring| {
        assert_eq!(keyring.get(&secrets, "token").await, Ok(None));
        for value in [&b"abc"[..], &[0, 255], b""] {
            keyring.set(&secrets, "token", value).await.expect("saved");
            assert_eq!(
                keyring.get(&secrets, "token").await,
                Ok(Some(value.to_vec()))
            );
        }
        assert_eq!(fake.state().items.len(), 1);

        assert_eq!(keyring.get(&other, "token").await, Ok(None));
        keyring.set(&other, "token", b"else").await.expect("saved");
        keyring.delete(&secrets, None).await.expect("cleared");
        assert_eq!(keyring.get(&secrets, "token").await, Ok(None));
        keyring
            .delete(&other, Some("toke"))
            .await
            .expect("nothing to do");
        assert_eq!(
            keyring.get(&other, "token").await,
            Ok(Some(b"else".to_vec()))
        );
        keyring
            .delete(&other, Some("token"))
            .await
            .expect("removed");
        assert_eq!(keyring.get(&other, "token").await, Ok(None));
    });
    assert_eq!(fake.state().prompts, 0);
}

#[test]
fn a_new_value_replaces_one_in_another_keyring() {
    let fake = Fake::new();
    let secrets = Secrets::open("com.example.app");
    let other = Secrets::open_named("com.example.app", "other");
    with_keyring(&fake, async |keyring| {
        keyring.set(&other, "token", b"else").await.expect("saved");
        keyring.set(&secrets, "token", b"old").await.expect("saved");
        fake.state().keeps_old = true;
        keyring.set(&secrets, "token", b"new").await.expect("saved");
        assert_eq!(fake.state().items.len(), 2);
        assert_eq!(
            keyring.get(&secrets, "token").await,
            Ok(Some(b"new".to_vec()))
        );
    });
}

#[test]
fn a_keyring_that_does_not_start_is_unavailable() {
    let name = |name: &str| {
        let call = zbus::Message::method_call("/", "Get").expect("a call");
        let call = call.build(&()).expect("a message");
        let name = zbus::names::OwnedErrorName::try_from(name).expect("a name");
        crate::system::bus_error(zbus::Error::MethodError(name, None, call))
    };
    for missing in ["ServiceUnknown", "TimedOut", "Spawn.ChildExited"] {
        let error = name(&format!("org.freedesktop.DBus.Error.{missing}"));
        assert_eq!(error, DeviceError::Unavailable, "{missing}");
    }
    let refused = name("org.freedesktop.DBus.Error.AccessDenied");
    assert!(matches!(refused, DeviceError::Platform { .. }));
}

#[test]
fn the_user_unlocks_the_keyring_or_does_not() {
    let fake = Fake::new();
    let secrets = Secrets::open("com.example.app");
    with_keyring(&fake, async |keyring| {
        keyring.set(&secrets, "token", b"abc").await.expect("saved");
        fake.state().is_locked = true;
        // Nothing to unlock.
        assert_eq!(keyring.get(&secrets, "none").await, Ok(None));
        assert_eq!(fake.state().prompts, 0);

        fake.state().is_refused = true;
        let refused = Err(DeviceError::Unavailable);
        assert_eq!(
            keyring.get(&secrets, "token").await,
            refused.clone().map(|()| None)
        );
        assert_eq!(keyring.set(&secrets, "token", b"new").await, refused);
        assert_eq!(keyring.delete(&secrets, None).await, refused);
        assert_eq!(fake.state().prompts, 3);

        fake.state().is_refused = false;
        assert_eq!(
            keyring.get(&secrets, "token").await,
            Ok(Some(b"abc".to_vec()))
        );
        assert_eq!(fake.state().prompts, 4);
    });
}

#[test]
fn the_first_secret_of_a_user_makes_their_keyring() {
    let fake = Fake::new();
    fake.state().has_collection = false;
    let secrets = Secrets::open("com.example.app");
    with_keyring(&fake, async |keyring| {
        keyring.set(&secrets, "token", b"abc").await.expect("saved");
        assert_eq!(
            keyring.get(&secrets, "token").await,
            Ok(Some(b"abc".to_vec()))
        );
    });
    assert_eq!(fake.state().prompts, 1);
}

#[test]
fn one_turn_at_a_time_answers_the_requests() {
    let fake = crate::fake(|request| {
        // Queued as the system would, without anyone to answer yet.
        drop(crate::queue::push(request));
    });
    let secrets = Secrets::open("com.example.app");
    let stopped = |answer: incular_platform::device::DeviceFuture<()>| {
        let waker = std::task::Waker::noop();
        std::pin::pin!(answer).poll(&mut std::task::Context::from_waker(waker))
            == std::task::Poll::Ready(Err(DeviceError::Stopped))
    };
    // Dropping the turn answers its request.
    assert!(stopped(secrets.remove("token")));
    drop(fake);

    let request = || {
        let (reply, answer) = incular_platform::device::DeviceFuture::channel();
        let store = secrets.clone();
        (crate::SecretRequest::Clear { store, reply }, answer)
    };
    let ((first, _first), (second, second_answer)) = (request(), request());
    let mut turn = crate::queue::push(first).expect("nobody else answers");
    assert!(crate::queue::push(second).is_none());
    assert!(turn.next().is_some());
    drop(turn);
    assert!(stopped(second_answer));

    let mut turn = crate::queue::push(request().0).expect("the last turn is over");
    assert!(turn.next().is_some() && turn.next().is_none());
    let next = crate::queue::push(request().0);
    // Its end must not end the turn that came after it.
    drop(turn);
    assert!(crate::queue::push(request().0).is_none());
    drop(next);
}
