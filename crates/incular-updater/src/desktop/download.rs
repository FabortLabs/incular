//! Bytes from the web. Nothing here trusts them: the feed is checked by its
//! signature and a package by the size and digest that the feed gives it.

use crate::UpdateError;
use incular_package::{Artifact, Digest};
use rustls::crypto::{CryptoProvider, ring};
use std::{
    fs::File,
    io::{Read, Write},
    path::Path,
    sync::Arc,
    time::Duration,
};
use ureq::{
    Agent, Body,
    tls::{RootCerts, TlsConfig},
};
use url::{Host, Url};

/// Far more than the notes of many releases need.
const MAX_FEED: u64 = 4 << 20;
/// A server that takes longer to answer is down.
const ANSWER: Duration = Duration::from_secs(30);
/// The slowest connection worth waiting for, in bytes per second.
const SLOWEST: u64 = 8 << 10;

/// An address that updates may come from: `https`, or `http` from this
/// computer, for tests.
pub fn address(text: &str) -> Result<Url, UpdateError> {
    Url::parse(text)
        .ok()
        .filter(|url| url.scheme() == "https" || is_local(url))
        .ok_or_else(|| UpdateError::Refused(format!("{text:?} is not an https address")))
}

/// Whether `url` is `http` from this computer.
fn is_local(url: &Url) -> bool {
    let loopback = match url.host() {
        Some(Host::Domain(name)) => name == "localhost",
        Some(Host::Ipv4(address)) => address.is_loopback(),
        Some(Host::Ipv6(address)) => address.is_loopback(),
        None => false,
    };
    url.scheme() == "http" && loopback
}

/// The cryptography of `https`, by the library that checks the feed.
#[allow(
    deprecated,
    reason = "a later rustls misses post-quantum keys in it, but updates are signed, not secret"
)]
fn cryptography() -> Arc<CryptoProvider> {
    Arc::new(ring::default_provider())
}

/// Asks for what is at `url`, which takes the slowest connection longer the
/// larger its `size` is.
fn get(url: &Url, size: u64) -> Result<Body, UpdateError> {
    let config = Agent::config_builder()
        // Holds for redirects too.
        .https_only(!is_local(url))
        .timeout_resolve(Some(ANSWER))
        .timeout_connect(Some(ANSWER))
        .timeout_recv_response(Some(ANSWER))
        .timeout_recv_body(Some(ANSWER + Duration::from_secs(size / SLOWEST)))
        .user_agent("incular-updater")
        // Digests are of the files as they are, and `.tar.gz` stays one.
        .accept_encoding("identity")
        .tls_config(
            TlsConfig::builder()
                .unversioned_rustls_crypto_provider(cryptography())
                // The certificates this computer trusts, a company's too.
                .root_certs(RootCerts::PlatformVerifier)
                .build(),
        )
        .build();
    let response = Agent::from(config).get(url.as_str()).call();
    Ok(response.map_err(|error| failed(url, &error))?.into_body())
}

pub fn feed(url: &Url) -> Result<Vec<u8>, UpdateError> {
    let mut bytes = Vec::new();
    get(url, MAX_FEED)?
        .into_reader()
        .take(MAX_FEED + 1)
        .read_to_end(&mut bytes)
        .map_err(|error| failed(url, &error))?;
    if bytes.len() as u64 > MAX_FEED {
        return Err(UpdateError::Refused("the feed is too large".into()));
    }
    Ok(bytes)
}

/// Downloads the package to `file` and checks it. `progress` gets the bytes
/// so far and says whether to go on. The file is good only after `Ok`.
pub fn package(
    url: &Url,
    artifact: &Artifact,
    file: &Path,
    mut progress: impl FnMut(u64) -> bool,
) -> Result<(), UpdateError> {
    let mut body = get(url, artifact.size)?.into_reader();
    let mut output = File::create(file).map_err(super::install_error)?;
    let mut digest = Digest::new();
    let mut buffer = vec![0; 128 << 10];
    let mut downloaded = 0;
    loop {
        if !progress(downloaded) {
            return Err(incular_platform::device::DeviceError::Stopped.into());
        }
        let read = body
            .read(&mut buffer)
            .map_err(|error| failed(url, &error))?;
        if read == 0 {
            break;
        }
        downloaded += read as u64;
        if downloaded > artifact.size {
            return Err(UpdateError::Refused(
                "the package is larger than the feed says".into(),
            ));
        }
        digest.update(&buffer[..read]);
        output
            .write_all(&buffer[..read])
            .map_err(super::install_error)?;
    }
    if downloaded < artifact.size {
        return Err(UpdateError::Download(format!(
            "{url} ended after {downloaded} of {} bytes",
            artifact.size
        )));
    }
    if digest.finish() != artifact.sha256 {
        return Err(UpdateError::Refused(
            "the package is not the one that the feed names".into(),
        ));
    }
    output.sync_all().map_err(super::install_error)
}

fn failed(url: &Url, error: &dyn std::fmt::Display) -> UpdateError {
    UpdateError::Download(format!("{url}: {error}"))
}
