package dev.incular.webview

import android.content.Context
import android.graphics.Bitmap
import android.net.Uri
import android.os.Handler
import android.os.Looper
import android.webkit.*
import androidx.webkit.WebViewCompat
import androidx.webkit.WebViewFeature
import dev.incular.PlatformView
import dev.incular.PlatformViewFactory
import org.json.JSONArray
import org.json.JSONObject

class WebViewFactory : PlatformViewFactory {
    override fun create(context: Context, viewId: Long, params: ByteArray): PlatformView =
        WebViews.create(context, JSONObject(params.toString(Charsets.UTF_8)))
}

object WebViews {
    private val main = Handler(Looper.getMainLooper())
    private val open = HashMap<Long, OwnedWebView>()
    @JvmStatic external fun native_open(token: Long, bridge: Boolean): Long
    @JvmStatic external fun native_ready(token: Long, generation: Long)
    @JvmStatic external fun native_close(token: Long, generation: Long)
    @JvmStatic external fun native_complete(token: Long, generation: Long, request: Long, error: Int, result: String)
    @JvmStatic external fun native_event(token: Long, generation: Long, kind: Int, value: String)
    @JvmStatic external fun native_message(token: Long, generation: Long, origin: String, frame: Boolean, body: String)

    internal fun create(context: Context, config: JSONObject): PlatformView {
        val token = config.getLong("token")
        check(token !in open) { "web view already mounted" }
        val view = OwnedWebView(context, config)
        try {
            open[token] = view
            view.ready()
            return view
        } catch (error: Throwable) {
            open.remove(token)
            view.dispose()
            throw error
        }
    }
    @JvmStatic fun command(token: Long, generation: Long, request: Long, encoded: String) {
        main.post {
            val view = open[token]
            if (view == null || view.generation != generation) native_complete(token, generation, request, 1, "null")
            else view.command(request, encoded)
        }
    }
    @JvmStatic fun dispose(token: Long) { main.post { open[token]?.dispose() } }
    internal fun remove(token: Long, view: OwnedWebView) {
        if (open[token] === view) open.remove(token)
    }
}

internal class OwnedWebView(context: Context, config: JSONObject) : PlatformView {
    val token = config.getLong("token")
    override val view = WebView(context)
    private val origins = strings(config.getJSONArray("origins")).toSet()
    private val navigation = config.optJSONArray("navigation")?.let(::strings)?.toSet()
    private val bridge = origins.isNotEmpty() && WebViewFeature.isFeatureSupported(WebViewFeature.WEB_MESSAGE_LISTENER)
    val generation: Long
    private var closed = false
    private var chooserSerial = 0L
    private var chooserMultiple = false
    private var chooser: ValueCallback<Array<Uri>>? = null
    private val javascript = config.getBoolean("javascript")

    init {
        generation = WebViews.native_open(token, bridge)
        if (generation == 0L) {
            view.destroy()
            error("web view unavailable")
        }
        try {
            configure()
        } catch (error: Throwable) {
            dispose()
            throw error
        }
    }

    private fun configure() {
        val settings = view.settings
        settings.javaScriptEnabled = javascript
        settings.allowFileAccess = false
        settings.allowContentAccess = false
        settings.mixedContentMode = WebSettings.MIXED_CONTENT_NEVER_ALLOW
        settings.javaScriptCanOpenWindowsAutomatically = false
        settings.setSupportMultipleWindows(false)
        CookieManager.getInstance().setAcceptThirdPartyCookies(view, false)
        if (bridge) {
            WebViewCompat.addWebMessageListener(view, "incular", origins) { _, message, sourceOrigin, isMainFrame, _ ->
                if (!closed && isMainFrame && message.type == androidx.webkit.WebMessageCompat.TYPE_STRING) {
                    val body = message.data ?: return@addWebMessageListener
                    if (body.length <= 65536) WebViews.native_message(token, generation, sourceOrigin.toString(), true, body)
                }
            }
        }
        view.webViewClient = object : WebViewClient() {
            override fun shouldOverrideUrlLoading(view: WebView, request: WebResourceRequest): Boolean {
                if (!request.isForMainFrame) return !http(request.url.toString())
                val blocked = !allowed(request.url.toString())
                if (blocked) event(2, "")
                return blocked
            }
            override fun onPageStarted(view: WebView, url: String, favicon: Bitmap?) {
                val oldChooser = chooser
                chooser = null
                oldChooser?.onReceiveValue(null)
                if (url == "about:blank") return
                if (!allowed(url)) {
                    view.stopLoading()
                    event(2, "")
                } else event(0, url)
            }
            override fun onReceivedError(view: WebView, request: WebResourceRequest, error: WebResourceError) {
                if (request.isForMainFrame) event(5, "")
            }
            override fun onReceivedHttpError(view: WebView, request: WebResourceRequest, errorResponse: WebResourceResponse) {
                if (request.isForMainFrame) event(5, "")
            }
            override fun onPageFinished(view: WebView, url: String) {
                if (allowed(url)) event(1, url)
                PlatformViewFactory.backAvailabilityChanged()
            }
            override fun doUpdateVisitedHistory(view: WebView, url: String, isReload: Boolean) {
                PlatformViewFactory.backAvailabilityChanged()
            }
        }
        view.setDownloadListener { url, _, _, mime, _ ->
            if (allowed(url)) event(3, JSONObject().put("url", url).put("mime", mime ?: "").toString())
        }
        view.webChromeClient = object : WebChromeClient() {
            override fun onShowFileChooser(webView: WebView, callback: ValueCallback<Array<Uri>>, params: FileChooserParams): Boolean {
                chooser?.onReceiveValue(null)
                chooser = callback
                chooserSerial++
                chooserMultiple = params.mode == FileChooserParams.MODE_OPEN_MULTIPLE
                event(4, JSONObject().put("request", chooserSerial).put("accept_types", JSONArray(params.acceptTypes.take(32))).put("multiple", chooserMultiple).toString())
                return true
            }
        }
    }

    fun ready() = WebViews.native_ready(token, generation)
    private fun event(kind: Int, value: String) {
        if (!closed && value.length <= 65536) WebViews.native_event(token, generation, kind, value)
    }
    private fun reply(request: Long, result: String = "null", error: Int = 0) {
        if (!closed) WebViews.native_complete(token, generation, request, error, if (result.length <= 393216) result else "null")
    }
    fun command(request: Long, encoded: String) {
        if (closed) return
        try {
            val cmd = JSONObject(encoded)
            when (cmd.getString("op")) {
                "load_url" -> {
                    val url = cmd.getString("value")
                    if (!allowed(url)) reply(request, error = 3)
                    else { view.loadUrl(url); reply(request) }
                }
                "load_html" -> { view.loadDataWithBaseURL("about:blank", cmd.getString("value"), "text/html", "UTF-8", "about:blank"); reply(request) }
                "back" -> if (view.canGoBack()) { view.goBack(); reply(request) } else reply(request, error = 1)
                "forward" -> if (view.canGoForward()) { view.goForward(); reply(request) } else reply(request, error = 1)
                "can_back" -> reply(request, view.canGoBack().toString())
                "can_forward" -> reply(request, view.canGoForward().toString())
                "reload" -> { view.reload(); reply(request) }
                "evaluate" -> {
                    if (!javascript) reply(request, error = 2)
                    else {
                        // Android alone maps JS exceptions and undefined to
                        // indistinguishable null. Return an explicit envelope.
                        val script = JSONObject.quote(cmd.getString("value"))
                        val wrapped = "(function(){try{return JSON.stringify({ok:true,value:JSON.stringify((0,eval)($script))||'null'});}catch(e){return JSON.stringify({ok:false});}})()"
                        view.evaluateJavascript(wrapped) { result ->
                            try {
                                val envelope = JSONObject(JSONArray("[" + result + "]").getString(0))
                                if (envelope.optBoolean("ok")) reply(request, JSONObject.quote(envelope.getString("value")))
                                else reply(request, error = 3)
                            } catch (_: Exception) { reply(request, error = 3) }
                        }
                    }
                }
                "cookies" -> {
                    val url = cmd.getString("value")
                    if (!allowed(url)) reply(request, error = 3)
                    else reply(request, JSONObject.quote(CookieManager.getInstance().getCookie(url) ?: ""))
                }
                "set_cookie" -> {
                    val args = cmd.getJSONObject("value")
                    if (!allowed(args.getString("url"))) reply(request, error = 3)
                    else CookieManager.getInstance().setCookie(args.getString("url"), args.getString("cookie")) { ok -> reply(request, error = if (ok) 0 else 3) }
                }
                "user_agent" -> reply(request, JSONObject.quote(view.settings.userAgentString))
                "set_user_agent" -> { view.settings.userAgentString = cmd.getString("value"); reply(request) }
                "file_chooser" -> {
                    val args = cmd.getJSONObject("value")
                    val id = args.getJSONObject("request")
                    val callback = chooser
                    if (callback == null || id.getLong("generation") != generation || id.getLong("serial") != chooserSerial) reply(request, error = 1)
                    else {
                        val values = args.optJSONArray("uris")?.let(::strings)?.map(Uri::parse)?.toTypedArray()
                        if (values?.any { it.scheme != "content" } == true || (!chooserMultiple && (values?.size ?: 0) > 1)) reply(request, error = 3)
                        else { chooser = null; callback.onReceiveValue(values); reply(request) }
                    }
                }
                else -> reply(request, error = 2)
            }
        } catch (_: Exception) { reply(request, error = 3) }
    }
    override fun canHandleBack(): Boolean = !closed && view.canGoBack()
    override fun handleBack(): Boolean {
        if (!canHandleBack()) return false
        view.goBack()
        return true
    }
    override fun dispose() {
        if (closed) return
        closed = true
        WebViews.remove(token, this)
        chooser?.onReceiveValue(null)
        chooser = null
        if (bridge) WebViewCompat.removeWebMessageListener(view, "incular")
        view.stopLoading()
        (view.parent as? android.view.ViewGroup)?.removeView(view)
        view.destroy()
        PlatformViewFactory.backAvailabilityChanged()
        WebViews.native_close(token, generation)
    }
    private fun allowed(value: String): Boolean {
        if (!http(value)) return false
        val uri = Uri.parse(value)
        val protocol = uri.scheme!!.lowercase()
        val host = uri.host!!.lowercase()
        val port = uri.port
        val origin = "$protocol://$host" + if (port == -1 || protocol == "https" && port == 443 || protocol == "http" && port == 80) "" else ":$port"
        return navigation == null || origin in navigation
    }
    private fun http(value: String): Boolean {
        if (value.length > 8192 || value.any { it.isISOControl() }) return false
        val uri = Uri.parse(value)
        return (uri.scheme == "http" || uri.scheme == "https") && uri.host != null && uri.userInfo == null
    }
}
private fun strings(array: JSONArray): List<String> = (0 until array.length()).map { array.getString(it) }
