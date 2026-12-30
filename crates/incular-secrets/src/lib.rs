//! Keeps small secrets, such as a login token, in the store that each system
//! has for them, with the same calls on every platform.
//!
//! ```
//! use incular_platform::device::DeviceError;
//! use incular_secrets::Secrets;
//!
//! async fn keep_login(token: &str) -> Result<(), DeviceError> {
//!     let secrets = Secrets::open("com.example.app");
//!     secrets.set("token", token).await?;
//!     assert_eq!(secrets.get("token").await?.as_deref(), Some(token));
//!     secrets.remove("token").await
//! }
//! # let _fake = incular_secrets::fake_in_memory();
//! # let login = std::pin::pin!(keep_login("abc"));
//! # let mut context = std::task::Context::from_waker(std::task::Waker::noop());
//! # assert_eq!(login.poll(&mut context), std::task::Poll::Ready(Ok(())));
//! ```
//!
//! Browsers have no such store. There the values are encrypted with a key that
//! no script can read, but every script of the site can still ask for the
//! values. See [`SecretCapabilities::system_store`].
//!
//! The functions need no context and may be called from any thread. Calls are
//! answered in the order they were made, awaited or not.

#[cfg(any(
    target_os = "android",
    target_os = "ios",
    target_os = "macos",
    target_os = "linux",
    target_os = "windows",
    target_arch = "wasm32"
))]
mod queue;
mod request;
#[cfg_attr(target_os = "android", path = "android.rs")]
#[cfg_attr(any(target_os = "ios", target_os = "macos"), path = "apple.rs")]
#[cfg_attr(target_os = "linux", path = "linux.rs")]
#[cfg_attr(target_os = "windows", path = "windows.rs")]
#[cfg_attr(target_arch = "wasm32", path = "web.rs")]
#[cfg_attr(
    not(any(
        target_os = "android",
        target_os = "ios",
        target_os = "macos",
        target_os = "linux",
        target_os = "windows",
        target_arch = "wasm32"
    )),
    path = "unsupported.rs"
)]
mod system;

#[cfg(all(test, target_os = "linux"))]
#[path = "../tests/unit/linux.rs"]
mod tests;

pub use request::{SecretReply, SecretRequest};

use incular_platform::{
    CapabilitySupport,
    device::{DeviceError, DeviceFuture, DeviceHost, FakeHost},
};
use std::{
    collections::HashMap,
    sync::{Arc, Mutex, Once, PoisonError},
};

/// What the system can do.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct SecretCapabilities {
    /// [`Secrets`] works. Not so in a page without HTTPS.
    pub store: CapabilitySupport,
    /// The system itself holds the values or their key. Not so in browsers:
    /// whoever can run a script in any page of the site, or use the browser as this user,
    /// can read the values.
    pub system_store: CapabilitySupport,
}

/// What this platform can do. Linux may still answer
/// [`DeviceError::Unavailable`] when no keyring service runs.
#[must_use]
pub fn capabilities() -> SecretCapabilities {
    system::capabilities()
}

/// The longest name of a secret and of a store, in bytes.
const MAX_NAME: usize = 100;

/// The secrets of an app. Cheap to clone, and to open again.
///
/// Meant for tokens, passwords and keys. Keep larger data in a file, encrypted
/// with a key from here.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Secrets {
    id: Arc<str>,
    name: Arc<str>,
}

impl Secrets {
    /// The secrets of the app `id`, the one in `Incular.toml`, such as
    /// "com.example.app". Reads nothing yet.
    #[must_use]
    pub fn open(id: impl Into<Arc<str>>) -> Self {
        Self::open_named(id, "secrets")
    }

    /// Further secrets apart from the others, such as one set for each
    /// account.
    ///
    /// The id and the name may hold ASCII letters, digits, `.`, `-` and `_`,
    /// begin and end with a letter or digit, and be 100 long. Otherwise every
    /// call answers [`DeviceError::Platform`].
    #[must_use]
    pub fn open_named(id: impl Into<Arc<str>>, name: impl Into<Arc<str>>) -> Self {
        Self {
            id: id.into(),
            name: name.into(),
        }
    }

    #[must_use]
    pub fn id(&self) -> &str {
        &self.id
    }

    #[must_use]
    pub fn name(&self) -> &str {
        &self.name
    }

    /// The text saved as `key`, or `None`. A value that the system can no
    /// longer decrypt counts as `None` too: the user has to log in again.
    /// Bytes that are not text answer [`DeviceError::Platform`]; see
    /// [`get_bytes`](Self::get_bytes).
    pub fn get(&self, key: impl Into<String>) -> DeviceFuture<Option<String>> {
        let (reply, answer) = DeviceFuture::channel();
        self.request_value(key.into(), SecretReply::text(reply));
        answer
    }

    /// Like [`get`](Self::get), for any bytes.
    pub fn get_bytes(&self, key: impl Into<String>) -> DeviceFuture<Option<Vec<u8>>> {
        let (reply, answer) = DeviceFuture::channel();
        self.request_value(key.into(), SecretReply::bytes(reply));
        answer
    }

    fn request_value(&self, key: String, reply: SecretReply) {
        match self.check(Some(&key)) {
            Ok(()) => host().send(SecretRequest::Get {
                store: self.clone(),
                key,
                reply,
            }),
            Err(error) => reply.send(Err(error)),
        }
    }

    /// Saves `value`, text or bytes, in place of an earlier one. `key` is any
    /// text of up to 100 bytes.
    pub fn set(&self, key: impl Into<String>, value: impl Into<Vec<u8>>) -> DeviceFuture<()> {
        let key = key.into();
        if let Err(error) = self.check(Some(&key)) {
            return DeviceFuture::ready(Err(error));
        }
        let value = value.into();
        host().ask(|reply| SecretRequest::Set {
            store: self.clone(),
            key,
            value,
            reply,
        })
    }

    /// Forgets the value of `key`. Fine if there is none.
    pub fn remove(&self, key: impl Into<String>) -> DeviceFuture<()> {
        let key = key.into();
        if let Err(error) = self.check(Some(&key)) {
            return DeviceFuture::ready(Err(error));
        }
        host().ask(|reply| SecretRequest::Remove {
            store: self.clone(),
            key,
            reply,
        })
    }

    /// Forgets every value of this store, such as when the user logs out.
    pub fn clear(&self) -> DeviceFuture<()> {
        if let Err(error) = self.check(None) {
            return DeviceFuture::ready(Err(error));
        }
        host().ask(|reply| SecretRequest::Clear {
            store: self.clone(),
            reply,
        })
    }

    fn check(&self, key: Option<&str>) -> Result<(), DeviceError> {
        // Both name directories on some systems.
        let is_plain = |name: &str| {
            name.len() <= MAX_NAME
                && name.starts_with(|first: char| first.is_ascii_alphanumeric())
                && name.ends_with(|last: char| last.is_ascii_alphanumeric())
                && name
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || b".-_".contains(&byte))
        };
        let wrong = if !is_plain(&self.id) {
            format!("{:?} cannot be the id of an app", self.id)
        } else if !is_plain(&self.name) {
            format!("{:?} cannot name a store of secrets", self.name)
        } else if key.is_some_and(|key| key.is_empty() || key.len() > MAX_NAME) {
            format!("the key of a secret has 1 to {MAX_NAME} bytes")
        } else {
            return Ok(());
        };
        Err(platform_error(0, wrong))
    }
}

fn platform_error(code: i64, message: impl Into<String>) -> DeviceError {
    DeviceError::Platform {
        code,
        message: message.into(),
    }
}

static HOST: DeviceHost<SecretRequest> = DeviceHost::new();

fn host() -> &'static DeviceHost<SecretRequest> {
    static INSTALLED: Once = Once::new();
    INSTALLED.call_once(|| HOST.install(system::answer));
    &HOST
}

/// Lets `handler` answer in place of the system until the result is dropped,
/// for tests of what an app does when the store fails.
///
/// ```
/// use incular_platform::device::DeviceError;
///
/// let _locked = incular_secrets::fake(|request| request.fail(DeviceError::Unavailable));
/// ```
///
/// See [`DeviceHost::fake`] for tests that run at the same time.
pub fn fake(handler: impl Fn(SecretRequest) + Send + Sync + 'static) -> FakeHost {
    HOST.fake(handler)
}

/// Keeps the secrets in memory until the result is dropped, for tests. It
/// starts empty and answers at once.
pub fn fake_in_memory() -> FakeHost {
    let values = Mutex::new(HashMap::<(Secrets, String), Vec<u8>>::new());
    fake(move |request| {
        let mut values = values.lock().unwrap_or_else(PoisonError::into_inner);
        // The reply may run code that uses the store again.
        match request {
            SecretRequest::Get { store, key, reply } => {
                let value = values.get(&(store, key)).cloned();
                drop(values);
                reply.send(Ok(value));
            }
            SecretRequest::Set {
                store,
                key,
                value,
                reply,
            } => {
                values.insert((store, key), value);
                drop(values);
                reply.send(Ok(()));
            }
            SecretRequest::Remove { store, key, reply } => {
                values.remove(&(store, key));
                drop(values);
                reply.send(Ok(()));
            }
            SecretRequest::Clear { store, reply } => {
                values.retain(|(other, _), _| *other != store);
                drop(values);
                reply.send(Ok(()));
            }
        }
    })
}
