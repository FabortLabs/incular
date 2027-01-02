# incular-webview

| Contract | Status |
| --- | --- |
| Ownership | Embedded web content and its portable controller, with platform-native hosts. |
| Support | Android WebView, Apple WKWebView and sandboxed browser iframes; Windows and Linux report Unsupported. |
| API class | application; reached as `incular::webview`. |

Enable the `webview` feature. Keep the UI-thread `WebViewController` alive
while its widget is mounted, subscribe to events before mounting, then load
content after Ready. A disposed controller cannot be reused. The platform
view sits above the canvas; it is not WGPU texture content.

JavaScript is off by default. Bridge origins are exact HTTP(S) origins;
messages are untrusted strings from the actual main frame. Android uses the
origin-bound WebViewCompat message listener, Apple the WK frame origin, and
web the browser message event's source window and origin. No wildcard or
credential-bearing URLs. Navigation restrictions apply to main-frame
navigation callbacks, not network isolation or a subresource firewall. Android may begin an HTTP request (e.g. form POST) before its navigation callback can stop the page. Native HTTP/TLS policies remain in force.

The default browser iframe has a sandbox and an opaque origin. Set
`trusted_same_origin` only for trusted content: scripts plus same-origin
permission can remove sandbox restrictions on same-origin pages. Restricted
navigation policies cannot be enforced on browser iframes and return
Unsupported. Browser history, cookies, user agent and file chooser
control are unsupported; reload and JavaScript are only accessible for
trusted same-origin documents. Cross-origin frame loads are not proof of
HTTP success. Native Apple uses a nonpersistent web data store; Android
uses the application WebView cookie store with third-party cookies disabled.
No automatic file downloads via the controller. Browser sandbox does not grant downloads. The app decides what to do with download requests and must authorize content URIs (Android) or local file URLs (Apple) before answering the exact chooser ID.
Use capabilities to distinguish unavailable operations; unsupported requests
return typed errors, not empty success. Apple uses scoped nonpersistent cookies and reports download links, attachment responses and non-displayable MIME responses. App-controlled file selection is available on macOS and iOS 18.4+; older iOS uses the system picker and returns Unsupported for app-controlled replies. An opaque HTML load has no bridge origin (except explicitly trusted same-origin browser HTML). Apple does not expose accept-type lists on its open-panel delegate; an empty list means unspecified. Android does not expose a chooser initiator frame to the callback; only explicitly user-selected URIs should be returned.

Run the local-document example: `cargo incular run web -p incular-webview-example` (or `android` / `ios`). On macOS, `cargo run -p incular-webview-example`. Windows and Linux display the typed unsupported error until native hosts are implemented.
