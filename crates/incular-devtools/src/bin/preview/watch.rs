//! Source invalidations for a WebGPU preview process.

#[cfg(feature = "preview-watch")]
use std::time::Duration;
use std::{error::Error, io};

use incular_devtools::{
    preview_project::PreviewProject,
    preview_web_build::PreviewCargoNetworkPolicy,
    preview_web_host::{PreparedPreviewWebHost, PreviewWebHostError, PreviewWebHostOptions},
};

#[cfg(feature = "preview-watch")]
use incular_devtools::{
    preview_changes::PreviewChange,
    preview_watcher::{PreviewWatchUpdate, PreviewWatcher},
    preview_web_host::WatchedPreviewWebHost,
};

pub(super) enum BuildSession {
    Manual(PreviewProject, PreviewCargoNetworkPolicy),
    #[cfg(feature = "preview-watch")]
    Watched(Box<WatchedPreviewWebHost>),
}

impl BuildSession {
    pub(super) fn prepare(
        project: PreviewProject,
        options: &PreviewWebHostOptions<'_>,
        watch: bool,
        network: PreviewCargoNetworkPolicy,
    ) -> Result<(Self, SourceWatch, PreparedPreviewWebHost), Box<dyn Error>> {
        if watch {
            #[cfg(feature = "preview-watch")]
            {
                let (session, watcher, gallery) =
                    WatchedPreviewWebHost::prepare_with_network_policy(project, options, network)?;
                return Ok((
                    Self::Watched(Box::new(session)),
                    SourceWatch {
                        watcher: Some(watcher),
                    },
                    gallery,
                ));
            }
            #[cfg(not(feature = "preview-watch"))]
            return Err(io::Error::new(
                io::ErrorKind::Unsupported,
                "--watch requires building incular-preview with the preview-watch feature",
            )
            .into());
        }
        let gallery =
            PreparedPreviewWebHost::prepare_with_network_policy(&project, options, network)?;
        Ok((
            Self::Manual(project, network),
            SourceWatch::default(),
            gallery,
        ))
    }

    pub(super) fn rebuild(
        &mut self,
        options: &PreviewWebHostOptions<'_>,
        _refresh_metadata: bool,
    ) -> Result<PreparedPreviewWebHost, PreviewWebHostError> {
        match self {
            Self::Manual(project, network) => {
                PreparedPreviewWebHost::prepare_with_network_policy(project, options, *network)
            }
            #[cfg(feature = "preview-watch")]
            Self::Watched(session) => session.rebuild(options, _refresh_metadata),
        }
    }
}

#[derive(Default)]
pub(super) struct SourceWatch {
    #[cfg(feature = "preview-watch")]
    watcher: Option<PreviewWatcher>,
}

impl SourceWatch {
    /// Debounce bursts such as editor atomic saves without ever postponing a
    /// rebuild indefinitely when an editor continuously writes files.
    pub(super) async fn next(&mut self) -> io::Result<bool> {
        #[cfg(feature = "preview-watch")]
        if let Some(watcher) = &mut self.watcher {
            fn check(update: Option<PreviewWatchUpdate>) -> io::Result<bool> {
                match update {
                    Some(PreviewWatchUpdate::Change(PreviewChange::Source(_))) => Ok(false),
                    Some(
                        PreviewWatchUpdate::Change(PreviewChange::Manifest(_))
                        | PreviewWatchUpdate::RescanRequired,
                    ) => Ok(true),
                    None => Err(io::Error::new(
                        io::ErrorKind::BrokenPipe,
                        "preview source watcher stopped",
                    )),
                }
            }

            let mut metadata = check(watcher.next_update().await.map_err(io::Error::other)?)?;
            let until = tokio::time::Instant::now() + Duration::from_millis(120);
            while tokio::time::Instant::now() < until {
                let Ok(event) = tokio::time::timeout_at(until, watcher.next_update()).await else {
                    break;
                };
                metadata |= check(event.map_err(io::Error::other)?)?;
            }
            return Ok(metadata);
        }
        std::future::pending().await
    }
}
