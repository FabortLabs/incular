//! objc2-web-kit 0.3.2 generates WKWebView itself only for AppKit.
//! These are the corresponding iOS public WebKit selectors, with typed
//! arguments and ownership declarations. All use is on the main thread.
#![allow(non_snake_case, reason = "match objc2 generated WebKit selector names")]
use block2::DynBlock;
use objc2::{
    MainThreadOnly, extern_class, extern_methods,
    rc::{Allocated, Retained},
    runtime::{AnyObject, NSObject, NSObjectProtocol, ProtocolObject},
};
use objc2_foundation::{NSError, NSRect, NSString, NSURL, NSURLRequest};
use objc2_ui_kit::{UIResponder, UIView};
use objc2_web_kit::{WKNavigation, WKNavigationDelegate, WKUIDelegate, WKWebViewConfiguration};

extern_class!(
    #[unsafe(super(UIView, UIResponder, NSObject))]
    #[thread_kind = MainThreadOnly]
    pub(crate) struct WKWebView;
);
objc2::extern_conformance!(
    unsafe impl NSObjectProtocol for WKWebView {}
);
impl WKWebView {
    extern_methods!(
        #[unsafe(method(initWithFrame:configuration:))]
        #[unsafe(method_family = init)]
        pub(crate) unsafe fn initWithFrame_configuration(
            this: Allocated<Self>,
            frame: NSRect,
            configuration: &WKWebViewConfiguration,
        ) -> Retained<Self>;
        #[unsafe(method(configuration))]
        #[unsafe(method_family = none)]
        pub(crate) unsafe fn configuration(&self) -> Retained<WKWebViewConfiguration>;
        #[unsafe(method(setNavigationDelegate:))]
        #[unsafe(method_family = none)]
        pub(crate) unsafe fn setNavigationDelegate(
            &self,
            delegate: Option<&ProtocolObject<dyn WKNavigationDelegate>>,
        );
        #[unsafe(method(setUIDelegate:))]
        #[unsafe(method_family = none)]
        pub(crate) unsafe fn setUIDelegate(
            &self,
            delegate: Option<&ProtocolObject<dyn WKUIDelegate>>,
        );
        #[unsafe(method(loadRequest:))]
        #[unsafe(method_family = none)]
        pub(crate) unsafe fn loadRequest(
            &self,
            request: &NSURLRequest,
        ) -> Option<Retained<WKNavigation>>;
        #[unsafe(method(loadHTMLString:baseURL:))]
        #[unsafe(method_family = none)]
        pub(crate) unsafe fn loadHTMLString_baseURL(
            &self,
            html: &NSString,
            base: Option<&NSURL>,
        ) -> Option<Retained<WKNavigation>>;
        #[unsafe(method(URL))]
        #[unsafe(method_family = none)]
        pub(crate) unsafe fn URL(&self) -> Option<Retained<NSURL>>;
        #[unsafe(method(canGoBack))]
        #[unsafe(method_family = none)]
        pub(crate) unsafe fn canGoBack(&self) -> bool;
        #[unsafe(method(canGoForward))]
        #[unsafe(method_family = none)]
        pub(crate) unsafe fn canGoForward(&self) -> bool;
        #[unsafe(method(goBack))]
        #[unsafe(method_family = none)]
        pub(crate) unsafe fn goBack(&self) -> Option<Retained<WKNavigation>>;
        #[unsafe(method(goForward))]
        #[unsafe(method_family = none)]
        pub(crate) unsafe fn goForward(&self) -> Option<Retained<WKNavigation>>;
        #[unsafe(method(reload))]
        #[unsafe(method_family = none)]
        pub(crate) unsafe fn reload(&self) -> Option<Retained<WKNavigation>>;
        #[unsafe(method(stopLoading))]
        #[unsafe(method_family = none)]
        pub(crate) unsafe fn stopLoading(&self);
        #[unsafe(method(customUserAgent))]
        #[unsafe(method_family = none)]
        pub(crate) unsafe fn customUserAgent(&self) -> Option<Retained<NSString>>;
        #[unsafe(method(setCustomUserAgent:))]
        #[unsafe(method_family = none)]
        pub(crate) unsafe fn setCustomUserAgent(&self, value: Option<&NSString>);
        #[unsafe(method(evaluateJavaScript:completionHandler:))]
        #[unsafe(method_family = none)]
        pub(crate) unsafe fn evaluateJavaScript_completionHandler(
            &self,
            source: &NSString,
            callback: Option<&DynBlock<dyn Fn(*mut AnyObject, *mut NSError)>>,
        );
    );
}
