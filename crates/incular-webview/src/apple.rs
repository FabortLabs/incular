use crate::{
    Capabilities, DeviceError, Event, FileChooserId, policy,
    session::{self, Command, Reply, Shared},
};
use block2::{DynBlock, RcBlock};
use incular_widgets::Widget;
use objc2::{
    DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send,
    rc::{Retained, Weak},
    runtime::{AnyObject, NSObject, NSObjectProtocol, ProtocolObject},
    sel,
};
use objc2_foundation::{
    NSArray, NSDictionary, NSError, NSHTTPCookie, NSHTTPURLResponse, NSRect, NSString, NSURL,
    NSURLRequest,
};
use objc2_web_kit::{
    WKFrameInfo, WKNavigation, WKNavigationAction, WKNavigationActionPolicy, WKNavigationDelegate,
    WKNavigationResponse, WKNavigationResponsePolicy, WKOpenPanelParameters, WKScriptMessage,
    WKScriptMessageHandler, WKUIDelegate, WKUserContentController, WKWebViewConfiguration,
    WKWebsiteDataStore,
};
use serde_json::{Value, json};
use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    rc::Rc,
    sync::Arc,
};

#[cfg(target_os = "macos")]
use NSView as NativeView;
#[cfg(target_os = "ios")]
use UIView as NativeView;
#[cfg(target_os = "macos")]
use objc2_app_kit::{NSAutoresizingMaskOptions, NSResponder, NSView};
#[cfg(target_os = "ios")]
use objc2_ui_kit::{UIResponder, UIView, UIViewAutoresizing};

#[cfg(target_os = "macos")]
use objc2_web_kit::WKWebView;
#[cfg(target_os = "ios")]
#[path = "apple/wk_ios.rs"]
mod wk_ios;
#[cfg(target_os = "ios")]
use wk_ios::WKWebView;

const VIEW: &str = "incular-webview";
thread_local! {
    static REGISTERED: Cell<bool> = const { Cell::new(false) };
    static VIEWS: RefCell<HashMap<u64, Mounted>> = RefCell::new(HashMap::new());
}
type FileBlock = RcBlock<dyn Fn(*mut NSArray<NSURL>)>;
struct Chooser {
    serial: Cell<u64>,
    pending: RefCell<Option<(u64, bool, FileBlock)>>,
}
impl Chooser {
    fn cancel(&self) {
        let pending = self.pending.borrow_mut().take();
        if let Some((_, _, callback)) = pending {
            callback.call((std::ptr::null_mut(),));
        }
    }
}
struct Mounted {
    generation: u64,
    view: Weak<WKWebView>,
    chooser: Rc<Chooser>,
}
struct State {
    token: u64,
    generation: u64,
    chooser: Rc<Chooser>,
}
struct Lease {
    token: u64,
    generation: u64,
}
impl Drop for Lease {
    fn drop(&mut self) {
        // The native host owns this wrapper, not the WKWebView. A pending
        // completion block cannot keep the wrapper mounted or strand its lease.
        dispose_generation(self.token, Some(self.generation), false);
    }
}
#[cfg(target_os = "macos")]
define_class!(
    // SAFETY: a plain NSView container with a main-thread-only lifetime lease.
    #[unsafe(super(NSView, NSResponder, NSObject))]
    #[thread_kind=MainThreadOnly]
    #[name = "IncularWebViewContainer"]
    #[ivars=Lease]
    struct Container;
    unsafe impl NSObjectProtocol for Container {}
);
#[cfg(target_os = "ios")]
define_class!(
    // SAFETY: a plain UIView container with a main-thread-only lifetime lease.
    #[unsafe(super(UIView, UIResponder, NSObject))]
    #[thread_kind=MainThreadOnly]
    #[name = "IncularWebViewContainer"]
    #[ivars=Lease]
    struct Container;
    unsafe impl NSObjectProtocol for Container {}
);
define_class!(
    // SAFETY: NSObject subclass contains only token and generation, and all
    // WebKit delegate methods are delivered on the main thread.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "IncularWebViewDelegate"]
    #[ivars = State]
    struct Delegate;
    unsafe impl NSObjectProtocol for Delegate {}
    unsafe impl WKNavigationDelegate for Delegate {
        #[cfg(target_os="macos")]
        #[unsafe(method(webView:decidePolicyForNavigationAction:decisionHandler:))]
        fn decide(&self, _view: &WKWebView, action: &WKNavigationAction, callback: &DynBlock<dyn Fn(WKNavigationActionPolicy)>) { self.decide_policy(action,callback); }
        #[cfg(target_os="macos")]
        #[unsafe(method(webView:decidePolicyForNavigationResponse:decisionHandler:))]
        fn response(&self, _view: &WKWebView, response: &WKNavigationResponse, callback: &DynBlock<dyn Fn(WKNavigationResponsePolicy)>) { self.decide_response(response,callback); }
        #[cfg(target_os="macos")]
        #[unsafe(method(webView:didStartProvisionalNavigation:))]
        fn started(&self, view: &WKWebView, _nav: Option<&WKNavigation>) { self.navigation(view, true); }
        #[cfg(target_os="macos")]
        #[unsafe(method(webView:didFinishNavigation:))]
        fn finished(&self, view: &WKWebView, _nav: Option<&WKNavigation>) { self.navigation(view, false); }
        #[cfg(target_os="macos")]
        #[unsafe(method(webView:didFailNavigation:withError:))]
        fn failed(&self, _view:&WKWebView, _nav:Option<&WKNavigation>, _error:&NSError) {self.failed_navigation();}
        #[cfg(target_os="macos")]
        #[unsafe(method(webView:didFailProvisionalNavigation:withError:))]
        fn failed_provisional(&self, _view:&WKWebView, _nav:Option<&WKNavigation>, _error:&NSError) {self.failed_navigation();}
    }
    unsafe impl WKUIDelegate for Delegate {
        #[cfg(target_os="macos")]
        #[unsafe(method(webView:runOpenPanelWithParameters:initiatedByFrame:completionHandler:))]
        fn file_panel(&self,_view:&WKWebView,params:&WKOpenPanelParameters,frame:&WKFrameInfo,callback:&DynBlock<dyn Fn(*mut NSArray<NSURL>)>) {self.choose_file(params,frame,callback);}
    }
    impl Delegate {
        #[cfg(target_os="ios")]
        #[unsafe(method(webView:runOpenPanelWithParameters:initiatedByFrame:completionHandler:))]
        fn file_panel(&self,_view:&WKWebView,params:&WKOpenPanelParameters,frame:&WKFrameInfo,callback:&DynBlock<dyn Fn(*mut NSArray<NSURL>)>) {self.choose_file(params,frame,callback);}
        #[cfg(target_os="ios")]
        #[unsafe(method(webView:decidePolicyForNavigationAction:decisionHandler:))]
        fn decide(&self, _view: &WKWebView, action: &WKNavigationAction, callback: &DynBlock<dyn Fn(WKNavigationActionPolicy)>) { self.decide_policy(action,callback); }
        #[cfg(target_os="ios")]
        #[unsafe(method(webView:decidePolicyForNavigationResponse:decisionHandler:))]
        fn response(&self, _view: &WKWebView, response: &WKNavigationResponse, callback: &DynBlock<dyn Fn(WKNavigationResponsePolicy)>) { self.decide_response(response,callback); }
        #[cfg(target_os="ios")]
        #[unsafe(method(webView:didStartProvisionalNavigation:))]
        fn started(&self, view: &WKWebView, _nav: Option<&WKNavigation>) { self.navigation(view, true); }
        #[cfg(target_os="ios")]
        #[unsafe(method(webView:didFinishNavigation:))]
        fn finished(&self, view: &WKWebView, _nav: Option<&WKNavigation>) { self.navigation(view, false); }
        #[cfg(target_os="ios")]
        #[unsafe(method(webView:didFailNavigation:withError:))]
        fn failed(&self, _view:&WKWebView, _nav:Option<&WKNavigation>, _error:&NSError) {self.failed_navigation();}
        #[cfg(target_os="ios")]
        #[unsafe(method(webView:didFailProvisionalNavigation:withError:))]
        fn failed_provisional(&self, _view:&WKWebView, _nav:Option<&WKNavigation>, _error:&NSError) {self.failed_navigation();}
    }
    unsafe impl WKScriptMessageHandler for Delegate {
        #[unsafe(method(userContentController:didReceiveScriptMessage:))]
        fn received(&self, _controller: &WKUserContentController, message: &WKScriptMessage) {
            let state = self.ivars();
            let Some(shared) = session::lookup(state.token) else {
                return;
            };
            // SAFETY: actual WebKit frame information, never a page-supplied origin.
            unsafe {
                let frame = message.frameInfo();
                if !frame.isMainFrame() {
                    return;
                }
                let origin = frame.securityOrigin();
                let scheme = origin.protocol().to_string();
                let host = origin.host().to_string();
                let port = origin.port();
                let host = if host.contains(':') && !host.starts_with('[') {
                    format!("[{host}]")
                } else {
                    host
                };
                let origin = if port == 0 {
                    format!("{scheme}://{host}")
                } else {
                    format!("{scheme}://{host}:{port}")
                };
                let Ok(body) = message.body().downcast::<NSString>() else {
                    return;
                };
                if body.length() <= policy::MAX_BODY {
                    shared.message(state.generation, &origin, true, body.to_string());
                }
            }
        }
    }
);
impl Delegate {
    fn choose_file(
        &self,
        params: &WKOpenPanelParameters,
        frame: &WKFrameInfo,
        callback: &DynBlock<dyn Fn(*mut NSArray<NSURL>)>,
    ) {
        let state = self.ivars();
        let Some(shared) = session::lookup(state.token).filter(|s| s.current(state.generation))
        else {
            callback.call((std::ptr::null_mut(),));
            return;
        };
        // SAFETY: borrowed native parameters on main thread. Do not allow
        // hidden subframes or directory uploads to request app-selected files.
        let multiple = unsafe {
            if !frame.isMainFrame() || params.allowsDirectories() {
                callback.call((std::ptr::null_mut(),));
                return;
            }
            params.allowsMultipleSelection()
        };
        state.chooser.cancel();
        let Some(serial) = state.chooser.serial.get().checked_add(1) else {
            callback.call((std::ptr::null_mut(),));
            return;
        };
        state.chooser.serial.set(serial);
        state
            .chooser
            .pending
            .replace(Some((serial, multiple, callback.copy())));
        shared.event(
            state.generation,
            Event::FileChooserRequested {
                request: FileChooserId {
                    generation: state.generation,
                    serial,
                },
                accept_types: vec![],
                multiple,
            },
        );
    }
    fn decide_policy(
        &self,
        action: &WKNavigationAction,
        callback: &DynBlock<dyn Fn(WKNavigationActionPolicy)>,
    ) {
        let state = self.ivars();
        // SAFETY: valid borrowed WebKit action exclusively on main thread.
        let (url, target) = unsafe {
            (
                action
                    .request()
                    .URL()
                    .and_then(|url| url.absoluteString())
                    .map(|s| s.to_string()),
                action.targetFrame(),
            )
        };
        let accepted = session::lookup(state.token).is_some_and(|shared| {
            if !shared.current(state.generation) || target.is_none() {
                return false;
            }
            let Some(url) = url.as_deref() else {
                return false;
            };
            // HTML loaded without baseURL uses an opaque about:blank page.
            // No message origin is granted to that page.
            if url == "about:blank" {
                return true;
            }
            // SAFETY: target frame is from this navigation action.
            if target
                .as_ref()
                .is_some_and(|frame| unsafe { frame.isMainFrame() })
            {
                shared.options.navigation.allows(url)
            } else {
                policy::http_url(url).is_ok()
            }
        });
        // WebKit may turn a download link into a download instead of a page.
        // Report it to the app and cancel; never start an implicit download.
        let download = accepted
            && unsafe {
                action.respondsToSelector(sel!(shouldPerformDownload))
                    && action.shouldPerformDownload()
            };
        if download {
            if let (Some(shared), Some(url)) = (
                session::lookup(state.token),
                url.filter(|url| policy::http_url(url).is_ok()),
            ) {
                shared.event(
                    state.generation,
                    Event::DownloadRequested {
                        url,
                        mime_type: String::new(),
                    },
                );
            }
        } else if !accepted && let Some(shared) = session::lookup(state.token) {
            shared.event(state.generation, Event::NavigationBlocked);
        }
        callback.call((if accepted && !download {
            WKNavigationActionPolicy::Allow
        } else {
            WKNavigationActionPolicy::Cancel
        },));
    }
    fn decide_response(
        &self,
        response: &WKNavigationResponse,
        callback: &DynBlock<dyn Fn(WKNavigationResponsePolicy)>,
    ) {
        let state = self.ivars();
        let Some(shared) = session::lookup(state.token).filter(|s| s.current(state.generation))
        else {
            callback.call((WKNavigationResponsePolicy::Cancel,));
            return;
        };
        // SAFETY: WebKit response and delegate on owning main thread.
        unsafe {
            let reply = response.response();
            let url = reply
                .URL()
                .and_then(|url| url.absoluteString())
                .map(|s| s.to_string());
            let accepted = url.as_deref().is_some_and(|url| {
                url == "about:blank"
                    || if response.isForMainFrame() {
                        shared.options.navigation.allows(url)
                    } else {
                        policy::http_url(url).is_ok()
                    }
            });
            let attachment = reply
                .downcast_ref::<NSHTTPURLResponse>()
                .and_then(|reply| {
                    reply.valueForHTTPHeaderField(&NSString::from_str("Content-Disposition"))
                })
                .is_some_and(|header| {
                    header
                        .to_string()
                        .split(';')
                        .next()
                        .is_some_and(|value| value.trim().eq_ignore_ascii_case("attachment"))
                });
            let displayable = response.canShowMIMEType() && !attachment;
            if accepted
                && !displayable
                && response.isForMainFrame()
                && let Some(url) = url.filter(|url| policy::http_url(url).is_ok())
            {
                let mime_type = reply
                    .MIMEType()
                    .map(|s| s.to_string())
                    .filter(|s| s.len() <= 256)
                    .unwrap_or_default();
                shared.event(
                    state.generation,
                    Event::DownloadRequested { url, mime_type },
                );
            } else if !accepted {
                shared.event(state.generation, Event::NavigationBlocked);
            }
            callback.call((if accepted && displayable {
                WKNavigationResponsePolicy::Allow
            } else {
                WKNavigationResponsePolicy::Cancel
            },));
        }
    }
    fn failed_navigation(&self) {
        let state = self.ivars();
        if let Some(shared) = session::lookup(state.token) {
            shared.event(state.generation, Event::NavigationFailed);
        }
    }
    fn navigation(&self, view: &WKWebView, started: bool) {
        let state = self.ivars();
        if started {
            state.chooser.cancel();
        }
        if let Some(shared) = session::lookup(state.token) {
            // SAFETY: delegate callback on owning view's main thread.
            if let Some(url) = unsafe { view.URL() }.and_then(|url| url.absoluteString()) {
                shared.navigation(state.generation, started, url.to_string());
            }
        }
    }
}
pub(crate) fn widget(shared: &Arc<Shared>) -> Result<Widget, DeviceError> {
    MainThreadMarker::new().ok_or(DeviceError::Unavailable)?;
    REGISTERED.with(|registered| {
        if !registered.replace(true) {
            #[cfg(target_os = "macos")]
            incular_macos::native_views::register_view_factory(VIEW, |request| {
                mount(request.params)
            });
            #[cfg(target_os = "ios")]
            incular_ios::native_views::register_view_factory(
                VIEW,
                incular_ios::native_views::GesturePolicy::Share,
                |request| mount(request.params),
            );
        }
    });
    #[cfg(target_os = "macos")]
    let view = incular_widgets::AppKitView::new(VIEW);
    #[cfg(target_os = "ios")]
    let view = incular_widgets::UiKitView::new(VIEW);
    Ok(view
        .creation_params(shared.token.to_le_bytes().to_vec())
        .into())
}
fn mount(params: &[u8]) -> Retained<NativeView> {
    let mtm = MainThreadMarker::new().expect("native view factory on main thread");
    let shared = params
        .try_into()
        .ok()
        .and_then(|bytes| session::lookup(u64::from_le_bytes(bytes)));
    let Some(shared) = shared else {
        return blank(mtm);
    };
    if VIEWS.with_borrow(|views| {
        views
            .get(&shared.token)
            .is_some_and(|mounted| mounted.view.load().is_some())
    }) {
        return blank(mtm);
    }
    #[cfg(target_os = "macos")]
    let file_chooser = true;
    #[cfg(target_os = "ios")]
    // WebKit only exposes the open-panel delegate from iOS 18.4.
    let file_chooser = objc2_foundation::NSProcessInfo::processInfo()
        .isOperatingSystemAtLeastVersion(objc2_foundation::NSOperatingSystemVersion {
            majorVersion: 18,
            minorVersion: 4,
            patchVersion: 0,
        });
    let c = Capabilities {
        load: true,
        history: true,
        reload: true,
        javascript: shared.options.javascript,
        messages: shared.options.javascript && !shared.options.message_origins.is_empty(),
        navigation_policy: true,
        user_agent: true,
        cookies: true,
        download_requests: true,
        file_chooser,
    };
    let Some(generation) = shared.begin(c) else {
        return blank(mtm);
    };
    // SAFETY: all calls use generated WebKit bindings on the main thread.
    // The delegate contains no web view retain cycle. Its owner is the view's
    // user content controller (even when JS is disabled, messages are rejected).
    unsafe {
        let config = WKWebViewConfiguration::new(mtm);
        config.setWebsiteDataStore(&WKWebsiteDataStore::nonPersistentDataStore(mtm));
        config
            .defaultWebpagePreferences()
            .setAllowsContentJavaScript(shared.options.javascript);
        let chooser = Rc::new(Chooser {
            serial: Cell::new(0),
            pending: RefCell::new(None),
        });
        let delegate: Retained<Delegate> = msg_send![
            super(mtm.alloc::<Delegate>().set_ivars(State {
                token: shared.token,
                generation,
                chooser: chooser.clone()
            })),
            init
        ];
        let handler = ProtocolObject::from_ref(&*delegate);
        config
            .userContentController()
            .addScriptMessageHandler_name(handler, &NSString::from_str("incular"));
        let view =
            WKWebView::initWithFrame_configuration(mtm.alloc::<WKWebView>(), NSRect::ZERO, &config);
        view.setNavigationDelegate(Some(ProtocolObject::from_ref(&*delegate)));
        view.setUIDelegate(Some(ProtocolObject::from_ref(&*delegate)));
        let container: Retained<Container> = msg_send![super(mtm.alloc::<Container>().set_ivars(Lease{token:shared.token,generation})), initWithFrame:NSRect::ZERO];
        // WKWebView subclasses NSView on macOS and UIView on iOS.
        #[cfg(target_os = "macos")]
        view.setAutoresizingMask(
            NSAutoresizingMaskOptions::ViewWidthSizable
                | NSAutoresizingMaskOptions::ViewHeightSizable,
        );
        #[cfg(target_os = "ios")]
        view.setAutoresizingMask(
            UIViewAutoresizing::FlexibleWidth | UIViewAutoresizing::FlexibleHeight,
        );
        container.addSubview(&view);
        VIEWS.with_borrow_mut(|views| {
            views.insert(
                shared.token,
                Mounted {
                    generation,
                    view: Weak::new(&view),
                    chooser,
                },
            )
        });
        shared.ready(generation);
        Retained::cast_unchecked::<NativeView>(container)
    }
}
fn blank(mtm: MainThreadMarker) -> Retained<NativeView> {
    // SAFETY: platform base view, initialized on main thread.
    unsafe { msg_send![mtm.alloc::<NativeView>(), initWithFrame:NSRect::ZERO] }
}
pub(crate) fn execute(shared: &Arc<Shared>, command: Command, reply: Reply) {
    let Some((generation, request)) = shared.request(&command, reply) else {
        return;
    };
    let view = VIEWS.with_borrow(|views| {
        views
            .get(&shared.token)
            .filter(|mounted| mounted.generation == generation)
            .and_then(|mounted| mounted.view.load())
    });
    let Some(view) = view else {
        shared.complete(generation, request, Err(DeviceError::Unavailable));
        return;
    };
    // SAFETY: current generation's retained WKWebView on the main thread.
    let result = unsafe {
        match command {
            Command::LoadUrl(url) => NSURL::URLWithString(&NSString::from_str(&url))
                .and_then(|url| view.loadRequest(&NSURLRequest::requestWithURL(&url)))
                .map(|_| Value::Null)
                .ok_or(DeviceError::Unavailable),
            Command::LoadHtml(html) => view
                .loadHTMLString_baseURL(&NSString::from_str(&html), None)
                .map(|_| Value::Null)
                .ok_or(DeviceError::Unavailable),
            Command::Back => view
                .goBack()
                .map(|_| Value::Null)
                .ok_or(DeviceError::Unavailable),
            Command::Forward => view
                .goForward()
                .map(|_| Value::Null)
                .ok_or(DeviceError::Unavailable),
            Command::CanBack => Ok(json!(view.canGoBack())),
            Command::CanForward => Ok(json!(view.canGoForward())),
            Command::Reload => view
                .reload()
                .map(|_| Value::Null)
                .ok_or(DeviceError::Unavailable),
            Command::Cookies(url) => {
                let url = match policy::http_url(&url) {
                    Ok(url) => url,
                    Err(error) => {
                        shared.complete(generation, request, Err(error));
                        return;
                    }
                };
                let token = shared.token;
                let callback =
                    RcBlock::new(move |cookies: std::ptr::NonNull<NSArray<NSHTTPCookie>>| {
                        let Some(shared) = session::lookup(token).filter(|s| s.current(generation))
                        else {
                            return;
                        };
                        let mut result = String::new();
                        // SAFETY: the array and cookie values live for this callback.
                        for cookie in cookies.as_ref().iter() {
                            if cookie
                                .expiresDate()
                                .is_some_and(|date| date.timeIntervalSinceNow() <= 0.0)
                            {
                                continue;
                            }
                            if policy::cookie_matches(
                                &url,
                                &cookie.domain().to_string(),
                                &cookie.path().to_string(),
                                cookie.isSecure(),
                            ) {
                                let name = cookie.name();
                                let value = cookie.value();
                                if name.length() + value.length() > policy::MAX_BODY {
                                    shared.complete(
                                        generation,
                                        request,
                                        Err(policy::invalid("cookie result too large")),
                                    );
                                    return;
                                }
                                if !result.is_empty() {
                                    result.push_str("; ");
                                }
                                result.push_str(&name.to_string());
                                result.push('=');
                                result.push_str(&value.to_string());
                                if result.len() > policy::MAX_BODY {
                                    shared.complete(
                                        generation,
                                        request,
                                        Err(policy::invalid("cookie result too large")),
                                    );
                                    return;
                                }
                            }
                        }
                        shared.complete(generation, request, Ok(json!(result)));
                    });
                view.configuration()
                    .websiteDataStore()
                    .httpCookieStore()
                    .getAllCookies(&callback);
                return;
            }
            Command::SetCookie { url, cookie } => {
                let Some(url) = NSURL::URLWithString(&NSString::from_str(&url)) else {
                    shared.complete(
                        generation,
                        request,
                        Err(policy::invalid("invalid cookie URL")),
                    );
                    return;
                };
                let key = NSString::from_str("Set-Cookie");
                let value = NSString::from_str(&cookie);
                let headers = NSDictionary::from_slices(&[&*key], &[&*value]);
                let cookies = NSHTTPCookie::cookiesWithResponseHeaderFields_forURL(&headers, &url);
                if cookies.len() != 1 {
                    shared.complete(generation, request, Err(policy::invalid("invalid cookie")));
                    return;
                }
                let cookie = cookies.objectAtIndex(0);
                let token = shared.token;
                let callback = RcBlock::new(move || {
                    if let Some(shared) = session::lookup(token) {
                        shared.complete(generation, request, Ok(Value::Null));
                    }
                });
                view.configuration()
                    .websiteDataStore()
                    .httpCookieStore()
                    .setCookie_completionHandler(&cookie, Some(&callback));
                return;
            }
            Command::FileChooser {
                request: chooser_id,
                uris,
            } => {
                let chooser = VIEWS.with_borrow(|views| {
                    views
                        .get(&shared.token)
                        .map(|mounted| mounted.chooser.clone())
                });
                let Some(chooser) = chooser else {
                    shared.complete(generation, request, Err(DeviceError::Unavailable));
                    return;
                };
                let valid =
                    chooser
                        .pending
                        .borrow()
                        .as_ref()
                        .is_some_and(|(serial, multiple, _)| {
                            *serial == chooser_id.serial
                                && (uris
                                    .as_ref()
                                    .is_none_or(|uris| *multiple || uris.len() <= 1))
                        });
                if !valid {
                    Err(DeviceError::Unavailable)
                } else {
                    let urls = match uris.as_ref() {
                        None => Some(None),
                        Some(uris) => uris
                            .iter()
                            .map(|uri| {
                                NSURL::URLWithString(&NSString::from_str(uri))
                                    .filter(|url| url.isFileURL())
                            })
                            .collect::<Option<Vec<_>>>()
                            .map(Some),
                    };
                    // Convert only explicitly authorized local file URLs; do
                    // not open or read files here.
                    match urls {
                        Some(urls) => {
                            let pending = chooser.pending.borrow_mut().take();
                            if let Some((_, _, callback)) = pending {
                                let urls = urls.map(|urls| NSArray::from_retained_slice(&urls));
                                callback.call((urls
                                    .as_ref()
                                    .map_or(std::ptr::null_mut(), |urls| {
                                        Retained::as_ptr(urls).cast_mut()
                                    }),));
                            }
                            Ok(Value::Null)
                        }
                        None => Err(policy::invalid("invalid local file URL")),
                    }
                }
            }
            Command::UserAgent => {
                if let Some(agent) = view.customUserAgent() {
                    Ok(json!(agent.to_string()))
                } else {
                    let token = shared.token;
                    let callback =
                        RcBlock::new(move |value: *mut AnyObject, error: *mut NSError| {
                            if let Some(shared) = session::lookup(token) {
                                let result = if error.is_null() {
                                    value
                                        .as_ref()
                                        .and_then(|v| v.downcast_ref::<NSString>())
                                        .filter(|v| v.length() <= 4096)
                                        .map(|v| json!(v.to_string()))
                                        .ok_or(DeviceError::Unavailable)
                                } else {
                                    Err(DeviceError::Unavailable)
                                };
                                shared.complete(generation, request, result);
                            }
                        });
                    view.evaluateJavaScript_completionHandler(
                        &NSString::from_str("navigator.userAgent"),
                        Some(&callback),
                    );
                    return;
                }
            }
            Command::SetUserAgent(agent) => {
                view.setCustomUserAgent(Some(&NSString::from_str(&agent)));
                Ok(Value::Null)
            }
            Command::Evaluate(script) => {
                let token = shared.token;
                let callback = RcBlock::new(move |value: *mut AnyObject, error: *mut NSError| {
                    let Some(shared) = session::lookup(token) else {
                        return;
                    };
                    // SAFETY: WebKit callback arguments live for the call.
                    let result = if !error.is_null() {
                        Err(policy::invalid("JavaScript evaluation failed"))
                    } else if value.is_null() {
                        Ok(json!("null"))
                    } else {
                        value
                            .as_ref()
                            .and_then(|value| value.downcast_ref::<NSString>())
                            .map(|s| json!(s.to_string()))
                            .ok_or_else(|| policy::invalid("invalid JavaScript result"))
                    };
                    shared.complete(generation, request, result);
                });
                let script = format!(
                    "JSON.stringify((0,eval)({}))",
                    serde_json::to_string(&script).unwrap_or_default()
                );
                view.evaluateJavaScript_completionHandler(
                    &NSString::from_str(&script),
                    Some(&callback),
                );
                return;
            }
        }
    };
    shared.complete(generation, request, result);
}
pub(crate) fn dispose(token: u64) {
    dispose_generation(token, None, true);
}
fn dispose_generation(token: u64, generation: Option<u64>, remove: bool) {
    let mounted = VIEWS
        .try_with(|views| {
            let mut views = views.borrow_mut();
            if views
                .get(&token)
                .is_some_and(|mounted| generation.is_none_or(|g| mounted.generation == g))
            {
                views.remove(&token)
            } else {
                None
            }
        })
        .ok()
        .flatten();
    let Some(mounted) = mounted else { return };
    if let Some(shared) = session::lookup(token) {
        shared.close(mounted.generation);
    }
    mounted.chooser.cancel();
    if let Some(view) = mounted.view.load() {
        // SAFETY: exact owned instance on main thread; no unrelated handlers.
        unsafe {
            view.stopLoading();
            view.setNavigationDelegate(None);
            view.setUIDelegate(None);
            view.configuration()
                .userContentController()
                .removeScriptMessageHandlerForName(&NSString::from_str("incular"));
            if remove {
                view.removeFromSuperview();
            }
        }
    }
}
