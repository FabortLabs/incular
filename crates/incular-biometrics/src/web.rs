//! WebAuthn: browsers ask for a finger, a face or the PIN before the device
//! uses a passkey, and say whether they did.
//!
//! A login sends the passkey's signature to a server. This only needs the
//! check, so the signature is dropped, and the browser is believed as the
//! system is elsewhere. The passkey is made at the first check, which asks the
//! user just the same.

use crate::{
    BiometricCapabilities, BiometricError, BiometricRequest, BiometricStatus, VerifyOptions,
    VerifyReply,
    outcome::{StoredPasskey, is_user_verified, webauthn_error},
};
use incular_platform::{
    CapabilitySupport::{Supported, Unsupported},
    device::DeviceError,
};
use js_sys::{Array, ArrayBuffer, JsString, Object, Reflect, Uint8Array};
use std::cell::{Cell, RefCell};
use wasm_bindgen::{JsCast as _, JsValue};
use wasm_bindgen_futures::{JsFuture, spawn_local};
use web_sys::{
    AbortController, AbortSignal, AuthenticatorAssertionResponse, AuthenticatorAttachment,
    AuthenticatorAttestationResponse, AuthenticatorSelectionCriteria, CredentialCreationOptions,
    CredentialRequestOptions, PublicKeyCredential, PublicKeyCredentialCreationOptions,
    PublicKeyCredentialDescriptor, PublicKeyCredentialParameters,
    PublicKeyCredentialRequestOptions, PublicKeyCredentialRpEntity, PublicKeyCredentialType,
    PublicKeyCredentialUserEntity, Storage, UserVerificationRequirement, Window,
};

pub(crate) const CAPABILITIES: BiometricCapabilities = BiometricCapabilities {
    verify: Supported,
    biometrics_only: Unsupported,
    shows_reason: Unsupported,
};

/// Where the page keeps the id of its passkey, which is no secret.
const STORED: &str = "incular.biometrics.passkey";

/// Whose passkeys the page makes where it cannot remember any. Each check makes
/// one there, which takes the place of the last.
const USER: &[u8] = b"incular.biometrics";

/// ES256 and RS256, which between them every device has.
const ALGORITHMS: [i32; 2] = [-7, -257];

thread_local! {
    static OPEN: RefCell<Vec<(u64, AbortController)>> = const { RefCell::new(Vec::new()) };
    static NEXT: Cell<u64> = const { Cell::new(0) };
}

/// Runs inside the call of the app: a prompt opens only during a click.
pub(crate) fn answer(request: BiometricRequest) {
    match request {
        BiometricRequest::Status { reply } => {
            spawn_local(async move { reply.send(status().await) });
        }
        BiometricRequest::Verify { options, reply } => verify(&options, reply),
    }
}

/// The window, if its browser and its address allow passkeys.
fn window() -> Result<Window, DeviceError> {
    let window = web_sys::window().ok_or(DeviceError::Unsupported)?;
    let has_passkeys = window.is_secure_context()
        && Reflect::has(&window, &"PublicKeyCredential".into()).unwrap_or(false);
    has_passkeys
        .then_some(window)
        .ok_or(DeviceError::Unsupported)
}

async fn status() -> Result<BiometricStatus, DeviceError> {
    window()?;
    let asked = PublicKeyCredential::is_user_verifying_platform_authenticator_available();
    let available: JsValue = JsFuture::from(asked)
        .await
        .map_err(|_| DeviceError::Unavailable)?;
    Ok(if available.is_truthy() {
        BiometricStatus::Ready
    } else {
        BiometricStatus::Unavailable
    })
}

fn verify(options: &VerifyOptions, reply: VerifyReply) {
    if options.is_biometrics_only() {
        return reply.send(Err(DeviceError::Unsupported.into()));
    }
    let prompt = match open() {
        Ok(prompt) => prompt,
        Err(error) => return reply.send(Err(error)),
    };
    let id = NEXT.replace(NEXT.get() + 1);
    OPEN.with_borrow_mut(|open| open.push((id, prompt.controller.clone())));
    reply.on_cancel(move || {
        if let Some(controller) = close(id) {
            controller.abort();
        }
    });
    spawn_local(async move {
        let result = prompt.finish().await;
        close(id);
        reply.send(result);
    });
}

fn close(id: u64) -> Option<AbortController> {
    OPEN.with_borrow_mut(|open| {
        let index = open.iter().position(|(open, _)| *open == id)?;
        Some(open.swap_remove(index).1)
    })
}

struct Prompt {
    controller: AbortController,
    asked: js_sys::Promise,
    passkey: Passkey,
}

fn open() -> Result<Prompt, BiometricError> {
    let window = window()?;
    // Older browsers do not tell; they refuse by themselves.
    let is_click = Reflect::get(&window.navigator(), &"userActivation".into())
        .and_then(|activation| Reflect::get(&activation, &"isActive".into()))
        .ok()
        .and_then(|active| active.as_bool());
    if is_click == Some(false) {
        return Err(DeviceError::NeedsUserGesture.into());
    }
    let controller = AbortController::new().map_err(|error| read(&error))?;
    let signal = controller.signal();
    let passkey = Passkey::load(&window);
    let asked = match &passkey.kept.credential {
        Some(id) => ask(&window, id, &signal),
        None => create(&window, &passkey.kept.user, &signal),
    }
    .map_err(|error| read(&error))?;
    Ok(Prompt {
        controller,
        asked,
        passkey,
    })
}

impl Prompt {
    async fn finish(mut self) -> Result<(), BiometricError> {
        let result = self.wait().await;
        let kept = &mut self.passkey.kept;
        match &result {
            Ok(id) => {
                kept.credential = Some(id.clone());
                kept.is_doubted = false;
            }
            Err(_) if kept.credential.is_some() => kept.doubt(),
            Err(_) => return result.map(drop),
        }
        self.passkey.store();
        result.map(drop)
    }

    /// The id of the passkey, once the user was recognized.
    async fn wait(&mut self) -> Result<Vec<u8>, BiometricError> {
        let answer = JsFuture::from(self.asked.clone())
            .await
            .map_err(|error| read(&error))?;
        // Null, or what another kind of prompt returned.
        let credential: PublicKeyCredential = answer
            .dyn_into()
            .map_err(|_| BiometricError::NotRecognized)?;
        let id = bytes(&credential.raw_id());
        let known = self.passkey.kept.credential.as_ref();
        if known.is_some_and(|known| *known != id) {
            return Err(BiometricError::NotRecognized);
        }
        let response = credential.response();
        let data = if known.is_some() {
            response
                .unchecked_into::<AuthenticatorAssertionResponse>()
                .authenticator_data()
        } else {
            response
                .unchecked_into::<AuthenticatorAttestationResponse>()
                .get_authenticator_data()
                .map_err(|_| DeviceError::Unsupported)?
        };
        // `Required` promises it already, but a password manager may answer.
        if is_user_verified(&bytes(&data)) {
            Ok(id)
        } else {
            Err(BiometricError::NotRecognized)
        }
    }
}

/// Asks for the passkey of an earlier check.
fn ask(window: &Window, id: &[u8], signal: &AbortSignal) -> Result<js_sys::Promise, JsValue> {
    let known = PublicKeyCredentialDescriptor::new(
        &Uint8Array::from(id),
        PublicKeyCredentialType::PublicKey,
    );
    // Not one on a phone nearby.
    known.set_transports(&Array::of1(&JsString::from("internal")));
    let key = PublicKeyCredentialRequestOptions::new(&challenge(window)?);
    key.set_allow_credentials(&Array::of1(&known));
    key.set_user_verification(UserVerificationRequirement::Required);
    let options = CredentialRequestOptions::new();
    options.set_public_key(&key);
    options.set_signal(signal);
    window.navigator().credentials().get_with_options(&options)
}

fn create(window: &Window, user: &[u8], signal: &AbortSignal) -> Result<js_sys::Promise, JsValue> {
    let host = window.location().hostname()?;
    let algorithms = Array::new();
    for algorithm in ALGORITHMS {
        algorithms.push(&PublicKeyCredentialParameters::new(
            algorithm,
            PublicKeyCredentialType::PublicKey,
        ));
    }
    let authenticator = AuthenticatorSelectionCriteria::new();
    authenticator.set_authenticator_attachment(AuthenticatorAttachment::Platform);
    authenticator.set_user_verification(UserVerificationRequirement::Required);
    // It is no login. Some browsers list it all the same.
    authenticator.set_resident_key("discouraged");
    let key = PublicKeyCredentialCreationOptions::new(
        &challenge(window)?,
        &algorithms,
        &PublicKeyCredentialRpEntity::new(&host),
        &PublicKeyCredentialUserEntity::new(&host, &host, &Uint8Array::from(user)),
    );
    key.set_authenticator_selection(&authenticator);
    let options = CredentialCreationOptions::new();
    options.set_public_key(&key);
    options.set_signal(signal);
    window
        .navigator()
        .credentials()
        .create_with_options(&options)
}

/// Nobody checks the signature, but WebAuthn wants one of 16 bytes or more.
fn challenge(window: &Window) -> Result<Object, JsValue> {
    random(window, 32).map(Into::into)
}

fn random(window: &Window, length: u32) -> Result<Uint8Array, JsValue> {
    let bytes = Uint8Array::new_with_length(length);
    window
        .crypto()?
        .get_random_values_with_array_buffer_view(&bytes)?;
    Ok(bytes)
}

/// The passkey this page made, by the ids in its storage.
struct Passkey {
    /// Null where the browser keeps nothing. Each check then makes a passkey.
    storage: Option<Storage>,
    kept: StoredPasskey,
}

impl Passkey {
    fn load(window: &Window) -> Self {
        let storage = window.local_storage().ok().flatten();
        let stored = storage
            .as_ref()
            .and_then(|storage| storage.get_item(STORED).ok().flatten())
            .and_then(|text| StoredPasskey::parse(&text));
        if let Some(kept) = stored {
            return Self { storage, kept };
        }
        // Accounts carry passkeys to the user's other devices, and one for the
        // same user of a site takes the place of theirs.
        let user = random(window, 16).map_or_else(|_| USER.to_vec(), |user| user.to_vec());
        let mut passkey = Self {
            storage,
            kept: StoredPasskey {
                user,
                ..StoredPasskey::default()
            },
        };
        if !passkey.store() {
            passkey.kept.user = USER.to_vec();
        }
        passkey
    }

    /// Whether the browser keeps it. It may be full, or its storage off.
    fn store(&self) -> bool {
        self.storage
            .as_ref()
            .is_some_and(|storage| storage.set_item(STORED, &self.kept.to_text()).is_ok())
    }
}

fn bytes(buffer: &ArrayBuffer) -> Vec<u8> {
    Uint8Array::new(buffer).to_vec()
}

fn read(error: &JsValue) -> BiometricError {
    let text = |key: &str| {
        Reflect::get(error, &key.into())
            .ok()
            .and_then(|text| text.as_string())
            .unwrap_or_default()
    };
    webauthn_error(&text("name"), text("message"))
}
