//! `cargo incular release`: the key that signs an app's updates, and the feed
//! that installed copies read. `incular-updater` is the other end.

use crate::{
    cli::AppSelection,
    config::{AppConfig, FILE_NAME},
    package::release_label,
    process,
    project::Project,
};
use anyhow::{Context, Result, bail};
use clap::{Args, Subcommand};
use incular_package::{
    Artifact, Digest, Feed, PackageFormat, Release, SigningKey, Version, artifact_key,
};
use std::{
    collections::BTreeMap,
    fs::File,
    io::{Read, Write},
    path::{Path, PathBuf},
    process::Command,
    time::{SystemTime, UNIX_EPOCH},
};

/// Holds the private key, or the path of its file.
pub const KEY_VARIABLE: &str = "INCULAR_UPDATE_KEY";
/// How many releases a feed keeps: enough to go back from any but the oldest.
const KEPT_RELEASES: usize = 10;

#[derive(Debug, Args)]
pub struct ReleaseArgs {
    #[command(subcommand)]
    pub command: ReleaseCommand,
}

#[derive(Debug, Subcommand)]
pub enum ReleaseCommand {
    /// Make the key that signs the app's updates, and print the public half for
    /// Incular.toml. Do this once per app or company.
    Keygen {
        /// The new file for the private key.
        #[arg(short, long, value_name = "FILE", default_value = "incular-update.key")]
        output: PathBuf,
    },
    /// Write the signed feed that offers packages to installed copies, for you to
    /// upload after the packages. The key comes from INCULAR_UPDATE_KEY: its
    /// text, or its file's path.
    Sign(Box<SignArgs>),
}

#[derive(Debug, Args)]
pub struct SignArgs {
    /// Packages of this version: .msix, .AppImage and .app.tar.gz files, as
    /// `cargo incular package` names them.
    #[arg(required_unless_present = "withdraw", value_name = "FILE")]
    pub files: Vec<PathBuf>,
    /// The feed as it is now, to keep its earlier releases and the files of this
    /// one for other systems.
    #[arg(long, value_name = "FILE")]
    pub feed: Option<PathBuf>,
    /// Take a version out of the feed, such as 1.2.0, so that nobody gets it any
    /// more. Copies that have it keep it until a later one is out.
    #[arg(long, value_name = "VERSION", requires = "feed")]
    pub withdraw: Vec<String>,
    /// Where the packages will be, such as `https://example.com/downloads`
    /// [default: beside the feed].
    #[arg(long, value_name = "URL")]
    pub url_base: Option<String>,
    /// What is new, for the app to show.
    #[arg(long, value_name = "TEXT")]
    pub notes: Option<String>,
    /// What is new, from a file.
    #[arg(long, value_name = "FILE", conflicts_with = "notes")]
    pub notes_file: Option<PathBuf>,
    /// The feed to write.
    #[arg(short, long, value_name = "FILE", default_value = "updates.json")]
    pub output: PathBuf,
    #[command(flatten)]
    pub which: AppSelection,
}

pub fn run(args: &ReleaseArgs) -> Result<()> {
    match &args.command {
        ReleaseCommand::Keygen { output } => keygen(output),
        ReleaseCommand::Sign(args) => sign(args),
    }
}

fn keygen(path: &Path) -> Result<()> {
    check_kept_from_git(path)?;
    let text = SigningKey::generate();
    let key = SigningKey::parse(&text)?;
    let mut options = File::options();
    // Never replaces a key: without it, installed copies take no more updates.
    options.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    options
        .open(path)
        .and_then(|mut file| writeln!(file, "{text}"))
        .with_context(|| format!("cannot create {}", path.display()))?;
    println!(
        "Wrote the private key to {0}. Keep it out of Git and keep a copy: whoever has it can\n\
         update every installed copy of the app, and without it nobody can.\n\n\
         Add to {FILE_NAME}:\n\n\
         [updates]\n\
         url = \"https://example.com/updates.json\"\n\
         public-keys = [\"{1}\"]\n\n\
         `cargo incular release sign` signs with {KEY_VARIABLE}={0}.",
        path.display(),
        key.public_key()
    );
    Ok(())
}

/// Refuses a place from which the next `git add` takes the key along.
fn check_kept_from_git(path: &Path) -> Result<()> {
    let path = std::path::absolute(path)
        .with_context(|| format!("{} is no place for a file", path.display()))?;
    let (Some(dir), Some(name)) = (path.parent(), path.file_name()) else {
        bail!("{} is not a file", path.display());
    };
    let ignored = Command::new("git")
        .args(["check-ignore", "--quiet", "--"])
        .arg(name)
        .current_dir(dir)
        .output();
    // 1 says that Git would take the file. All else, that there is no work tree
    // here, or no Git.
    if ignored.is_ok_and(|output| output.status.code() == Some(1)) {
        bail!(
            "Git would take the private key along: add {} to .gitignore first, or name a place \
             outside the repository with --output",
            name.display()
        );
    }
    Ok(())
}

fn sign(args: &SignArgs) -> Result<()> {
    let project = Project::find(&args.which.selection())?;
    let config = &project.config;
    let keys = signing_keys(&std::env::var(KEY_VARIABLE).unwrap_or_default())?;
    let earlier = args
        .feed
        .as_ref()
        .map(|path| std::fs::read(path).with_context(|| format!("cannot read {}", path.display())))
        .transpose()?;
    let notes = match &args.notes_file {
        Some(path) => Some(
            std::fs::read_to_string(path)
                .with_context(|| format!("cannot read {}", path.display()))?,
        ),
        None => args.notes.clone(),
    };
    let changes = Changes {
        files: &args.files,
        url_base: args.url_base.as_deref(),
        notes,
        withdraw: &args.withdraw,
    };
    let feed = feed(config, &changes, earlier.as_deref(), &keys)?;
    process::write_if_changed(&args.output, feed)?;
    println!("{}", args.output.display());
    Ok(())
}

/// The keys in `text`: each a private key or a file with one, and commas
/// between them. A change of keys needs two for a while.
pub fn signing_keys(text: &str) -> Result<Vec<SigningKey>> {
    let keys = text.split(',').map(str::trim).filter(|key| !key.is_empty());
    let keys = keys
        .map(|key| {
            SigningKey::parse(key).or_else(|_| {
                // The message must not repeat what may be a key.
                let text = std::fs::read_to_string(key).with_context(|| {
                    format!("{KEY_VARIABLE} is neither a private key nor a file that can be read")
                })?;
                SigningKey::parse(&text).with_context(|| format!("in the file of {KEY_VARIABLE}"))
            })
        })
        .collect::<Result<Vec<_>>>()?;
    if keys.is_empty() {
        bail!(
            "set {KEY_VARIABLE} to the private key or its file; `cargo incular release keygen` \
             makes one"
        );
    }
    Ok(keys)
}

/// What a new feed has that the earlier one has not.
#[derive(Clone, Debug, Default)]
pub struct Changes<'a> {
    /// The packages of the app's version.
    pub files: &'a [PathBuf],
    pub url_base: Option<&'a str>,
    pub notes: Option<String>,
    /// Versions to take out.
    pub withdraw: &'a [String],
}

/// The signed feed with `changes` to what `earlier` has.
pub fn feed(
    config: &AppConfig,
    changes: &Changes<'_>,
    earlier: Option<&[u8]>,
    keys: &[SigningKey],
) -> Result<String> {
    let trusted = config.updates.as_ref().with_context(|| {
        format!("{FILE_NAME} has no [updates]; `cargo incular release keygen` prints it")
    })?;
    if !keys
        .iter()
        .any(|key| trusted.public_keys.contains(&key.public_key()))
    {
        bail!(
            "updates.public-keys in {FILE_NAME} has none of the keys in {KEY_VARIABLE}, so the \
             app would refuse the feed"
        );
    }
    if let Some(base) = changes.url_base
        && !base.starts_with("https://")
    {
        bail!("--url-base: {base:?} is not an https:// address, which the app insists on");
    }
    let mut feed = match earlier {
        Some(bytes) => Feed::open(bytes, &config.id, &trusted.public_keys)
            .context("cannot use the feed of --feed")?,
        None => Feed {
            app: config.id.clone(),
            ..Feed::default()
        },
    };
    for version in changes.withdraw {
        withdraw(&mut feed, version)?;
    }
    if !changes.files.is_empty() {
        add_release(&mut feed, config, changes)?;
    }
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .context("the clock of this computer is wrong")?;
    // Later than the feed before, whatever the clock says.
    feed.signed_at = now.as_secs().max(feed.signed_at + 1);
    Ok(feed.sign(keys) + "\n")
}

/// Takes `version` out: all its builds, or one as in `1.2.0+6`.
fn withdraw(feed: &mut Feed, version: &str) -> Result<()> {
    let wanted: Version = version.parse()?;
    let is_wanted = |release: &Release| {
        release.version().is_ok_and(|found| {
            found == wanted || (!version.contains('+') && found.number() == wanted.number())
        })
    };
    let before = feed.releases.len();
    feed.releases.retain(|release| !is_wanted(release));
    if feed.releases.len() == before {
        bail!("--withdraw: the feed has no version {version}");
    }
    Ok(())
}

fn add_release(feed: &mut Feed, config: &AppConfig, changes: &Changes<'_>) -> Result<()> {
    let mut release = Release {
        version: config.version.clone(),
        build: config.build,
        ..Release::default()
    };
    let version = release.version()?;
    let is_this = |other: &Release| other.version().is_ok_and(|other| other == version);
    if let Some(index) = feed.releases.iter().position(is_this) {
        release = feed.releases.remove(index);
    }
    if let Some(notes) = &changes.notes {
        release.notes = notes.trim().to_owned();
    }
    release
        .files
        .extend(artifacts(config, changes.files, changes.url_base)?);
    feed.releases.push(release);
    feed.releases
        .sort_by_key(|release| std::cmp::Reverse(release.version().unwrap_or_default()));
    feed.releases.truncate(KEPT_RELEASES);
    Ok(())
}

fn artifacts(
    config: &AppConfig,
    files: &[PathBuf],
    url_base: Option<&str>,
) -> Result<BTreeMap<String, Artifact>> {
    let mut artifacts = BTreeMap::new();
    for path in files {
        let name = path
            .file_name()
            .and_then(|name| name.to_str())
            .with_context(|| format!("{} is not a file", path.display()))?;
        let key = key_of(name, &release_label(config))?;
        let (size, sha256) =
            digest(path).with_context(|| format!("cannot read {}", path.display()))?;
        let name = url_segment(name);
        let url = match url_base {
            Some(base) => format!("{}/{name}", base.trim_end_matches('/')),
            None => name,
        };
        let artifact = Artifact { url, size, sha256 };
        if artifacts.insert(key.clone(), artifact).is_some() {
            bail!("two of the files are for {key}");
        }
    }
    Ok(artifacts)
}

/// The feed's key for a package named `App-1.2.0-x86_64.AppImage`. `release` is
/// its middle part, so that a package from before a change of `app.build` is not
/// signed as the new one.
fn key_of(name: &str, release: &str) -> Result<String> {
    let formats = [
        (".msix", PackageFormat::Msix),
        (".app.tar.gz", PackageFormat::App),
        (".AppImage", PackageFormat::AppImage),
    ];
    let Some((stem, format)) = formats
        .into_iter()
        .find_map(|(extension, format)| Some((name.strip_suffix(extension)?, format)))
    else {
        if name.ends_with(".dmg") {
            bail!("{name}: the app updates from the .app.tar.gz beside the disk image");
        }
        if name.ends_with(".flatpak") {
            bail!("{name}: Flatpak updates its apps itself, from the remote you publish to");
        }
        bail!("{name} is not an .msix, .AppImage or .app.tar.gz package");
    };
    let arch = stem
        .rsplit_once('-')
        .filter(|(rest, _)| rest.ends_with(&format!("-{release}")))
        .map(|(_, arch)| arch);
    let Some(arch) = arch else {
        bail!(
            "{name} is not named like App-{release}-{}, as `cargo incular package` names the \
             packages of the version and build that {FILE_NAME} has",
            std::env::consts::ARCH
        );
    };
    Ok(artifact_key(arch, format))
}

/// `name` as part of an address.
fn url_segment(name: &str) -> String {
    use std::fmt::Write as _;
    let mut segment = String::with_capacity(name.len());
    for byte in name.bytes() {
        if byte.is_ascii_alphanumeric() || b"-._~".contains(&byte) {
            segment.push(char::from(byte));
        } else {
            // Writing to a `String` can't fail.
            let _ = write!(segment, "%{byte:02X}");
        }
    }
    segment
}

fn digest(path: &Path) -> std::io::Result<(u64, String)> {
    let mut file = File::open(path)?;
    let mut digest = Digest::new();
    let mut buffer = vec![0; 1 << 16];
    let mut size = 0;
    loop {
        let read = file.read(&mut buffer)?;
        if read == 0 {
            return Ok((size, digest.finish()));
        }
        size += read as u64;
        digest.update(&buffer[..read]);
    }
}
