//! Control requests on an already authenticated preview connection.

use std::sync::Arc;

use serde_json::{Value, json};
use tokio::sync::watch;
use url::Url;

use crate::preview_execution::{PreviewExecutionKind, PreviewExecutionRequests};

/// Host-routed operations shared by the preview toolbar and the inspector pane.
/// Network authentication and request routing belong to the enclosing session.
#[derive(Clone)]
pub struct PreviewHostControl {
    execution: PreviewExecutionRequests,
    inspector: watch::Receiver<Option<Arc<str>>>,
}

/// The preview host owns the one-time inspector address publication. If the
/// host exits before publishing, waiting requests are released rather than hung.
pub struct PreviewInspectorPublisher(watch::Sender<Option<Arc<str>>>);

/// Failure while handling a preview control request.
#[derive(Debug, thiserror::Error)]
pub enum PreviewControlError {
    /// The request does not name a supported control.
    #[error("Unknown preview control method: {0}")]
    UnknownMethod(String),
    /// The producer for this operation has closed.
    #[error("The preview host has stopped")]
    HostStopped,
}

impl PreviewControlError {
    /// Error code for the response sent by the enclosing session.
    #[must_use]
    pub const fn code(&self) -> i32 {
        match self {
            Self::UnknownMethod(_) => -32601,
            Self::HostStopped => -32000,
        }
    }
}

/// Failure when publishing the inspector address.
#[derive(Debug, thiserror::Error)]
pub enum PreviewInspectorAddressError {
    /// The DevTools server must have an HTTP or HTTPS address.
    #[error("The inspector server needs an HTTP or HTTPS URL with a host")]
    InvalidServerAddress,
    /// The nested application URI must be absolute.
    #[error("The inspector needs a valid absolute application URI")]
    InvalidApplicationAddress,
    /// The inspector address is immutable once published.
    #[error("The inspector address has already been set")]
    AlreadyPublished,
}

impl PreviewHostControl {
    /// RPC method requesting a full preview restart.
    pub const HOT_RESTART: &str = "hotRestartPreviewer";
    /// RPC method waiting for the embedded inspector URI.
    pub const GET_DEVTOOLS_URI: &str = "getDevToolsUri";

    /// Creates a request receiver and the host's matching publication handle.
    #[must_use]
    pub fn new(execution: PreviewExecutionRequests) -> (Self, PreviewInspectorPublisher) {
        let (publisher, inspector) = watch::channel(None);
        (
            Self {
                execution,
                inspector,
            },
            PreviewInspectorPublisher(publisher),
        )
    }

    /// Queues a restart, whether requested by the local toolbar or by RPC.
    pub fn request_restart(&self) -> Result<(), PreviewControlError> {
        if self.execution.request(PreviewExecutionKind::HotRestart) {
            Ok(())
        } else {
            Err(PreviewControlError::HostStopped)
        }
    }

    /// Waits for the host's inspector address. Cancelling this wait does not
    /// cancel other clients or discard the address.
    pub async fn inspector_uri(&self) -> Result<Arc<str>, PreviewControlError> {
        let mut inbox = self.inspector.clone();
        let address = inbox
            .wait_for(Option::is_some)
            .await
            .map_err(|_| PreviewControlError::HostStopped)?;
        Ok(address.clone().expect("waited for an inspector address"))
    }

    /// Handles the response payload for an already authenticated request.
    pub async fn call(&self, method: &str) -> Result<Value, PreviewControlError> {
        match method {
            Self::HOT_RESTART => {
                self.request_restart()?;
                Ok(json!({"type": "Success"}))
            }
            Self::GET_DEVTOOLS_URI => {
                let address = self.inspector_uri().await?;
                Ok(json!({"type": "StringResponse", "value": address.as_ref()}))
            }
            _ => Err(PreviewControlError::UnknownMethod(method.into())),
        }
    }
}

impl PreviewInspectorPublisher {
    /// Publishes the inspector route when both endpoints exist. Preserve the
    /// server's path prefix, query options and fragment. Replace old values
    /// for the two parameters controlled by the preview host. Keep the
    /// application URI's original spelling as it is serialized into the
    /// inspector query (a bare WebSocket authority need not end in a slash).
    pub fn publish(
        &self,
        mut server: Url,
        application: &str,
    ) -> Result<(), PreviewInspectorAddressError> {
        if self.0.borrow().is_some() {
            return Err(PreviewInspectorAddressError::AlreadyPublished);
        }
        if !matches!(server.scheme(), "http" | "https") || !server.has_host() {
            return Err(PreviewInspectorAddressError::InvalidServerAddress);
        }
        if Url::parse(application).is_err() {
            return Err(PreviewInspectorAddressError::InvalidApplicationAddress);
        }
        let mut path = String::new();
        for component in server.path().split('/').filter(|part| !part.is_empty()) {
            path.push('/');
            path.push_str(component);
        }
        path.push_str("/inspector");
        server.set_path(&path);

        let previous: Vec<_> = server
            .query_pairs()
            .filter(|(key, _)| key != "embedMode" && key != "uri")
            .map(|(key, value)| (key.into_owned(), value.into_owned()))
            .collect();
        server
            .query_pairs_mut()
            .clear()
            .extend_pairs(previous)
            .append_pair("embedMode", "one")
            .append_pair("uri", application);

        let address = Arc::<str>::from(server.as_str());
        if self.0.send_if_modified(move |value| {
            if value.is_some() {
                return false;
            }
            *value = Some(address);
            true
        }) {
            Ok(())
        } else {
            Err(PreviewInspectorAddressError::AlreadyPublished)
        }
    }
}
