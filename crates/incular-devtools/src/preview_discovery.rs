//! Static discovery for explicitly marked widget factories in Cargo libraries.

use std::{
    collections::{BTreeSet, HashSet},
    fs, io,
    path::{Component, Path, PathBuf},
};

use syn::{
    Attribute, Block, Expr, ExprLit, Ident, Item, Lit, LitStr, Meta, Token, Visibility,
    parse::{Parse, ParseStream},
};

use crate::preview_codegen::{DiscoveredPreview, PreviewNamespace, valid_identifier};

/// An incomplete or invalid source tree must not replace the live registry.
#[derive(Debug, thiserror::Error)]
pub enum PreviewDiscoveryError {
    /// A source file could not be opened.
    #[error("could not read preview source {path}: {source}")]
    Read {
        /// Source path.
        path: PathBuf,
        /// Filesystem error.
        #[source]
        source: io::Error,
    },
    /// The library or a marked factory did not parse.
    #[error("could not parse preview source {path}: {source}")]
    Syntax {
        /// Source path.
        path: PathBuf,
        /// Rust parser's diagnostic.
        #[source]
        source: syn::Error,
    },
    /// The source escapes its package or references a module already on its ancestor path.
    #[error("preview source is outside its package or cyclic: {0}")]
    InvalidSource(PathBuf),
    /// A declaration has both possible conventional source files.
    #[error("ambiguous preview module source: {0}")]
    AmbiguousModule(PathBuf),
    /// The crate name cannot be expressed by the preview registry.
    #[error("invalid preview library name {0:?}")]
    InvalidLibrary(String),
    /// A file path could not be represented as a source URL.
    #[error("invalid preview source URL for {0}")]
    InvalidSourceUrl(PathBuf),
}

/// Scans a Cargo library without invoking Cargo or evaluating user code.
///
/// Supply the Cargo package name, Rust library target (also the generated
/// host dependency name), package directory, and absolute or package-relative
/// library entry path. Only explicit `incular::widget_preview!` invocations
/// reachable through public modules are discovered, including unconditional
/// literal paths inside the package. Conditional compilation and reexports
/// require compiler-backed discovery; this scanner does not guess their results.
pub fn discover_library_previews(
    package: &str,
    library: &str,
    package_root: &Path,
    entry: &Path,
) -> Result<Vec<DiscoveredPreview>, PreviewDiscoveryError> {
    discover_library_previews_tracking(package, library, package_root, entry, &mut BTreeSet::new())
}

pub(crate) fn discover_library_previews_tracking(
    package: &str,
    library: &str,
    package_root: &Path,
    entry: &Path,
    sources: &mut BTreeSet<PathBuf>,
) -> Result<Vec<DiscoveredPreview>, PreviewDiscoveryError> {
    if !valid_identifier(library) {
        return Err(PreviewDiscoveryError::InvalidLibrary(library.into()));
    }
    let root = canonical(package_root)?;
    let entry = root.join(entry);
    let directory = entry.parent().unwrap_or(&root).to_path_buf();
    let mut scanner = Scanner {
        package,
        root,
        active: HashSet::new(),
        sources,
        previews: Vec::new(),
    };
    scanner.file(&entry, &directory, library)?;
    Ok(scanner.previews)
}

fn read_error(path: &Path, source: io::Error) -> PreviewDiscoveryError {
    PreviewDiscoveryError::Read {
        path: path.into(),
        source,
    }
}

fn syntax_error(path: &Path, source: syn::Error) -> PreviewDiscoveryError {
    PreviewDiscoveryError::Syntax {
        path: path.into(),
        source,
    }
}

fn canonical(path: &Path) -> Result<PathBuf, PreviewDiscoveryError> {
    path.canonicalize()
        .map_err(|source| read_error(path, source))
}

fn conditional(attrs: &[Attribute]) -> bool {
    attrs
        .iter()
        .any(|a| a.path().is_ident("cfg") || a.path().is_ident("cfg_attr"))
}

fn explicit_module_path(attrs: &[Attribute]) -> syn::Result<Option<PathBuf>> {
    let Some(attr) = attrs.iter().find(|attr| attr.path().is_ident("path")) else {
        return Ok(None);
    };
    if let Meta::NameValue(meta) = &attr.meta
        && let Expr::Lit(ExprLit {
            lit: Lit::Str(literal),
            ..
        }) = &meta.value
    {
        Ok(Some(PathBuf::from(literal.value())))
    } else {
        Err(syn::Error::new_spanned(
            attr,
            "module path must be a string literal",
        ))
    }
}

struct Factory {
    title: Option<LitStr>,
    name: Ident,
}

impl Parse for Factory {
    fn parse(input: ParseStream<'_>) -> syn::Result<Self> {
        let title = if input.peek(LitStr) {
            let literal = input.parse()?;
            input.parse::<Token![;]>()?;
            Some(literal)
        } else {
            None
        };
        input.parse::<Token![pub]>()?;
        input.parse::<Token![fn]>()?;
        let name = input.parse()?;
        let args;
        syn::parenthesized!(args in input);
        if !args.is_empty() {
            return Err(args.error("widget preview factories do not take arguments"));
        }
        input.parse::<Block>()?;
        Ok(Self { title, name })
    }
}

struct Scanner<'a> {
    package: &'a str,
    root: PathBuf,
    active: HashSet<PathBuf>,
    sources: &'a mut BTreeSet<PathBuf>,
    previews: Vec<DiscoveredPreview>,
}

impl Scanner<'_> {
    fn file(
        &mut self,
        spelling: &Path,
        directory: &Path,
        namespace: &str,
    ) -> Result<(), PreviewDiscoveryError> {
        let path = match spelling.canonicalize() {
            Ok(path) => path,
            Err(error) => {
                if error.kind() == io::ErrorKind::NotFound {
                    self.track_missing(spelling);
                }
                return Err(read_error(spelling, error));
            }
        };
        if !path.starts_with(&self.root) || !self.active.insert(path.clone()) {
            return Err(PreviewDiscoveryError::InvalidSource(path));
        }
        self.sources.insert(path.clone());
        let text = fs::read_to_string(&path).map_err(|source| read_error(&path, source))?;
        let file = syn::parse_file(&text).map_err(|source| syntax_error(&path, source))?;
        if !conditional(&file.attrs) {
            // Explicit paths written directly in a file start at that file's
            // parent, even when its conventional child modules live below it.
            let file_dir = spelling.parent().unwrap_or(&self.root).to_path_buf();
            self.items(&file.items, &path, directory, &file_dir, namespace)?;
        }
        self.active.remove(&path);
        Ok(())
    }

    // A newly declared file may arrive after its parent or the declaration.
    // Check its existing ancestor before allowing the watcher to wait for it.
    fn track_missing(&mut self, spelling: &Path) {
        for parent in spelling.ancestors().skip(1) {
            if let Ok(base) = parent.canonicalize() {
                let relative = spelling.strip_prefix(parent).expect("source ancestor");
                if base.starts_with(&self.root)
                    && relative
                        .components()
                        .all(|part| matches!(part, Component::Normal(_)))
                {
                    self.sources.insert(base.join(relative));
                }
                break;
            }
        }
    }

    fn items(
        &mut self,
        items: &[Item],
        path: &Path,
        directory: &Path,
        explicit_base: &Path,
        namespace: &str,
    ) -> Result<(), PreviewDiscoveryError> {
        for item in items {
            match item {
                Item::Macro(marked)
                    if !conditional(&marked.attrs) && {
                        let mut parts = marked.mac.path.segments.iter();
                        parts.next().is_some_and(|part| {
                            part.ident == "incular" && part.arguments.is_empty()
                        }) && parts.next().is_some_and(|part| {
                            part.ident == "widget_preview" && part.arguments.is_empty()
                        }) && parts.next().is_none()
                    } =>
                {
                    let factory = marked
                        .mac
                        .parse_body::<Factory>()
                        .map_err(|error| syntax_error(path, error))?;
                    let function = factory.name.to_string();
                    if !valid_identifier(&function) {
                        return Err(syntax_error(
                            path,
                            syn::Error::new(factory.name.span(), "invalid registry identifier"),
                        ));
                    }
                    let start = factory.name.span().start();
                    let source_uri = url::Url::from_file_path(path)
                        .map_err(|()| PreviewDiscoveryError::InvalidSourceUrl(path.into()))?;
                    self.previews.push(DiscoveredPreview {
                        package: Some(self.package.into()),
                        library: PreviewNamespace::Package(namespace.into()),
                        function,
                        source_uri: source_uri.into(),
                        line: u32::try_from(start.line).unwrap_or(u32::MAX),
                        column: u32::try_from(start.column.saturating_add(1)).unwrap_or(u32::MAX),
                        name: factory.title.map(|literal| literal.value()),
                    });
                }
                Item::Mod(module)
                    if matches!(module.vis, Visibility::Public(_))
                        && !conditional(&module.attrs) =>
                {
                    let name = module.ident.to_string();
                    if !valid_identifier(&name) {
                        continue;
                    }
                    let namespace = format!("{namespace}::{name}");
                    let explicit = explicit_module_path(&module.attrs)
                        .map_err(|error| syntax_error(path, error))?;
                    let nested_dir = directory.join(&name);
                    if let Some((_, items)) = &module.content {
                        // Inside inline modules, paths are relative to the
                        // module directory, not directly to the source file.
                        let nested_dir = explicit.map_or(nested_dir, |dir| explicit_base.join(dir));
                        self.items(items, path, &nested_dir, &nested_dir, &namespace)?;
                        continue;
                    }
                    if let Some(explicit) = explicit {
                        let selected = explicit_base.join(explicit);
                        // Like mod.rs, a file chosen by #[path] resolves
                        // conventional children beside itself.
                        let child_dir = selected.parent().unwrap_or(explicit_base);
                        self.file(&selected, child_dir, &namespace)?;
                        continue;
                    }
                    let flat = directory.join(format!("{name}.rs"));
                    let nested = nested_dir.join("mod.rs");
                    let exists =
                        |path: &Path| path.try_exists().map_err(|source| read_error(path, source));
                    let selected = match (exists(&flat)?, exists(&nested)?) {
                        (true, true) => return Err(PreviewDiscoveryError::AmbiguousModule(flat)),
                        (_, true) => &nested,
                        (true, false) => &flat,
                        (false, false) => {
                            self.track_missing(&nested);
                            &flat
                        }
                    };
                    self.file(selected, &nested_dir, &namespace)?;
                }
                _ => {}
            }
        }
        Ok(())
    }
}
