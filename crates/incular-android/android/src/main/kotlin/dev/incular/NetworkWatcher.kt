package dev.incular

import android.content.Context
import android.net.ConnectivityManager
import android.net.Network
import android.net.NetworkCapabilities

/** Tells `src/shell/network.rs` about the network that the app's connections use. */
internal object NetworkWatcher : ConnectivityManager.NetworkCallback() {
    /** What `kind` in `network.rs` reads, in the order to ask: a VPN has those below it too. */
    private val transports = listOf(
        NetworkCapabilities.TRANSPORT_WIFI to 1,
        NetworkCapabilities.TRANSPORT_ETHERNET to 2,
        NetworkCapabilities.TRANSPORT_CELLULAR to 3,
    )

    /** Any thread, once. Throws if the app may not see the network. */
    @JvmStatic fun watch(context: Context): Boolean {
        val manager = context.getSystemService(ConnectivityManager::class.java) ?: return false
        // Android says nothing while there is no network.
        if (manager.activeNetwork == null) report(null)
        manager.registerDefaultNetworkCallback(this)
        return true
    }

    /** Also follows each `onAvailable`. */
    override fun onCapabilitiesChanged(network: Network, capabilities: NetworkCapabilities) = report(capabilities)

    override fun onLost(network: Network) = report(null)

    private fun report(network: NetworkCapabilities?) {
        if (network?.hasCapability(NetworkCapabilities.NET_CAPABILITY_INTERNET) == true) {
            val kind = transports.firstOrNull { (transport, _) -> network.hasTransport(transport) }
            val isMetered = !network.hasCapability(NetworkCapabilities.NET_CAPABILITY_NOT_METERED)
            IncularNative.nativeNetworkChanged(true, kind?.second ?: 0, isMetered)
        } else {
            IncularNative.nativeNetworkChanged(false, 0, false)
        }
    }
}
