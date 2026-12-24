//! Flutter-style inspector links and their typed diagnostic presentation.

use std::fmt;

use incular_core::{DiagnosticsNode, DiagnosticsProperty};

/// Formats an inspector link for an explicitly supplied DevTools server.
/// The route is in the URL fragment; the connection URI and object reference
/// are encoded as its independent query arguments. No server is contacted.
/// Returns None when the server is not an absolute HTTP(S) URL.
#[must_use]
pub fn dev_tools_inspector_uri(
    server: &str,
    connection_uri: &str,
    inspector_ref: &str,
) -> Option<String> {
    let mut server = url::Url::parse(server).ok()?;
    if !matches!(server.scheme(), "http" | "https") || server.host_str().is_none() {
        return None;
    }
    server.set_query(None);
    server.set_fragment(None);
    let base = server.as_str().trim_end_matches('/');
    let query = url::form_urlencoded::Serializer::new(String::new())
        .append_pair("uri", connection_uri)
        .append_pair("inspectorRef", inspector_ref)
        .finish();
    Some(format!("{base}/#/inspector?{query}"))
}

/// A diagnostic with a short human message and a separately serialized
/// inspector URL. Formatting the diagnostic itself does not print the URL.
#[derive(Clone, Debug)]
pub struct DevToolsDeepLinkProperty(DiagnosticsProperty<String>);

impl DevToolsDeepLinkProperty {
    #[must_use]
    pub fn new(description: impl Into<String>, url: impl Into<String>) -> Self {
        Self(DiagnosticsProperty::new("", Some(url.into())).description(description))
    }

    #[must_use]
    pub fn name(&self) -> &str {
        self.0.name()
    }

    #[must_use]
    pub fn value(&self) -> &str {
        self.0.value().expect("a DevTools link always has a URL")
    }

    #[must_use]
    pub fn to_diagnostics_node(&self) -> DiagnosticsNode {
        DiagnosticsNode::property(&self.0).with_runtime_type("DevToolsDeepLinkProperty")
    }
}

impl fmt::Display for DevToolsDeepLinkProperty {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0.to_description())
    }
}

thread_local! {
    static ACTIVE_DEV_TOOLS_SERVER: std::cell::RefCell<Option<String>> =
        const { std::cell::RefCell::new(None) };
    static CONNECTED_SERVICE: std::cell::RefCell<Option<String>> =
        const { std::cell::RefCell::new(None) };
}

/// The DevTools server that inspector links lead to, Flutter's
/// `activeDevToolsServerAddress`. Belongs to the UI thread.
#[must_use]
pub fn active_dev_tools_server_address() -> Option<String> {
    ACTIVE_DEV_TOOLS_SERVER.with_borrow(Clone::clone)
}

/// Tells inspector links which DevTools server is running.
pub fn set_active_dev_tools_server_address(address: Option<String>) {
    ACTIVE_DEV_TOOLS_SERVER.set(address);
}

/// The diagnostics connection that inspector links name, Flutter's
/// `connectedVmServiceUri`. Belongs to the UI thread.
#[must_use]
pub fn connected_service_uri() -> Option<String> {
    CONNECTED_SERVICE.with_borrow(Clone::clone)
}

/// Tells inspector links which diagnostics connection reaches this process.
pub fn set_connected_service_uri(uri: Option<String>) {
    CONNECTED_SERVICE.set(uri);
}
