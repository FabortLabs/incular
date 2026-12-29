//! Reading a registry: `v1/index.json`, `v1/items/<name>.json` and the icons
//! in `v1/icons` under a URL or a directory.

use super::{
    RegistryError,
    icons::{self, Icon},
    lock,
};
use semver::VersionReq;
use serde::{Deserialize, de::DeserializeOwned};
use std::{
    collections::{BTreeMap, BTreeSet},
    fmt, fs, io,
    path::{Path, PathBuf},
    time::Duration,
};
use ureq::Agent;

/// The registry format this version reads.
const SCHEMA: u32 = 1;
const TIMEOUT: Duration = Duration::from_secs(30);

/// Where a registry is.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Location {
    /// Without a slash at the end.
    Url(String),
    Directory(PathBuf),
}

impl Location {
    /// A URL, or a directory relative to `base`.
    pub fn parse(text: &str, base: &Path) -> Result<Self, RegistryError> {
        let url = || Self::Url(text.trim_end_matches('/').to_owned());
        match text.split_once("://") {
            None if text.is_empty() => Err(RegistryError::Location(text.to_owned())),
            None => Ok(Self::Directory(base.join(text))),
            Some(("https", host)) if !host.is_empty() => Ok(url()),
            Some(("http", rest)) if is_this_computer(rest) => Ok(url()),
            Some(("http", _)) => Err(RegistryError::Insecure(text.to_owned())),
            Some(_) => Err(RegistryError::Location(text.to_owned())),
        }
    }
}

/// Whether the authority at the start of `rest` is a loopback address.
fn is_this_computer(rest: &str) -> bool {
    let authority = rest.split(['/', '?', '#']).next().unwrap_or_default();
    let host = match authority.strip_prefix('[') {
        Some(ipv6) => ipv6.split(']').next().unwrap_or_default(),
        None => authority.split(':').next().unwrap_or_default(),
    };
    // `localhost@example.com` is a user name at another host.
    !authority.contains('@') && ["localhost", "127.0.0.1", "::1"].contains(&host)
}

impl fmt::Display for Location {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Url(url) => formatter.write_str(url),
            Self::Directory(path) => path.display().fmt(formatter),
        }
    }
}

/// Everything in a registry, without the sources.
#[derive(Debug, Deserialize)]
pub struct Index {
    schema: u32,
    pub items: Vec<Summary>,
}

#[derive(Debug, Deserialize)]
pub struct Summary {
    pub name: String,
    pub title: String,
    pub description: String,
    #[serde(default)]
    kind: String,
}

impl Summary {
    /// Whether this is shared code that components bring in when needed.
    #[must_use]
    pub fn is_foundation(&self) -> bool {
        self.kind == "foundation"
    }
}

/// One item, checked: its names and paths are safe to use, and its files are
/// what the registry says they are.
#[derive(Debug, Deserialize)]
pub struct Item {
    schema: u32,
    pub name: String,
    pub description: String,
    /// The Incular versions it is written for.
    pub incular: String,
    #[serde(default)]
    pub requires: Vec<String>,
    /// Version requirements by crate.
    #[serde(default)]
    pub dependencies: BTreeMap<String, String>,
    pub files: Vec<File>,
    pub usage: Option<String>,
    /// For icons, their names.
    #[serde(skip)]
    pub icons: BTreeSet<String>,
    /// For icons, the source of each by its constant.
    #[serde(skip)]
    pub constants: BTreeMap<String, String>,
    /// For icons, what their licence asks.
    #[serde(skip)]
    pub conditions: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct File {
    /// Relative to the component directory, with `/`.
    pub path: String,
    pub sha256: String,
    pub content: String,
}

impl Item {
    /// The item for icons, which `drawn_by` shows. The registry has no such
    /// file: `file` is made here.
    #[must_use]
    pub fn of_icons(
        name: String,
        description: String,
        drawn_by: &str,
        file: File,
        icons: BTreeSet<String>,
        constants: BTreeMap<String, String>,
        conditions: Option<String>,
    ) -> Self {
        Self {
            schema: SCHEMA,
            name,
            description,
            // Their component says which versions it works with.
            incular: "*".to_owned(),
            requires: vec![drawn_by.to_owned()],
            dependencies: BTreeMap::new(),
            files: vec![file],
            usage: None,
            icons,
            constants,
            conditions,
        }
    }

    fn check(&self, name: &str) -> Result<(), String> {
        if self.name != name {
            return Err(format!("it holds {:?} instead of {name:?}", self.name));
        }
        if let Some(required) = self.requires.iter().find(|name| !is_item_name(name)) {
            return Err(format!("it requires {required:?}, which is not a name"));
        }
        if VersionReq::parse(&self.incular).is_err() {
            return Err(format!("{:?} is not a version of incular", self.incular));
        }
        for (name, version) in &self.dependencies {
            if !is_crate(name) || VersionReq::parse(version).is_err() {
                return Err(format!("{name:?} {version:?} is not a crate"));
            }
        }
        for file in &self.files {
            if !is_component_path(&file.path) {
                return Err(format!("{:?} is not a path for a component", file.path));
            }
            if lock::digest(&file.content) != file.sha256 {
                return Err(format!("{} does not match its digest", file.path));
            }
        }
        Ok(())
    }
}

/// `button`, or `magicui/marquee` for an item in a group.
fn is_item_name(name: &str) -> bool {
    let mut parts = name.split('/');
    parts.by_ref().take(2).all(is_name) && parts.next().is_none()
}

/// Whether `name` is a Rust module name, which is safe in paths and URLs.
fn is_name(name: &str) -> bool {
    name.starts_with(|c: char| c.is_ascii_lowercase())
        && name
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
}

/// A crate name, which cannot be mistaken for an option of `cargo add`.
fn is_crate(name: &str) -> bool {
    name.starts_with(|c: char| c.is_ascii_alphabetic())
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
}

/// `button.rs` or `chart/axis.rs`: Rust files inside the component
/// directory, but not a `mod.rs`: those are the app's.
fn is_component_path(path: &str) -> bool {
    path.strip_suffix(".rs")
        .is_some_and(|path| path.split('/').all(|part| is_name(part) && part != "mod"))
}

/// Reads one registry.
pub struct Registry {
    location: Location,
    agent: Agent,
}

impl Registry {
    #[must_use]
    pub fn new(location: Location) -> Self {
        let encrypted = matches!(&location, Location::Url(url) if url.starts_with("https://"));
        let config = Agent::config_builder()
            .timeout_global(Some(TIMEOUT))
            // Not even through a redirect.
            .https_only(encrypted)
            .user_agent(concat!("cargo-incular/", env!("CARGO_PKG_VERSION")))
            .tls_config(
                ureq::tls::TlsConfig::builder()
                    // The certificates this computer trusts, a company's too.
                    .root_certs(ureq::tls::RootCerts::PlatformVerifier)
                    .build(),
            )
            .build();
        Self {
            location,
            agent: config.into(),
        }
    }

    #[must_use]
    pub const fn is_remote(&self) -> bool {
        matches!(self.location, Location::Url(_))
    }

    pub fn index(&self) -> Result<Index, RegistryError> {
        let path = "v1/index.json";
        let index: Index = self
            .read(path)?
            .ok_or_else(|| RegistryError::NoRegistry(self.location.to_string()))?;
        self.check_schema(path, index.schema)?;
        Ok(index)
    }

    pub fn item(&self, name: &str) -> Result<Item, RegistryError> {
        let missing = || RegistryError::NoItem {
            name: name.to_owned(),
            registry: self.location.to_string(),
        };
        if !is_item_name(name) {
            return Err(missing());
        }
        let path = format!("v1/items/{name}.json");
        let item: Item = self.read(&path)?.ok_or_else(missing)?;
        self.check_schema(&path, item.schema)?;
        item.check(name).map_err(|problem| RegistryError::Damaged {
            location: self.describe(&path),
            problem,
        })?;
        Ok(item)
    }

    /// The icon libraries.
    pub fn icon_sets(&self) -> Result<icons::Index, RegistryError> {
        let path = "v1/icons/index.json";
        let index: icons::Index = self.read(path)?.ok_or_else(|| self.no_icons())?;
        self.check_schema(path, index.schema)?;
        Ok(index)
    }

    /// The names of every library's icons.
    pub fn icon_names(&self) -> Result<icons::Names, RegistryError> {
        let path = "v1/icons/names.json";
        let names: icons::Names = self.read(path)?.ok_or_else(|| self.no_icons())?;
        self.check_schema(path, names.schema)?;
        Ok(names)
    }

    /// One icon library.
    pub fn icon_set(&self, name: &str) -> Result<icons::Set, RegistryError> {
        let missing = || RegistryError::NoIconSet {
            name: name.to_owned(),
            registry: self.location.to_string(),
        };
        if !icons::is_name(name) {
            return Err(missing());
        }
        let path = format!("v1/icons/{name}/index.json");
        let set: icons::Set = self.read(&path)?.ok_or_else(missing)?;
        self.check_schema(&path, set.schema)?;
        Ok(set)
    }

    /// The drawings of those of `icons` that `set` has, by the names in
    /// `icons`.
    pub fn icon_drawings(
        &self,
        set: &icons::Set,
        icons: &BTreeSet<String>,
    ) -> Result<BTreeMap<String, Icon>, RegistryError> {
        let mut pieces: BTreeMap<usize, Vec<&String>> = BTreeMap::new();
        for icon in icons.iter().filter(|icon| icons::is_name(icon)) {
            if let Some(piece) = set.piece(set.drawing_of(icon)) {
                pieces.entry(piece).or_default().push(icon);
            }
        }
        let mut drawings = BTreeMap::new();
        for (piece, icons) in pieces {
            let path = format!("v1/icons/{}/{piece}.json", set.summary.name);
            let found: BTreeMap<String, Icon> =
                self.read(&path)?.ok_or_else(|| RegistryError::Damaged {
                    location: self.describe(&path),
                    problem: "it is missing".to_owned(),
                })?;
            for icon in icons {
                // Two names can be for one drawing.
                let name = set.drawing_of(icon);
                if let Some(drawing) = found.get(name).cloned() {
                    drawings.insert(icon.clone(), drawing);
                }
            }
        }
        Ok(drawings)
    }

    fn no_icons(&self) -> RegistryError {
        RegistryError::NoIcons(self.location.to_string())
    }

    fn check_schema(&self, path: &str, found: u32) -> Result<(), RegistryError> {
        if found == SCHEMA {
            return Ok(());
        }
        Err(RegistryError::Schema {
            location: self.describe(path),
            found,
        })
    }

    fn describe(&self, path: &str) -> String {
        format!("{}/{path}", self.location)
    }

    /// `None` when the registry has no such file.
    fn read<T: DeserializeOwned>(&self, path: &str) -> Result<Option<T>, RegistryError> {
        let text = match &self.location {
            Location::Url(_) => self.download(self.describe(path))?,
            Location::Directory(directory) => {
                let path = directory.join(path);
                match fs::read_to_string(&path) {
                    Ok(text) => Some(text),
                    Err(error) if error.kind() == io::ErrorKind::NotFound => None,
                    Err(source) => return Err(RegistryError::Read { path, source }),
                }
            }
        };
        text.map(|text| serde_json::from_str(&text))
            .transpose()
            .map_err(|source| RegistryError::Decode {
                location: self.describe(path),
                source,
            })
    }

    fn download(&self, url: String) -> Result<Option<String>, RegistryError> {
        let body = self
            .agent
            .get(&url)
            .call()
            .and_then(|mut response| response.body_mut().read_to_string());
        match body {
            Ok(text) => Ok(Some(text)),
            Err(ureq::Error::StatusCode(404)) => Ok(None),
            Err(source) => Err(RegistryError::Download {
                url,
                source: Box::new(source),
            }),
        }
    }
}
