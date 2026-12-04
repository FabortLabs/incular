//! Build and serve a WebGPU gallery for an explicitly selected preview project.

use std::{ffi::OsStr, fs, io, path::Path};

use crate::{
    preview_manifest::PreviewManifestError,
    preview_project::PreviewProject,
    preview_source_scaffold::{PreviewSourcePreparation, PreviewSourceScaffoldError},
    preview_web_build::{
        PreviewCargoNetworkPolicy, PreviewLockPolicy, PreviewWebBuildError, PreviewWebBuildPlan,
    },
    preview_web_bundle::{PreviewWebBundle, PreviewWebBundleError, ProbedBindingGenerator},
    preview_web_server::PreviewWebServer,
};

const WEB_HOST: &str = r#"
mod generated_previews;

use incular::{
    config::{Brightness, Constraints, TextDirection},
    core::{Color, Size},
    runtime::Application,
    semantics::Role,
    widget_previews::{ide_theme::{IdeTheme, IdeThemeQueryParams}, PreviewGallery, search::PreviewSearch},
    widgets::{
        Builder, Center, ColoredBox, Column, ConstrainedBox, Directionality, EditableText, Expanded,
        GestureDetector, HitTestBehavior, LayoutBuilder, Row, ScrollController, Semantics,
        SingleChildScrollView, SizedBox, Text, TextFieldTapRegion, TextStyle, Widget,
    },
};
use wasm_bindgen::prelude::*;

#[wasm_bindgen]
extern "C" {
    #[wasm_bindgen(catch, js_namespace = window, js_name = open)]
    fn open_documentation_tab(url: &str, target: &str, features: &str) -> Result<JsValue, JsValue>;
}

#[wasm_bindgen(inline_js = "
    export function browserPreviewParam(key) {
        return new URLSearchParams(window.location.search).get(key);
    }
")]
extern "C" {
    #[wasm_bindgen(js_name = browserPreviewParam)]
    fn browser_preview_param(key: &str) -> Option<String>;
}

fn ide_theme() -> Option<IdeTheme> {
    let params = ["theme", "backgroundColor", "foregroundColor"].into_iter()
        .filter_map(|key| browser_preview_param(key).map(|value| (key.to_owned(), Some(value))))
        .collect::<std::collections::BTreeMap<_, _>>();
    (!params.is_empty()).then(|| IdeThemeQueryParams::new(params).to_theme())
}

fn apply_ide_surface(theme: IdeTheme, child: Widget) -> Widget {
    let mode = theme.brightness();
    let fallback = match mode {
        Brightness::Dark => Color::rgba(24, 26, 28, 255),
        Brightness::Light => Color::WHITE,
    };
    let background = theme.background_for(mode, fallback);
    let surface = Widget::from(ColoredBox::new(background, child));
    // Keep a translucent IDE color composited over a legible neutral base.
    let surface = if background.alpha == 255 { surface } else {
        ColoredBox::new(fallback, surface).into()
    };
    Widget::environment_scope(theme, surface)
}

#[wasm_bindgen(start)]
pub fn launch() {
    let theme = ide_theme();
    let app = Application::new(move |_| {
        let chrome_color = theme.filter(|theme| theme.brightness() == Brightness::Dark)
            .map(|_| Color::rgba(232, 234, 237, 255));
        let search = PreviewSearch::default();
        let editor = EditableText::new(search.editing_controller())
            .center_single_line_vertically(true)
            .placeholder("Search previews")
            .size(Size::new(0., 26.));
        let editor = if let Some(color) = chrome_color {
            editor.style(TextStyle::default().with_color(color))
                .cursor_color(color)
                .placeholder_color(Color::rgba(180, 182, 185, 255))
        } else {
            editor
        };
        let clear = Builder::new({
            let search = search.clone();
            move |_| {
                if search.query().is_empty() {
                    return SizedBox::shrink().into();
                }
                let (tap, action) = (search.clone(), search.clone());
                let label = Text::new("×");
                let label = if let Some(color) = chrome_color { label.color(color) } else { label };
                let target = GestureDetector::new(
                    SizedBox::new().width(40.).height(26.).child(Center::new(label)),
                ).behavior(HitTestBehavior::Opaque).on_tap(move || tap.clear());
                TextFieldTapRegion::new(
                    Semantics::new(target).role(Role::Button).label("Clear search")
                        .on_tap(move || action.clear()),
                ).into()
            }
        });
        let toolbar = SizedBox::new().height(32.).child(Row::new([
            Widget::from(Expanded::new(editor)),
            clear.into(),
        ]));
        let previews: Vec<_> = generated_previews::PREVIEWS.iter()
            .map(|entry| (entry, entry.gallery_entry()))
            .collect();
        let scroll = ScrollController::new();
        let viewport = Builder::new(move |_| {
            let matcher = search.matcher();
            let entries = previews.iter().enumerate().filter(|(_, (metadata, entry))| {
                matcher.matches(entry.preview.group(), metadata.name, metadata.source_uri, metadata.package)
            }).map(|(index, (_, entry))| (index as u64, entry.clone()));
            let gallery = PreviewGallery::new_keyed(entries, "https://github.com/FabortLabs/incular")
                .on_open_documentation(|url| {
                    let _ = open_documentation_tab(url, "_blank", "noopener,noreferrer");
                });
            let gallery = if let Some(color) = chrome_color {
                gallery.chrome_text_color(color)
            } else {
                gallery
            };
            let scroll = scroll.clone();
            LayoutBuilder::new(move |_, bounds| {
                // Preserve the gallery's viewport-width alignment while its
                // height can grow beyond the browser viewport.
                let width = bounds.max_width();
                let min_width = if width.is_finite() { width } else { bounds.min_width() };
                let content = ConstrainedBox::new(
                    Constraints::new(min_width, width, bounds.min_height(), f32::INFINITY),
                    gallery.clone(),
                );
                SingleChildScrollView::new(content).controller(scroll.clone()).into()
            }).into()
        });
        let root = Directionality::new(TextDirection::Ltr, Column::new([
            Widget::from(toolbar),
            Expanded::new(viewport).into(),
        ])).into();
        if let Some(theme) = theme { apply_ide_surface(theme, root) } else { root }
    }).expect("create the preview application");
    incular::run(app).expect("run the WebGPU preview application");
}
"#;

/// Inputs for the WebGPU host build.
pub struct PreviewWebHostOptions<'a> {
    /// Version of the preview SDK or tool that owns this scaffold.
    pub sdk_version: &'a str,
    /// Cargo template for a standalone cdylib using Incular with WebGPU.
    pub host_manifest: &'a str,
    /// Absolute Cargo cache directory for the generated host.
    pub target_dir: &'a Path,
    /// Cargo executable, preferably its absolute path.
    pub cargo: &'a OsStr,
    /// Binding generator executable matching the compiled lockfile.
    pub wasm_bindgen: &'a OsStr,
    /// Whether the generated host's lockfile can be reconciled.
    pub lock_policy: PreviewLockPolicy,
}

/// Failure to prepare the preview project's browser assets.
#[derive(Debug, thiserror::Error)]
pub enum PreviewWebHostError {
    /// Project source discovery or scaffold generation failed.
    #[error(transparent)]
    Scaffold(#[from] PreviewSourceScaffoldError),
    /// Writing the generated entrypoint failed.
    #[error("could not install the WebGPU preview entrypoint: {0}")]
    Entrypoint(#[from] PreviewManifestError),
    /// Cargo could not compile the selected previews.
    #[error(transparent)]
    Build(#[from] PreviewWebBuildError),
    /// WASM bindings or web assets could not be prepared.
    #[error(transparent)]
    Bundle(#[from] PreviewWebBundleError),
    /// The web assets could not be inspected.
    #[error("could not inspect preview web assets: {0}")]
    Assets(#[from] io::Error),
    /// The native filesystem watcher could not start.
    #[cfg(feature = "preview-watch")]
    #[error(transparent)]
    Watch(#[from] crate::preview_watcher::PreviewWatchError),
}

/// A packaged WebGPU gallery built from the selected Cargo project.
pub struct PreparedPreviewWebHost {
    bundle: PreviewWebBundle,
    preview_count: usize,
}

impl PreparedPreviewWebHost {
    /// Discovers previews, generates the WebGPU entrypoint and registry,
    /// builds the scaffold offline, and packages its browser assets. This is
    /// blocking and does not start a listener or open a browser.
    ///
    /// # Errors
    /// Returns the discovery, build, or packaging error before serving anything.
    pub fn prepare(
        project: &PreviewProject,
        options: &PreviewWebHostOptions<'_>,
    ) -> Result<Self, PreviewWebHostError> {
        Self::prepare_with_network_policy(project, options, PreviewCargoNetworkPolicy::Offline)
    }

    /// Prepares the preview using the chosen Cargo policy for its generated
    /// scaffold. Reading the source project's metadata always remains offline.
    ///
    /// # Errors
    /// Returns the discovery, build, or packaging error before serving anything.
    pub fn prepare_with_network_policy(
        project: &PreviewProject,
        options: &PreviewWebHostOptions<'_>,
        network_policy: PreviewCargoNetworkPolicy,
    ) -> Result<Self, PreviewWebHostError> {
        // A missing web tool cannot be fixed by generating or compiling a
        // scaffold. Probe once here, then compare with the isolated lock
        // that Cargo will actually use before compiling anything.
        let generator = ProbedBindingGenerator::probe(options.wasm_bindgen)?;
        let source =
            project.prepare_web_source_scaffold(options.sdk_version, options.host_manifest)?;
        Self::build_scaffold(project, options, source, &generator, network_policy)
    }

    fn build_scaffold(
        project: &PreviewProject,
        options: &PreviewWebHostOptions<'_>,
        source: PreviewSourcePreparation,
        generator: &ProbedBindingGenerator,
        network_policy: PreviewCargoNetworkPolicy,
    ) -> Result<Self, PreviewWebHostError> {
        let scaffold = project.scaffold_path();
        project
            .preview_manifest(options.sdk_version)
            .write_web_preview_entrypoint(WEB_HOST)?;
        let build = PreviewWebBuildPlan::resolve(
            &scaffold,
            options.target_dir,
            options.cargo,
            options.lock_policy,
            network_policy,
        )?;
        generator.validate_lock(build.lock_path())?;
        let host = build.compile()?;
        let project_web = project.root_manifest().with_file_name("web");
        // The scaffold may still contain a previous snapshot after the user
        // removes their custom web folder. Do not serve that stale entrypoint.
        let custom = match fs::symlink_metadata(project_web) {
            Ok(metadata) if metadata.is_dir() => Some(scaffold.join("web")),
            Ok(_) => {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidInput,
                    "preview web assets must be a real directory",
                )
                .into());
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound => None,
            Err(error) => return Err(error.into()),
        };
        let bundle = PreviewWebBundle::prepare_with_probed_generator(
            host.wasm_path(),
            host.lock_path(),
            custom.as_deref(),
            generator,
        )?;
        Ok(Self {
            bundle,
            preview_count: source.preview_count,
        })
    }

    /// The number of discovered factories in the gallery.
    #[must_use]
    pub fn preview_count(&self) -> usize {
        self.preview_count
    }

    /// The isolated public files for this build.
    #[must_use]
    pub fn bundle_path(&self) -> &Path {
        self.bundle.path()
    }

    /// Starts serving the completed gallery on IPv4 loopback.
    ///
    /// # Errors
    /// Returns any resource snapshot or listener setup failure.
    pub async fn serve(&self) -> io::Result<PreviewWebServer> {
        PreviewWebServer::start(self.bundle_path()).await
    }

    /// Starts a gallery that accepts rebuilds at the same loopback URL.
    /// Relative asset references remain tied to their original generation.
    pub async fn serve_reloadable(&self) -> io::Result<PreviewWebServer> {
        PreviewWebServer::start_reloadable(self.bundle_path()).await
    }

    /// Starts a replaceable gallery that updates open tabs on successful
    /// publication. The generated browser module does not change on disk.
    pub async fn serve_live_reloadable(&self) -> io::Result<PreviewWebServer> {
        PreviewWebServer::start_live_reloadable(self.bundle_path()).await
    }

    /// Publishes this prepared build to a previously started reloadable
    /// gallery. An unsuccessful replacement leaves that gallery unchanged.
    pub async fn publish_to(&self, server: &mut PreviewWebServer) -> io::Result<()> {
        server.replace_bundle(self.bundle_path()).await
    }

    /// Publishes only if the completed browser assets differ. Returns false
    /// for an unchanged watch rescan, so an open tab keeps its state.
    ///
    /// # Errors
    /// A fixed server or an invalid asset snapshot rejects the publication.
    #[cfg(feature = "preview-watch")]
    pub async fn publish_changed_to(&self, server: &mut PreviewWebServer) -> io::Result<bool> {
        server.replace_changed_bundle(self.bundle_path()).await
    }
}

/// Keeps Rust source discovery and its watch scope alive across WebGPU builds.
#[cfg(feature = "preview-watch")]
pub struct WatchedPreviewWebHost {
    project: PreviewProject,
    source: crate::preview_source_scaffold::PreviewSourceReloadHost,
    network_policy: PreviewCargoNetworkPolicy,
}

#[cfg(feature = "preview-watch")]
impl WatchedPreviewWebHost {
    /// Builds and packages the first gallery, retaining a source watch scope.
    ///
    /// # Errors
    /// Returns a tool, source, build, or packaging error before creating a server.
    pub fn prepare(
        project: PreviewProject,
        options: &PreviewWebHostOptions<'_>,
    ) -> Result<
        (
            Self,
            crate::preview_watcher::PreviewWatcher,
            PreparedPreviewWebHost,
        ),
        PreviewWebHostError,
    > {
        Self::prepare_with_network_policy(project, options, PreviewCargoNetworkPolicy::Offline)
    }

    /// Starts a watched preview with the chosen Cargo dependency policy.
    /// Automatic and manual rebuilds retain that same policy.
    ///
    /// # Errors
    /// Returns a tool, source, build, or packaging error before creating a server.
    pub fn prepare_with_network_policy(
        project: PreviewProject,
        options: &PreviewWebHostOptions<'_>,
        network_policy: PreviewCargoNetworkPolicy,
    ) -> Result<
        (
            Self,
            crate::preview_watcher::PreviewWatcher,
            PreparedPreviewWebHost,
        ),
        PreviewWebHostError,
    > {
        let generator = ProbedBindingGenerator::probe(options.wasm_bindgen)?;
        let (source, registry) =
            crate::preview_source_scaffold::PreviewSourceReloadHost::prepare_watched_web(
                project.clone(),
                options.sdk_version,
                options.host_manifest,
                options.target_dir,
            )?;
        // Subscribe before compiling so edits during a cold WebGPU build
        // arrive as invalidations once the first gallery starts serving.
        let watcher = crate::preview_watcher::PreviewWatcher::start(source.change_router()?)?;
        let gallery = PreparedPreviewWebHost::build_scaffold(
            &project,
            options,
            registry,
            &generator,
            network_policy,
        )?;
        Ok((
            Self {
                project,
                source,
                network_policy,
            },
            watcher,
            gallery,
        ))
    }

    /// Builds a complete replacement, optionally refreshing Cargo metadata.
    ///
    /// # Errors
    /// A failed rebuild cannot replace the bundle already served to the browser.
    pub fn rebuild(
        &mut self,
        options: &PreviewWebHostOptions<'_>,
        refresh_metadata: bool,
    ) -> Result<PreparedPreviewWebHost, PreviewWebHostError> {
        let generator = ProbedBindingGenerator::probe(options.wasm_bindgen)?;
        let registry = self.source.refresh_watched_web(refresh_metadata)?;
        PreparedPreviewWebHost::build_scaffold(
            &self.project,
            options,
            registry,
            &generator,
            self.network_policy,
        )
    }
}
