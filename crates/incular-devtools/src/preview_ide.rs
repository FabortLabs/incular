//! Readiness and request ordering for an already-connected preview IDE service.

use std::{
    future::Future,
    path::Path,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

use futures_util::{
    FutureExt, StreamExt,
    future::{BoxFuture, WeakShared},
    stream::BoxStream,
};

/// Capabilities registered together by a preview analysis service.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PreviewIdeCapability {
    /// Workspace-wide preview lookup.
    WorkspacePreviews,
    /// Preview lookup for a single document.
    DocumentPreviews,
    /// Waiting for the current workspace analysis to complete.
    AnalysisComplete,
}

impl PreviewIdeCapability {
    const REQUIRED: [Self; 3] = [
        Self::WorkspacePreviews,
        Self::DocumentPreviews,
        Self::AnalysisComplete,
    ];
}

/// Result of requesting preview analysis events on the remote connection.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PreviewStreamStatus {
    /// The connection requested the stream for the first time.
    Subscribed,
    /// The connection already requested the stream.
    AlreadySubscribed,
}

/// Relevant events emitted by the connected preview analysis service.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PreviewIdeEvent {
    /// The service has finished registering all preview capabilities.
    Initialized,
    /// Another analysis event, not a signal that discovery has finished.
    Other,
}

/// A connected IDE transport. Implementations use the same connection for
/// capability discovery, events, and requests.
pub trait PreviewIdeTransport: Send + Sync + 'static {
    /// The preview list returned by the analyzer.
    type Previews;
    /// Transport or analyzer request failure.
    type Error: std::error::Error + Send + Sync + 'static;

    /// Attaches a local listener before asking the remote service to stream
    /// events. Dropping the stream must detach this local listener.
    fn events(&self) -> BoxStream<'static, Result<PreviewIdeEvent, Self::Error>>;
    /// Requests remote event delivery. AlreadySubscribed is not an error.
    fn subscribe(&self) -> impl Future<Output = Result<PreviewStreamStatus, Self::Error>> + Send;
    /// Queries registered capabilities for the preview analysis service.
    fn capabilities(
        &self,
    ) -> impl Future<Output = Result<Vec<PreviewIdeCapability>, Self::Error>> + Send;
    /// Gets previews for the workspace, or for just the requested document.
    fn previews(
        &self,
        document: Option<&Path>,
    ) -> impl Future<Output = Result<Self::Previews, Self::Error>> + Send;
    /// Requests the analyzer's analysis completion barrier.
    fn analysis_complete(&self) -> impl Future<Output = Result<(), Self::Error>> + Send;
}

/// Failed readiness or a failed request on the preview IDE connection.
#[derive(Debug, thiserror::Error)]
pub enum PreviewIdeError<E: std::error::Error + 'static> {
    /// The IDE transport returned the underlying error.
    #[error("preview IDE transport failed: {0}")]
    Transport(#[source] Arc<E>),
    /// The event stream closed before the analysis service became ready.
    #[error("preview IDE event stream closed before initialization")]
    Closed,
    /// The required preview methods did not become ready in time.
    #[error("preview IDE initialization timed out")]
    InitializationTimeout,
}

impl<E: std::error::Error + 'static> Clone for PreviewIdeError<E> {
    fn clone(&self) -> Self {
        match self {
            Self::Transport(error) => Self::Transport(error.clone()),
            Self::Closed => Self::Closed,
            Self::InitializationTimeout => Self::InitializationTimeout,
        }
    }
}

impl<E: std::error::Error + 'static> From<E> for PreviewIdeError<E> {
    fn from(error: E) -> Self {
        Self::Transport(Arc::new(error))
    }
}

/// A preview start either fails to obtain an initial analyzer snapshot
/// or fails while preparing the host from a valid snapshot.
#[derive(Debug, thiserror::Error)]
pub enum PreviewIdeStartupError<I, H>
where
    I: std::error::Error + 'static,
    H: std::error::Error + 'static,
{
    /// The connected analysis service could not supply the startup snapshot.
    #[error(
        "Failed to retrieve widget previews from the connected analyzer. Ensure it is running and reachable: {0}"
    )]
    Analysis(#[source] PreviewIdeError<I>),
    /// The host could not prepare or launch the preview after analysis succeeded.
    #[error("preview host startup failed: {0}")]
    Host(#[source] H),
}

type Attempt<E> = BoxFuture<'static, Result<(), PreviewIdeError<E>>>;

/// Client for one existing preview analysis connection. Initialization is
/// shared by concurrent callers; this type never starts another analyzer.
pub struct PreviewIde<T: PreviewIdeTransport> {
    transport: Arc<T>,
    ready: Arc<AtomicBool>,
    in_flight: Mutex<Option<WeakShared<Attempt<T::Error>>>>,
    initialization_timeout: Duration,
}

impl<T: PreviewIdeTransport> PreviewIde<T> {
    /// Uses the pinned reference's 30-second initialization-event timeout.
    pub fn new(transport: T) -> Self {
        Self::with_initialization_timeout(transport, Duration::from_secs(30))
    }

    /// Sets the maximum wait for an initialization event after registration
    /// has been queried. Individual RPC deadlines belong to the transport.
    pub fn with_initialization_timeout(transport: T, timeout: Duration) -> Self {
        Self {
            transport: Arc::new(transport),
            ready: Arc::new(AtomicBool::new(false)),
            in_flight: Mutex::new(None),
            initialization_timeout: timeout,
        }
    }

    /// Queries workspace previews, without starting a new analysis process.
    pub async fn workspace_previews(&self) -> Result<T::Previews, PreviewIdeError<T::Error>> {
        self.ensure_ready().await?;
        Ok(self.transport.previews(None).await?)
    }

    /// Queries previews for one document through the same ready connection.
    pub async fn document_previews(
        &self,
        document: &Path,
    ) -> Result<T::Previews, PreviewIdeError<T::Error>> {
        self.ensure_ready().await?;
        Ok(self.transport.previews(Some(document)).await?)
    }

    /// Waits for current analysis, using the reference's 100 ms settle delay.
    pub async fn wait_for_analysis(&self) -> Result<(), PreviewIdeError<T::Error>> {
        self.wait_for_analysis_after(Duration::from_millis(100))
            .await
    }

    /// Waits for current analysis after a caller-selected settle delay.
    pub async fn wait_for_analysis_after(
        &self,
        delay: Duration,
    ) -> Result<(), PreviewIdeError<T::Error>> {
        self.ensure_ready().await?;
        if !delay.is_zero() {
            tokio::time::sleep(delay).await;
        }
        Ok(self.transport.analysis_complete().await?)
    }

    /// Waits for initial analysis, fetches the workspace snapshot, and
    /// only then lets the caller prepare and start the preview host.
    /// The callback is never invoked after an analyzer failure.
    pub async fn start_with_previews<R, E, F>(
        &self,
        start: impl FnOnce(T::Previews) -> F,
    ) -> Result<R, PreviewIdeStartupError<T::Error, E>>
    where
        E: std::error::Error + 'static,
        F: Future<Output = Result<R, E>>,
    {
        self.wait_for_analysis()
            .await
            .map_err(PreviewIdeStartupError::Analysis)?;
        let initial = self
            .workspace_previews()
            .await
            .map_err(PreviewIdeStartupError::Analysis)?;
        start(initial).await.map_err(PreviewIdeStartupError::Host)
    }

    async fn ensure_ready(&self) -> Result<(), PreviewIdeError<T::Error>> {
        let attempt = {
            let mut slot = self.in_flight.lock().unwrap();
            if self.ready.load(Ordering::Acquire) {
                return Ok(());
            }
            match slot.as_ref().and_then(WeakShared::upgrade) {
                Some(attempt) => attempt,
                None => {
                    let attempt = Self::initialize(
                        self.transport.clone(),
                        self.ready.clone(),
                        self.initialization_timeout,
                    )
                    .boxed()
                    .shared();
                    // The client does not hold the task alive. Canceling the
                    // last waiter promptly releases the event subscription.
                    *slot = attempt.downgrade();
                    attempt
                }
            }
        };
        attempt.await
    }

    async fn initialize(
        transport: Arc<T>,
        ready: Arc<AtomicBool>,
        timeout: Duration,
    ) -> Result<(), PreviewIdeError<T::Error>> {
        let mut events = transport.events();
        let _ = transport.subscribe().await?;
        let registered = transport.capabilities().await?;
        if !PreviewIdeCapability::REQUIRED
            .iter()
            .all(|capability| registered.contains(capability))
        {
            tokio::time::timeout(timeout, async {
                while let Some(event) = events.next().await {
                    if event? == PreviewIdeEvent::Initialized {
                        return Ok(());
                    }
                }
                Err(PreviewIdeError::Closed)
            })
            .await
            .map_err(|_| PreviewIdeError::InitializationTimeout)??;
        }
        drop(events);
        ready.store(true, Ordering::Release);
        Ok(())
    }
}

/// Publication or dependency-refresh errors from an IDE-backed reload.
#[derive(Debug, thiserror::Error)]
pub enum PreviewIdeReloadError<I, P>
where
    I: std::error::Error + 'static,
    P: std::error::Error + 'static,
{
    /// The connected IDE could not complete analysis or document lookup.
    #[error(transparent)]
    Ide(#[from] PreviewIdeError<I>),
    /// The destination rejected the new preview snapshot.
    #[error("preview publication failed: {0}")]
    Publication(#[source] P),
    /// The generated host's Cargo manifest could not be rebuilt.
    #[error(transparent)]
    Dependencies(#[from] crate::preview_dependencies::PreviewDependenciesError),
    /// The preview scaffold must be generated before refreshing dependencies.
    #[error("no compatible preview scaffold to refresh")]
    ScaffoldUnavailable,
    /// Refreshed manifest hashes could not be written.
    #[error(transparent)]
    Manifest(#[from] crate::preview_manifest::PreviewManifestError),
}

/// An existing IDE connection feeding source reloads and an output callback.
///
/// Source events wait for analysis and then request previews for the changed
/// document. Manifest events regenerate the host's Cargo inputs before
/// recording their hashes, without making any IDE requests.
pub struct PreviewIdeReloadHost<T: PreviewIdeTransport, Publish> {
    ide: PreviewIde<T>,
    manifest: crate::preview_manifest::PreviewManifest,
    scaffold_template: String,
    publish: Publish,
}

impl<T: PreviewIdeTransport, Publish> PreviewIdeReloadHost<T, Publish> {
    /// Binds a connected IDE, project manifest, unmodified host Cargo template
    /// and nonblocking publication callback. The template is reused rather
    /// than reading the already-expanded scaffold as the next input.
    /// Construction does not start or wait for analysis.
    pub fn new(
        ide: PreviewIde<T>,
        manifest: crate::preview_manifest::PreviewManifest,
        scaffold_template: impl Into<String>,
        publish: Publish,
    ) -> Self {
        Self {
            ide,
            manifest,
            scaffold_template: scaffold_template.into(),
            publish,
        }
    }

    /// Gives access to the same IDE client used by source reloads.
    pub fn ide(&self) -> &PreviewIde<T> {
        &self.ide
    }
}

impl<T, Publish, E> crate::preview_reload::PreviewReloadHost for PreviewIdeReloadHost<T, Publish>
where
    T: PreviewIdeTransport,
    T::Previews: Send + Sync,
    Publish: FnMut(&Path, &T::Previews) -> Result<(), E> + Send,
    E: std::error::Error + Send + Sync + 'static,
{
    type Previews = T::Previews;
    type Error = PreviewIdeReloadError<T::Error, E>;

    async fn wait_for_analysis(&mut self) -> Result<(), Self::Error> {
        Ok(self.ide.wait_for_analysis().await?)
    }

    async fn load_previews(&mut self, source: &Path) -> Result<Self::Previews, Self::Error> {
        Ok(self.ide.document_previews(source).await?)
    }

    async fn publish_previews(
        &mut self,
        source: &Path,
        previews: &Self::Previews,
    ) -> Result<(), Self::Error> {
        (self.publish)(source, previews).map_err(PreviewIdeReloadError::Publication)
    }

    async fn refresh_manifest(&mut self, _manifest: &Path) -> Result<(), Self::Error> {
        use crate::preview_manifest::PreviewRegeneration;

        if matches!(
            self.manifest.regeneration()?,
            PreviewRegeneration::Scaffold(_)
        ) {
            return Err(PreviewIdeReloadError::ScaffoldUnavailable);
        }
        self.manifest
            .write_scaffold_dependencies(&self.scaffold_template)?;
        if !self.manifest.update_project_hashes()? {
            return Err(PreviewIdeReloadError::ScaffoldUnavailable);
        }
        Ok(())
    }
}
