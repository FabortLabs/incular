use incular_platform::device::DeviceError;
use url::Url;

pub(crate) const MAX_URL: usize = 8192;
pub(crate) const MAX_BODY: usize = 64 * 1024;
pub(crate) const MAX_HTML: usize = 1024 * 1024;
pub(crate) const MAX_ORIGINS: usize = 32;

/// One exact HTTP(S) scheme, host and effective port. No wildcard, path,
/// query, fragment or embedded credentials.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Origin(String);
impl Origin {
    pub fn parse(value: &str) -> Result<Self, DeviceError> {
        let url = http_url(value)?;
        if url.path() != "/" || url.query().is_some() || url.fragment().is_some() {
            return Err(invalid("origin must not contain a path, query or fragment"));
        }
        Ok(Self(url.origin().ascii_serialization()))
    }
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
    pub(crate) fn from_url(value: &str) -> Option<Self> {
        http_url(value)
            .ok()
            .map(|url| Self(url.origin().ascii_serialization()))
    }
}

pub(crate) fn http_url(value: &str) -> Result<Url, DeviceError> {
    if value.len() > MAX_URL || value.chars().any(char::is_control) {
        return Err(invalid("invalid web view URL"));
    }
    let url = Url::parse(value).map_err(|_| invalid("invalid web view URL"))?;
    if !matches!(url.scheme(), "http" | "https")
        || url.host().is_none()
        || url.host_str().is_some_and(|host| host.contains('*'))
        || !url.username().is_empty()
        || url.password().is_some()
    {
        return Err(invalid("only credential-free HTTP(S) URLs are accepted"));
    }
    Ok(url)
}

pub(crate) fn invalid(message: &'static str) -> DeviceError {
    DeviceError::Platform {
        code: 0,
        message: message.into(),
    }
}

/// Restriction on main-frame navigation requested by the application and on
/// native delegate callbacks. It is not a subresource network firewall.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum NavigationPolicy {
    #[default]
    HttpHttps,
    Origins(Vec<Origin>),
}

impl NavigationPolicy {
    #[must_use]
    pub fn allows(&self, value: &str) -> bool {
        let Some(origin) = Origin::from_url(value) else {
            return false;
        };
        match self {
            Self::HttpHttps => true,
            Self::Origins(origins) => origins.contains(&origin),
        }
    }
}

/// JavaScript is disabled by default, and bridge origins are empty by default.
/// Enabling trusted same-origin on a browser iframe permits access to app-owned
/// same-origin page content; do not use it for untrusted HTML.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Options {
    pub javascript: bool,
    pub message_origins: Vec<Origin>,
    pub navigation: NavigationPolicy,
    pub trusted_same_origin: bool,
}
impl Options {
    pub(crate) fn validate(&self) -> Result<(), DeviceError> {
        if self.message_origins.len() > MAX_ORIGINS
            || matches!(&self.navigation, NavigationPolicy::Origins(origins) if origins.len() > MAX_ORIGINS)
            || (!self.javascript && !self.message_origins.is_empty())
        {
            return Err(invalid("invalid web view options"));
        }
        Ok(())
    }
    pub(crate) fn accepts_message(
        &self,
        origin: &str,
        main_frame: bool,
        data: &str,
    ) -> Option<Origin> {
        if !self.javascript || !main_frame || data.len() > MAX_BODY {
            return None;
        }
        let origin = Origin::parse(origin).ok()?;
        self.message_origins.contains(&origin).then_some(origin)
    }
    pub(crate) fn approve_url(&self, url: &str) -> Result<(), DeviceError> {
        http_url(url)?;
        if self.navigation.allows(url) {
            Ok(())
        } else {
            Err(invalid("web view navigation blocked"))
        }
    }
}

// Cookie stores are queried by the application, not exposed to JavaScript.
// Foundation stores domain cookies with an initial dot; host-only cookies
// must not be returned to a different host.
#[cfg_attr(
    not(any(target_os = "macos", target_os = "ios")),
    allow(dead_code, reason = "shared cookie matching for the Apple adapter")
)]
pub(crate) fn cookie_matches(url: &Url, domain: &str, path: &str, secure: bool) -> bool {
    let Some(host) = url.host_str() else {
        return false;
    };
    let domain = domain.to_ascii_lowercase();
    if domain.is_empty() || domain == "." {
        return false;
    }
    let host_match = if let Some(domain) = domain.strip_prefix('.') {
        host == domain
            || (host.ends_with(domain)
                && host
                    .as_bytes()
                    .get(host.len().saturating_sub(domain.len() + 1))
                    == Some(&b'.'))
    } else {
        host == domain
    };
    let request_path = url.path();
    let path = if path.is_empty() { "/" } else { path };
    let path_match = request_path == path
        || (request_path.starts_with(path)
            && (path.ends_with('/') || request_path.as_bytes().get(path.len()) == Some(&b'/')));
    host_match && path_match && (!secure || url.scheme() == "https")
}

pub(crate) fn file_chooser_uri(value: &str) -> bool {
    let Ok(url) = Url::parse(value) else {
        return false;
    };
    if !url.username().is_empty() || url.password().is_some() || url.fragment().is_some() {
        return false;
    }
    match url.scheme() {
        "content" => url.host().is_some(),
        "file" => url.host().is_none() && url.query().is_none() && url.path().starts_with('/'),
        _ => false,
    }
}
