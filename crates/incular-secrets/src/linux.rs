//! The Secret Service that GNOME Keyring, KWallet and KeePassXC offer on the
//! session bus.

use crate::{SecretCapabilities, SecretRequest, Secrets, platform_error, queue};
use futures_util::StreamExt as _;
use incular_platform::{
    CapabilitySupport::Supported,
    device::{DeviceError, spawn},
};
use std::collections::HashMap;
use zbus::{
    Connection,
    zvariant::{ObjectPath, OwnedObjectPath, OwnedValue, Value},
};

pub(crate) fn capabilities() -> SecretCapabilities {
    SecretCapabilities {
        store: Supported,
        system_store: Supported,
    }
}

/// What keyring programs take as the kind of the entry.
const SCHEMA: &str = "dev.incular.Secrets";

#[zbus::proxy(
    interface = "org.freedesktop.Secret.Service",
    default_service = "org.freedesktop.secrets",
    default_path = "/org/freedesktop/secrets",
    gen_blocking = false
)]
trait Service {
    fn open_session(
        &self,
        algorithm: &str,
        input: &Value<'_>,
    ) -> zbus::Result<(OwnedValue, OwnedObjectPath)>;
    fn read_alias(&self, name: &str) -> zbus::Result<OwnedObjectPath>;
    fn create_collection(
        &self,
        properties: HashMap<&str, Value<'_>>,
        alias: &str,
    ) -> zbus::Result<(OwnedObjectPath, OwnedObjectPath)>;
    fn search_items(
        &self,
        attributes: &HashMap<&str, &str>,
    ) -> zbus::Result<(Vec<OwnedObjectPath>, Vec<OwnedObjectPath>)>;
    fn unlock(
        &self,
        objects: &[ObjectPath<'_>],
    ) -> zbus::Result<(Vec<OwnedObjectPath>, OwnedObjectPath)>;
}

#[zbus::proxy(
    interface = "org.freedesktop.Secret.Collection",
    default_service = "org.freedesktop.secrets",
    gen_blocking = false
)]
trait Collection {
    fn create_item(
        &self,
        properties: HashMap<&str, Value<'_>>,
        secret: &Secret,
        replace: bool,
    ) -> zbus::Result<(OwnedObjectPath, OwnedObjectPath)>;
}

#[zbus::proxy(
    interface = "org.freedesktop.Secret.Item",
    default_service = "org.freedesktop.secrets",
    gen_blocking = false
)]
trait Item {
    fn delete(&self) -> zbus::Result<OwnedObjectPath>;
    fn get_secret(&self, session: &ObjectPath<'_>) -> zbus::Result<(Secret,)>;
}

#[zbus::proxy(
    interface = "org.freedesktop.Secret.Prompt",
    default_service = "org.freedesktop.secrets",
    gen_blocking = false
)]
trait Prompt {
    fn prompt(&self, window: &str) -> zbus::Result<()>;

    #[zbus(signal)]
    fn completed(&self, dismissed: bool, result: Value<'_>) -> zbus::Result<()>;
}

/// The session, what the encryption of a session needs, the value and its kind.
type Secret = (OwnedObjectPath, Vec<u8>, Vec<u8>, String);

pub(crate) fn answer(request: SecretRequest) {
    if let Some(turn) = queue::push(request) {
        // The future only says when the work ended.
        drop(spawn(async move {
            turn.answer().await;
            Ok(())
        }));
    }
}

pub(crate) async fn get(store: &Secrets, key: &str) -> Result<Option<Vec<u8>>, DeviceError> {
    keyring().await?.get(store, key).await
}

pub(crate) async fn set(store: &Secrets, key: &str, value: &[u8]) -> Result<(), DeviceError> {
    keyring().await?.set(store, key, value).await
}

pub(crate) async fn remove(store: &Secrets, key: &str) -> Result<(), DeviceError> {
    keyring().await?.delete(store, Some(key)).await
}

pub(crate) async fn clear(store: &Secrets) -> Result<(), DeviceError> {
    keyring().await?.delete(store, None).await
}

async fn keyring() -> Result<Keyring, DeviceError> {
    Keyring::new(Connection::session().await.map_err(bus_error)?).await
}

/// What the entries of `store` have in common, and of `key` alone.
fn attributes<'a>(store: &'a Secrets, key: Option<&'a str>) -> HashMap<&'a str, &'a str> {
    let mut attributes = HashMap::from([
        ("xdg:schema", SCHEMA),
        ("application", store.id()),
        ("store", store.name()),
    ]);
    if let Some(key) = key {
        attributes.insert("key", key);
    }
    attributes
}

/// The service puts this in place of a path when there is none.
fn is_none(path: &ObjectPath<'_>) -> bool {
    path.as_str() == "/"
}

pub(crate) struct Keyring {
    service: ServiceProxy<'static>,
    connection: Connection,
}

impl Keyring {
    pub(crate) async fn new(connection: Connection) -> Result<Self, DeviceError> {
        let service = ServiceProxy::new(&connection).await.map_err(bus_error)?;
        Ok(Self {
            service,
            connection,
        })
    }

    /// The values cross the user's own bus as they are: whoever can listen
    /// there can ask the service for them too. The service forgets the session
    /// when the connection closes.
    async fn session(&self) -> Result<OwnedObjectPath, DeviceError> {
        let (_, session) = self
            .service
            .open_session("plain", &Value::from(""))
            .await
            .map_err(bus_error)?;
        Ok(session)
    }

    /// The entries of `store`, or the one of `key`, after the user unlocked
    /// them if needed.
    async fn items(
        &self,
        store: &Secrets,
        key: Option<&str>,
    ) -> Result<Vec<OwnedObjectPath>, DeviceError> {
        let (mut items, locked) = self
            .service
            .search_items(&attributes(store, key))
            .await
            .map_err(bus_error)?;
        self.unlock(&locked).await?;
        items.extend(locked);
        Ok(items)
    }

    async fn unlock(&self, objects: &[OwnedObjectPath]) -> Result<(), DeviceError> {
        if objects.is_empty() {
            return Ok(());
        }
        let objects: Vec<_> = objects.iter().map(|object| object.as_ref()).collect();
        let (_, prompt) = self.service.unlock(&objects).await.map_err(bus_error)?;
        self.ask_user(prompt).await.map(drop)
    }

    pub(crate) async fn get(
        &self,
        store: &Secrets,
        key: &str,
    ) -> Result<Option<Vec<u8>>, DeviceError> {
        let Some(item) = self.items(store, Some(key)).await?.into_iter().next() else {
            return Ok(None);
        };
        let session = self.session().await?;
        let item = ItemProxy::new(&self.connection, item)
            .await
            .map_err(bus_error)?;
        let ((_, _, value, _),) = item.get_secret(&session).await.map_err(bus_error)?;
        Ok(Some(value))
    }

    pub(crate) async fn set(
        &self,
        store: &Secrets,
        key: &str,
        value: &[u8],
    ) -> Result<(), DeviceError> {
        let collection = self.collection().await?;
        self.unlock(std::slice::from_ref(&collection)).await?;
        let session = self.session().await?;
        let label = format!("{}: {key}", store.id());
        let properties = HashMap::from([
            ("org.freedesktop.Secret.Item.Label", Value::from(label)),
            (
                "org.freedesktop.Secret.Item.Attributes",
                Value::from(attributes(store, Some(key))),
            ),
        ]);
        let secret = (
            session,
            Vec::new(),
            value.to_vec(),
            "application/octet-stream".to_owned(),
        );
        let (saved, prompt) = CollectionProxy::new(&self.connection, collection)
            .await
            .map_err(bus_error)?
            .create_item(properties, &secret, true)
            .await
            .map_err(bus_error)?;
        let asked = self.ask_user(prompt).await?;
        let saved = asked
            .and_then(|item| OwnedObjectPath::try_from(item).ok())
            .unwrap_or(saved);
        // An earlier value stays in another keyring if the user has chosen a
        // new default since. A locked one is left, to ask for no password.
        let (items, _) = self
            .service
            .search_items(&attributes(store, Some(key)))
            .await
            .map_err(bus_error)?;
        for item in items.into_iter().filter(|item| *item != saved) {
            self.delete_item(item).await?;
        }
        Ok(())
    }

    pub(crate) async fn delete(
        &self,
        store: &Secrets,
        key: Option<&str>,
    ) -> Result<(), DeviceError> {
        for item in self.items(store, key).await? {
            self.delete_item(item).await?;
        }
        Ok(())
    }

    async fn delete_item(&self, item: OwnedObjectPath) -> Result<(), DeviceError> {
        let prompt = ItemProxy::new(&self.connection, item)
            .await
            .map_err(bus_error)?
            .delete()
            .await
            .map_err(bus_error)?;
        self.ask_user(prompt).await.map(drop)
    }

    /// Where the user's programs keep their secrets. The user makes one if
    /// there is none, by choosing its password.
    async fn collection(&self) -> Result<OwnedObjectPath, DeviceError> {
        const DEFAULT: &str = "default";
        let collection = self.service.read_alias(DEFAULT).await.map_err(bus_error)?;
        if !is_none(&collection) {
            return Ok(collection);
        }
        let properties = HashMap::from([(
            "org.freedesktop.Secret.Collection.Label",
            Value::from("Default keyring"),
        )]);
        let (collection, prompt) = self
            .service
            .create_collection(properties, DEFAULT)
            .await
            .map_err(bus_error)?;
        if !is_none(&collection) {
            return Ok(collection);
        }
        self.ask_user(prompt)
            .await?
            .and_then(|result| OwnedObjectPath::try_from(result).ok())
            .filter(|collection| !is_none(collection))
            .ok_or(DeviceError::Unavailable)
    }

    /// Shows the service's own window, unless `prompt` is no prompt, and
    /// returns its result. The user may close it.
    async fn ask_user(&self, prompt: OwnedObjectPath) -> Result<Option<OwnedValue>, DeviceError> {
        if is_none(&prompt) {
            return Ok(None);
        }
        let prompt = PromptProxy::new(&self.connection, prompt)
            .await
            .map_err(bus_error)?;
        // First, so that a quick answer is not missed.
        let mut completed = prompt.receive_completed().await.map_err(bus_error)?;
        let service_ended = async {
            if !self.connection.is_bus() {
                return std::future::pending().await;
            }
            match prompt.inner().receive_owner_changed().await {
                Ok(mut owners) => {
                    owners.next().await;
                    Ok(())
                }
                Err(error) => Err(bus_error(error)),
            }
        };
        prompt.prompt("").await.map_err(bus_error)?;
        let completed = tokio::select! {
            completed = completed.next() => completed,
            ended = service_ended => {
                ended?;
                None
            }
        };
        let completed = completed.ok_or(DeviceError::Unavailable)?;
        let result = completed.args().map_err(bus_error)?;
        if *result.dismissed() {
            return Err(DeviceError::Unavailable);
        }
        result
            .result()
            .try_to_owned()
            .map(Some)
            .map_err(|error| platform_error(0, error.to_string()))
    }
}

pub(crate) fn bus_error(error: zbus::Error) -> DeviceError {
    match error {
        zbus::Error::MethodError(name, message, _) => match name.as_str() {
            // No program offers the service or it does not start, or the user
            // left it locked.
            "org.freedesktop.DBus.Error.ServiceUnknown"
            | "org.freedesktop.DBus.Error.NameHasNoOwner"
            | "org.freedesktop.DBus.Error.NoReply"
            | "org.freedesktop.DBus.Error.TimedOut"
            | "org.freedesktop.DBus.Error.Disconnected"
            | "org.freedesktop.Secret.Error.IsLocked" => DeviceError::Unavailable,
            name if name.starts_with("org.freedesktop.DBus.Error.Spawn.") => {
                DeviceError::Unavailable
            }
            name => platform_error(0, format!("{name}: {}", message.unwrap_or_default())),
        },
        // There is no session bus, as in some containers.
        zbus::Error::Connection(..)
        | zbus::Error::Handshake(_)
        | zbus::Error::InputOutput(_)
        | zbus::Error::Address(_) => DeviceError::Unavailable,
        error => platform_error(0, error.to_string()),
    }
}
