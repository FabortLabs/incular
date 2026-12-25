//! `cargo incular add`, `search`, `icons`, `view`, `diff` and `update`: copying
//! components from a registry into the app, where they are the app's code.
//!
//! A registry is a set of static files (see [`source`]). What it copies is
//! recorded in a lock file beside the components, so a later `update`
//! replaces only the files nobody has changed.

mod error;
pub mod icons;
pub mod lock;
pub mod modules;
pub mod plan;
pub mod source;

pub use error::RegistryError;

use crate::{
    cli::{AddArgs, DiffArgs, IconsArgs, RegistryArgs, SearchArgs, UpdateArgs, ViewArgs},
    config::{FILE_NAME, RawConfig, RegistryConfig},
    process,
    project::Project,
};
use lock::Lock;
use plan::{Change, Plan};
use semver::{Version, VersionReq};
use similar::TextDiff;
use source::{Item, Location, Registry};
use std::{
    collections::{BTreeMap, BTreeSet},
    env,
    fmt::Write as _,
    fs,
    io::{self, Write as _},
    path::{Path, PathBuf},
};

type Result<T> = std::result::Result<T, RegistryError>;

/// The registry the Incular project publishes.
pub const DEFAULT_URL: &str = "https://raw.githubusercontent.com/FabortLabs/incular-registry/dist";

/// The app's components: where they are, and what was installed.
struct Components {
    dir: PathBuf,
    lock: Lock,
}

impl Components {
    fn open(project: &Project) -> Result<Self> {
        let dir = match &project.config.registry.dir {
            Some(dir) => project.dir.join(dir),
            None => project
                .main_source()
                .parent()
                .unwrap_or(&project.dir)
                .join("ui"),
        };
        let lock = Lock::load(&dir)?;
        Ok(Self { dir, lock })
    }

    /// `names`, or everything installed when there are none.
    fn installed(&self, names: &[String]) -> Result<Vec<String>> {
        if names.is_empty() {
            return Ok(self.lock.components.keys().cloned().collect());
        }
        match names
            .iter()
            .find(|name| !self.lock.components.contains_key(*name))
        {
            Some(name) => Err(RegistryError::NotInstalled(name.clone())),
            None => Ok(names.to_vec()),
        }
    }
}

/// The registry an app uses: `--registry` (or `INCULAR_REGISTRY`), else its
/// `Incular.toml`'s, else [`DEFAULT_URL`].
fn registry(args: &RegistryArgs, config: &RegistryConfig, app: &Path) -> Result<Registry> {
    let location = match (&args.registry, &config.url) {
        (Some(chosen), _) => Location::parse(chosen, Path::new(""))?,
        (None, Some(configured)) => Location::parse(configured, app)?,
        (None, None) => Location::parse(DEFAULT_URL, app)?,
    };
    Ok(Registry::new(location))
}

/// [`registry`] for `project`, unless its flags rule out the network.
fn app_registry(args: &RegistryArgs, project: &Project) -> Result<Registry> {
    let registry = registry(args, &project.config.registry, &project.dir)?;
    if registry.is_remote() && project.is_offline() {
        return Err(RegistryError::Offline);
    }
    Ok(registry)
}

/// The registry for commands that need no app: the one in the nearest
/// `Incular.toml`, when there is one.
fn nearest_registry(args: &RegistryArgs) -> Result<Registry> {
    let current = env::current_dir().map_err(|source| RegistryError::Read {
        path: PathBuf::from("."),
        source,
    })?;
    let app = current
        .ancestors()
        .find(|dir| dir.join(FILE_NAME).is_file())
        .unwrap_or(&current);
    let config = RawConfig::load(app)
        .map_err(|error| RegistryError::Config(error.into()))?
        .unwrap_or_default();
    registry(args, &config.registry(), app)
}

/// `cargo incular search`.
pub fn search(args: &SearchArgs) -> Result<()> {
    let index = nearest_registry(&args.registry)?.index()?;
    let words: Vec<String> = args.words.iter().map(|word| word.to_lowercase()).collect();
    let found: Vec<_> = index
        .items
        .iter()
        .filter(|item| args.all || !item.is_foundation())
        .filter(|item| {
            let text = format!("{} {} {}", item.name, item.title, item.description).to_lowercase();
            words.iter().all(|word| text.contains(word))
        })
        .collect();
    if found.is_empty() {
        return print("Nothing in the registry matches.\n");
    }
    let mut out = String::new();
    let width = found.iter().map(|item| item.name.len()).max().unwrap_or(0);
    for item in found {
        writeln!(out, "{:width$}  {}", item.name, item.description)?;
    }
    print(&out)
}

/// `cargo incular icons`.
pub fn icons(args: &IconsArgs) -> Result<()> {
    let registry = nearest_registry(&args.registry)?;
    let index = registry.icon_sets()?;
    if let Some(from) = &args.from
        && index.sets.iter().all(|set| set.name != *from)
    {
        // For its error.
        registry.icon_set(from)?;
    }
    if args.words.is_empty() && args.from.is_none() {
        return print(&libraries(&index)?);
    }
    // How many of a library's icons to show among those of others.
    const SHOWN: usize = 6;
    let shown = if args.from.is_some() {
        usize::MAX
    } else {
        SHOWN
    };
    let words: Vec<String> = args.words.iter().map(|word| word.to_lowercase()).collect();
    let names = registry.icon_names()?;
    let mut out = String::new();
    for set in &index.sets {
        if args.from.as_ref().is_some_and(|from| *from != set.name) {
            continue;
        }
        let mut icons: Vec<&String> = names
            .sets
            .get(&set.name)
            .into_iter()
            .flatten()
            .filter(|icon| words.iter().all(|word| icon.contains(word)))
            .collect();
        if icons.is_empty() {
            continue;
        }
        // `house` before `house-plug` before `warehouse`.
        let first = words.first().map_or("", String::as_str);
        icons.sort_by_key(|icon| (!icon.starts_with(first), icon.len()));
        if !out.is_empty() {
            out.push('\n');
        }
        writeln!(out, "{} ({})", set.title, set.license.name)?;
        for icon in icons.iter().take(shown) {
            writeln!(out, "  {}{}/{icon}", icons::PREFIX, set.name)?;
        }
        if icons.len() > shown {
            let more = icons.len() - shown;
            writeln!(out, "  and {more} more with --from {}", set.name)?;
        }
    }
    if out.is_empty() {
        out.push_str("No icon's name matches.\n");
    }
    print(&out)
}

/// The icon libraries under their makers, in the registry's order.
fn libraries(index: &icons::Index) -> Result<String> {
    let mut makers: Vec<&str> = Vec::new();
    for set in &index.sets {
        if !makers.contains(&set.maker.as_str()) {
            makers.push(&set.maker);
        }
    }
    let longest = |text: fn(&icons::Summary) -> &str| {
        index
            .sets
            .iter()
            .map(|set| text(set).len())
            .max()
            .unwrap_or(0)
    };
    let (names, licences) = (longest(|set| &set.name), longest(|set| &set.license.name));
    let mut out = String::new();
    for maker in makers {
        writeln!(out, "{maker}")?;
        for set in index.sets.iter().filter(|set| set.maker == maker) {
            writeln!(
                out,
                "  {:names$}  {:>6} icons  {:licences$}  {}",
                set.name, set.count, set.license.name, set.title
            )?;
        }
    }
    writeln!(
        out,
        "\nAdd one like `cargo incular add icons/lucide/house`."
    )?;
    Ok(out)
}

/// `cargo incular view`.
pub fn view(args: &ViewArgs) -> Result<()> {
    let registry = nearest_registry(&args.registry)?;
    let item = fetch(&registry, &Lock::default(), &args.item)?;
    let mut out = String::new();
    writeln!(out, "// {}: {}", item.name, item.description)?;
    writeln!(out, "// Works with incular {}", item.incular)?;
    if !item.requires.is_empty() {
        writeln!(out, "// Also adds: {}", item.requires.join(", "))?;
    }
    for (name, version) in &item.dependencies {
        writeln!(out, "// Needs the crate {name} {version}")?;
    }
    if let Some(usage) = &item.usage {
        writeln!(out, "\n// ---- Example ----\n\n{}", usage.trim_end())?;
    }
    for file in &item.files {
        writeln!(
            out,
            "\n// ---- {} ----\n\n{}",
            file.path,
            file.content.trim_end()
        )?;
    }
    print(&out)
}

/// Prints a listing, or as much of it as is read: `| head` stops early.
fn print(text: &str) -> Result<()> {
    let mut out = io::stdout().lock();
    match out.write_all(text.as_bytes()).and_then(|()| out.flush()) {
        Err(error) if error.kind() != io::ErrorKind::BrokenPipe => Err(RegistryError::Print(error)),
        _ => Ok(()),
    }
}

/// `cargo incular add`.
pub fn add(project: &Project, args: &AddArgs) -> Result<()> {
    let components = Components::open(project)?;
    let registry = app_registry(&args.registry, project)?;
    for name in &args.items {
        if let Some(icons::Name { set, icon: None }) = icons::Name::parse(name) {
            let example = registry.icon_set(set)?.icons.into_iter().next();
            return Err(RegistryError::WholeIconSet(
                name.clone(),
                example.unwrap_or_default(),
            ));
        }
    }
    install(project, components, &registry, &args.items, args.overwrite)
}

/// `cargo incular update`.
pub fn update(project: &Project, args: &UpdateArgs) -> Result<()> {
    let components = Components::open(project)?;
    let names = components.installed(&args.items)?;
    if names.is_empty() {
        println!("No components to update; `cargo incular add` adds some.");
        return Ok(());
    }
    let registry = app_registry(&args.registry, project)?;
    install(project, components, &registry, &names, args.overwrite)
}

/// `cargo incular diff`: what taking the registry's version would change.
pub fn diff(project: &Project, args: &DiffArgs) -> Result<()> {
    let components = Components::open(project)?;
    let registry = app_registry(&args.registry, project)?;
    let mut same = true;
    for name in components.installed(&args.items)? {
        for file in fetch(&registry, &components.lock, &name)?.files {
            let path = components.dir.join(&file.path);
            let yours = read_if_present(&path)?
                .unwrap_or_default()
                .replace("\r\n", "\n");
            if yours == file.content {
                continue;
            }
            same = false;
            let shown = process::portable(path.strip_prefix(&project.dir).unwrap_or(&path));
            let diff = TextDiff::from_lines(&yours, &file.content);
            print!(
                "{}",
                diff.unified_diff()
                    .header(&format!("{shown} (yours)"), &format!("{shown} (registry)"))
            );
        }
    }
    if same {
        println!("Your components are the same as the registry's.");
    }
    Ok(())
}

/// Installs `names` and everything they require. All that can be checked is
/// checked before the first write.
fn install(
    project: &Project,
    components: Components,
    registry: &Registry,
    names: &[String],
    overwrite: bool,
) -> Result<()> {
    let Components { dir, mut lock } = components;
    let items = resolve(registry, &lock, names)?;
    let mut plans = Vec::new();
    for item in items.values() {
        for file in &item.files {
            let path = dir.join(&file.path);
            let plan = Plan {
                change: plan::decide(
                    read_if_present(&path)?.as_deref(),
                    lock.digest(&item.name, &file.path),
                    file,
                    overwrite,
                ),
                item,
                file,
                path,
            };
            if plan.change == Change::Untracked {
                return Err(RegistryError::Untracked { path: plan.path });
            }
            plans.push(plan);
        }
    }
    let module_edits = declare(project, &dir, &items)?;

    warn_about_version(project, items.values());
    add_crates(project, items.values())?;
    let mut appended = false;
    for plan in &plans {
        let shown = process::portable(plan.path.strip_prefix(&project.dir).unwrap_or(&plan.path));
        // Icons can be added even to a file that is no longer as it was.
        let missing = if matches!(plan.change, Change::Keep | Change::Yours) {
            missing_constants(plan, names)?
        } else {
            Vec::new()
        };
        match plan.change {
            Change::Add => println!("     Added {shown}"),
            Change::Keep | Change::Yours if !missing.is_empty() => {
                println!(
                    "     Added {} to {shown}, which you changed",
                    missing.join(", ")
                );
            }
            Change::Update => println!("   Updated {shown}"),
            Change::Keep => println!(
                "      Kept {shown}: you changed it, and so did the registry; compare with \
                 `cargo incular diff {}`",
                plan.item.name
            ),
            Change::Same | Change::Yours => {}
            Change::Untracked => continue,
        }
        if matches!(plan.change, Change::Add | Change::Update) {
            write(&plan.path, &plan.file.content)?;
        } else if !missing.is_empty() {
            let text = read_if_present(&plan.path)?.unwrap_or_default();
            write(&plan.path, &with_constants(&text, plan.item, &missing))?;
            appended = true;
        }
        if plan.change.records() {
            lock.record(&plan.item.name, &plan.file.path, &plan.file.sha256);
        }
    }
    for item in items.values() {
        lock.record_icons(&item.name, &item.icons);
    }
    for (path, text) in &module_edits.files {
        write(path, text)?;
    }
    lock.save(&dir)?;
    if !appended
        && plans
            .iter()
            .all(|plan| matches!(plan.change, Change::Same | Change::Yours))
    {
        println!("Already up to date.");
    }
    for plan in plans.iter().filter(|plan| plan.change == Change::Add) {
        if let Some(conditions) = &plan.item.conditions {
            println!("\n{conditions}");
        }
    }
    if let Some(module) = module_edits.undeclared {
        println!(
            "\nThe components are in {}. Add `mod {module};` where your app should have them.",
            dir.display()
        );
    }
    Ok(())
}

/// The icons in `names` that a changed file does not have. It may lack others
/// because you took them out.
fn missing_constants(plan: &Plan<'_>, names: &[String]) -> Result<Vec<String>> {
    let named: BTreeSet<String> = names
        .iter()
        .filter_map(|name| icons::Name::parse(name))
        .filter(|name| plan.item.name.strip_prefix(icons::PREFIX) == Some(name.set))
        .filter_map(|name| name.icon.map(icons::constant))
        .collect();
    if named.is_empty() {
        return Ok(Vec::new());
    }
    let text = read_if_present(&plan.path)?.unwrap_or_default();
    Ok(named
        .into_iter()
        .filter(|name| !text.contains(&format!("const {name}:")))
        .collect())
}

/// `text` with the constants of `item` that are `missing` at its end.
fn with_constants(text: &str, item: &Item, missing: &[String]) -> String {
    let newline = if text.contains("\r\n") { "\r\n" } else { "\n" };
    let mut text = text.trim_end().to_owned() + newline;
    for source in missing.iter().filter_map(|name| item.constants.get(name)) {
        text.push_str(newline);
        text.push_str(&source.replace('\n', newline));
    }
    text
}

/// The item called `name`. A library's icons are those that are installed,
/// and the one that `name` may add.
fn fetch(registry: &Registry, lock: &Lock, name: &str) -> Result<Item> {
    let Some(icons::Name { set, icon }) = icons::Name::parse(name) else {
        return registry.item(name);
    };
    let mut icons = lock.icons(&format!("{}{set}", icons::PREFIX));
    icons.extend(icon.map(str::to_owned));
    icons::item(registry, set, &icons)
}

/// `names` and what they require, by name.
fn resolve(registry: &Registry, lock: &Lock, names: &[String]) -> Result<BTreeMap<String, Item>> {
    let mut items = BTreeMap::new();
    let mut pending = Vec::new();
    // All the icons of a library are one item.
    let mut icons: BTreeMap<&str, BTreeSet<String>> = BTreeMap::new();
    for name in names {
        match icons::Name::parse(name) {
            Some(icons::Name { set, icon }) => {
                let icons = icons
                    .entry(set)
                    .or_insert_with(|| lock.icons(&format!("{}{set}", icons::PREFIX)));
                icons.extend(icon.map(str::to_owned));
            }
            None => pending.push(name.clone()),
        }
    }
    for (set, icons) in icons {
        let item = icons::item(registry, set, &icons)?;
        pending.extend(item.requires.iter().cloned());
        items.insert(item.name.clone(), item);
    }
    while let Some(name) = pending.pop() {
        if items.contains_key(&name) {
            continue;
        }
        let item = registry.item(&name)?;
        pending.extend(item.requires.iter().cloned());
        items.insert(name, item);
    }
    Ok(items)
}

/// The edits that make the components part of the program.
struct ModuleEdits {
    /// New text by path; only files that change.
    files: Vec<(PathBuf, String)>,
    /// The module to declare by hand, when that could not be worked out.
    undeclared: Option<String>,
}

fn declare(project: &Project, dir: &Path, items: &BTreeMap<String, Item>) -> Result<ModuleEdits> {
    // The modules each directory needs: `chart` in `ui`, and `axis` in
    // `ui/chart`.
    let mut modules: BTreeMap<PathBuf, BTreeSet<&str>> = BTreeMap::new();
    for file in items.values().flat_map(|item| &item.files) {
        let mut parent = dir.to_owned();
        for module in file.path.trim_end_matches(".rs").split('/') {
            modules.entry(parent.clone()).or_default().insert(module);
            parent.push(module);
        }
    }
    let mut files = Vec::new();
    for (parent, names) in modules {
        // `ui.rs` beside `ui/` is the other way to write `ui/mod.rs`.
        let nested = parent.join("mod.rs");
        let beside = parent.with_extension("rs");
        let path = if !nested.is_file() && beside.is_file() {
            beside
        } else {
            nested
        };
        let before = read_if_present(&path)?;
        let new = if parent == dir { modules::NEW_FILE } else { "" };
        let mut text = before.clone().unwrap_or_else(|| new.to_owned());
        for name in names {
            if !modules::declares(&text, name) {
                text = modules::insert(&text, "pub mod", name).ok_or_else(|| {
                    RegistryError::Undeclarable {
                        path: path.clone(),
                        module: name.to_owned(),
                    }
                })?;
            }
        }
        if before.as_deref() != Some(text.as_str()) {
            files.push((path, text));
        }
    }

    let main = project.main_source();
    let module = dir
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default();
    let source = read_if_present(main)?.unwrap_or_default();
    let mut undeclared = None;
    if !modules::declares(&source, &module) {
        match modules::insert(&source, "mod", &module).filter(|_| dir.parent() == main.parent()) {
            Some(text) => files.push((main.to_owned(), text)),
            None => undeclared = Some(module),
        }
    }
    Ok(ModuleEdits { files, undeclared })
}

fn warn_about_version<'a>(project: &Project, items: impl Iterator<Item = &'a Item>) {
    let Some(version) = project
        .dependency_version("incular")
        .and_then(|version| Version::parse(version).ok())
    else {
        return;
    };
    let needed: BTreeSet<String> = items
        .filter(|item| {
            VersionReq::parse(&item.incular).is_ok_and(|needed| !needed.matches(&version))
        })
        .map(|item| item.incular.clone())
        .collect();
    if !needed.is_empty() {
        let needed: Vec<String> = needed.into_iter().collect();
        eprintln!(
            "warning: these components are written for incular {}, and the app uses {version}; \
             they may not compile",
            needed.join(" and ")
        );
    }
}

/// Adds the crates the items use and the app does not depend on yet.
fn add_crates<'a>(project: &Project, items: impl Iterator<Item = &'a Item>) -> Result<()> {
    let crates: BTreeSet<String> = items
        .flat_map(|item| &item.dependencies)
        .filter(|(name, _)| !project.depends_on(name))
        .map(|(name, version)| format!("{name}@{version}"))
        .collect();
    if crates.is_empty() {
        return Ok(());
    }
    let status = project
        .cargo_add()
        .args(&crates)
        .status()
        .map_err(RegistryError::StartCargo)?;
    if status.success() {
        Ok(())
    } else {
        Err(RegistryError::CargoAdd(status))
    }
}

/// A file's text, or `None` when there is no file.
fn read_if_present(path: &Path) -> Result<Option<String>> {
    match fs::read_to_string(path) {
        Ok(text) => Ok(Some(text)),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(source) => Err(RegistryError::Read {
            path: path.to_owned(),
            source,
        }),
    }
}

fn write(path: &Path, text: &str) -> Result<()> {
    let written = path
        .parent()
        .map_or(Ok(()), fs::create_dir_all)
        .and_then(|()| fs::write(path, text));
    written.map_err(|source| RegistryError::Write {
        path: path.to_owned(),
        source,
    })
}
