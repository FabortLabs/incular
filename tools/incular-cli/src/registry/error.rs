use std::{fmt, io, path::PathBuf, process::ExitStatus};
use thiserror::Error;

/// Why a registry command failed.
#[derive(Debug, Error)]
#[non_exhaustive]
pub enum RegistryError {
    #[error("{0:?} is not a registry: use an https:// URL or a directory")]
    Location(String),
    #[error("{0} is not encrypted; http:// is only for a registry on this computer")]
    Insecure(String),
    #[error("cannot reach the registry with --offline; use a directory with --registry")]
    Offline,
    #[error("{name:?} is not in the registry at {registry}; `cargo incular search` lists what is")]
    NoItem { name: String, registry: String },
    #[error("cannot print the result")]
    Print(#[source] io::Error),
    #[error("cannot print the result")]
    Format(#[from] fmt::Error),
    #[error("the registry at {0} has no icons")]
    NoIcons(String),
    #[error(
        "{name:?} is not an icon library in the registry at {registry}; `cargo incular icons` \
         lists them"
    )]
    NoIconSet { name: String, registry: String },
    #[error("{set} has no icon {icon:?}; {hint}")]
    NoIcon {
        icon: String,
        set: String,
        hint: String,
    },
    #[error("{0} is a whole library; name the icons to add, like {0}/{1}")]
    WholeIconSet(String, String),
    #[error("there is no registry at {0}")]
    NoRegistry(String),
    #[error("cannot download {url}")]
    Download {
        url: String,
        source: Box<ureq::Error>,
    },
    #[error("cannot understand {location}")]
    Decode {
        location: String,
        source: serde_json::Error,
    },
    #[error(
        "{location} has registry format {found}, which this version does not know; update it with \
         `cargo install incular-cli`"
    )]
    Schema { location: String, found: u32 },
    #[error("{location} is damaged: {problem}")]
    Damaged { location: String, problem: String },
    #[error(
        "{} is not from the registry; move it, or replace it with --overwrite",
        path.display()
    )]
    Untracked { path: PathBuf },
    #[error("{0:?} is not installed; `cargo incular add {0}` adds it")]
    NotInstalled(String),
    #[error("cannot work out where to declare `pub mod {module};` in {}", path.display())]
    Undeclarable { path: PathBuf, module: String },
    #[error("cannot read {}", path.display())]
    Read { path: PathBuf, source: io::Error },
    #[error("cannot write {}", path.display())]
    Write { path: PathBuf, source: io::Error },
    #[error("cannot understand {}", path.display())]
    ReadLock {
        path: PathBuf,
        source: toml::de::Error,
    },
    #[error("{} has version {found}; update `cargo incular` to use it", path.display())]
    LockVersion { path: PathBuf, found: u32 },
    #[error("cannot encode the lock file")]
    EncodeLock(#[source] toml::ser::Error),
    #[error(transparent)]
    Config(Box<dyn std::error::Error + Send + Sync>),
    #[error("cannot start `cargo add`")]
    StartCargo(#[source] io::Error),
    #[error("`cargo add` failed with {0}, so no component was added")]
    CargoAdd(ExitStatus),
}
