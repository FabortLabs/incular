use crate::{PackageFormat, Version, VersionError};
use base64::{Engine, engine::general_purpose::STANDARD as BASE64};
use ring::{
    digest,
    rand::SystemRandom,
    signature::{ED25519, Ed25519KeyPair, KeyPair, UnparsedPublicKey},
};
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, fmt};

/// Goes before the signed text, so that a signature by the same key on
/// anything else never passes for a feed.
const DOMAIN: &[u8] = b"incular update feed v1\n";
/// More signatures than any change of keys needs.
const MAX_SIGNATURES: usize = 8;

/// An app's releases, newest first.
///
/// On the web it is an envelope: the signed text and its signatures. Only
/// [`Feed::open`] reads one, so there is no feed whose signature nobody
/// checked.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Feed {
    /// `app.id`: one key may sign the feeds of several apps.
    pub app: String,
    /// When it was signed, in seconds since 1970, and later than the feed before
    /// it. Copies that have seen a later one refuse it, so that nobody can bring
    /// back a release that was withdrawn.
    pub signed_at: u64,
    pub releases: Vec<Release>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Release {
    pub version: String,
    pub build: u32,
    /// What is new, for the user.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub notes: String,
    /// By [`artifact_key`].
    pub files: BTreeMap<String, Artifact>,
}

impl Release {
    /// The version and build.
    ///
    /// # Errors
    ///
    /// When `version` is not one to three numbers.
    pub fn version(&self) -> Result<Version, VersionError> {
        Version::new(&self.version, self.build)
    }
}

/// A package to download.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Artifact {
    /// May be relative to the feed's address.
    pub url: String,
    pub size: u64,
    /// In lowercase hexadecimal.
    pub sha256: String,
}

/// Names a release's file for one kind of computer: `linux-x86_64-appimage`.
/// `arch` is as in `std::env::consts::ARCH`.
#[must_use]
pub fn artifact_key(arch: &str, format: PackageFormat) -> String {
    format!("{}-{arch}-{format}", format.os())
}

#[derive(Serialize, Deserialize)]
struct Envelope {
    /// The feed as JSON text: a signature covers bytes, which a parser and a
    /// writer in between would change.
    signed: String,
    signatures: Vec<String>,
}

/// Why a feed was refused, or a key could not be used.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum FeedError {
    #[error("this is not an update feed: {0}")]
    Format(#[from] serde_json::Error),
    #[error("none of the app's public keys signed this feed")]
    Signature,
    #[error("the feed is for {found}, not for {expected}")]
    OtherApp { expected: String, found: String },
    #[error("{0:?} is not an Ed25519 public key in base64")]
    PublicKey(String),
    #[error("this is not a private key from `cargo incular release keygen`")]
    PrivateKey,
}

impl Feed {
    /// Reads the feed of `app` after checking that one of `public_keys`
    /// signed it.
    ///
    /// # Errors
    ///
    /// When it is not signed, is for another app, or is no feed.
    pub fn open(bytes: &[u8], app: &str, public_keys: &[String]) -> Result<Self, FeedError> {
        let envelope: Envelope = serde_json::from_slice(bytes)?;
        let message = message(&envelope.signed);
        let mut signed = false;
        for key in public_keys {
            let bytes = BASE64
                .decode(key)
                .ok()
                .filter(|bytes| bytes.len() == 32)
                .ok_or_else(|| FeedError::PublicKey(key.clone()))?;
            let key = UnparsedPublicKey::new(&ED25519, bytes);
            signed |= envelope
                .signatures
                .iter()
                .take(MAX_SIGNATURES)
                .filter_map(|signature| BASE64.decode(signature).ok())
                .any(|signature| key.verify(&message, &signature).is_ok());
        }
        if !signed {
            return Err(FeedError::Signature);
        }
        let feed: Self = serde_json::from_str(&envelope.signed)?;
        if feed.app != app {
            return Err(FeedError::OtherApp {
                expected: app.to_owned(),
                found: feed.app,
            });
        }
        Ok(feed)
    }

    /// The file to publish, signed by each of `keys`.
    ///
    /// # Panics
    ///
    /// Never: a feed holds nothing that JSON cannot.
    #[must_use]
    pub fn sign(&self, keys: &[SigningKey]) -> String {
        let signed = serde_json::to_string(self).expect("a feed is valid JSON");
        let message = message(&signed);
        let signatures = keys
            .iter()
            .map(|key| BASE64.encode(key.pair.sign(&message)))
            .collect();
        let envelope = Envelope { signed, signatures };
        serde_json::to_string_pretty(&envelope).expect("an envelope is valid JSON")
    }
}

fn message(signed: &str) -> Vec<u8> {
    [DOMAIN, signed.as_bytes()].concat()
}

/// The private key that signs an app's feeds.
pub struct SigningKey {
    pair: Ed25519KeyPair,
}

impl SigningKey {
    /// A new key as text for a file that only its owner may read. Never
    /// publish it or commit it: whoever has it can update every copy of the
    /// app.
    ///
    /// # Panics
    ///
    /// When the system has no randomness to give.
    #[must_use]
    pub fn generate() -> String {
        let key = Ed25519KeyPair::generate_pkcs8(&SystemRandom::new())
            .expect("the system gives random numbers");
        BASE64.encode(key)
    }

    /// Reads the text from [`SigningKey::generate`].
    ///
    /// # Errors
    ///
    /// When it is anything else.
    pub fn parse(text: &str) -> Result<Self, FeedError> {
        let bytes = BASE64
            .decode(text.trim())
            .map_err(|_| FeedError::PrivateKey)?;
        let pair = Ed25519KeyPair::from_pkcs8(&bytes).map_err(|_| FeedError::PrivateKey)?;
        Ok(Self { pair })
    }

    /// For `public-keys` under `[updates]`.
    #[must_use]
    pub fn public_key(&self) -> String {
        BASE64.encode(self.pair.public_key())
    }
}

impl fmt::Debug for SigningKey {
    /// Leaves out the key.
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("SigningKey")
    }
}

/// The SHA-256 of bytes that come in parts.
pub struct Digest(digest::Context);

impl Digest {
    #[must_use]
    pub fn new() -> Self {
        Self(digest::Context::new(&digest::SHA256))
    }

    pub fn update(&mut self, bytes: &[u8]) {
        self.0.update(bytes);
    }

    /// As in [`Artifact::sha256`].
    #[must_use]
    pub fn finish(self) -> String {
        use fmt::Write;
        let mut text = String::with_capacity(64);
        for byte in self.0.finish().as_ref() {
            // Writing to a `String` can't fail.
            let _ = write!(text, "{byte:02x}");
        }
        text
    }
}

impl Default for Digest {
    fn default() -> Self {
        Self::new()
    }
}

impl fmt::Debug for Digest {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("Digest")
    }
}
