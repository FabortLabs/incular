//! What `cargo incular` and an installed app agree on: the file a package
//! carries ([`PackageInfo`]) and the signed list of releases that updates it
//! ([`Feed`]).
//!
//! The tool writes both and `incular-updater` reads them. An app has no use
//! for this crate itself.

mod feed;
mod info;
mod version;

pub use feed::{Artifact, Digest, Feed, FeedError, Release, SigningKey, artifact_key};
pub use info::{PackageFormat, PackageInfo, UpdateSource};
pub use version::{Version, VersionError};
