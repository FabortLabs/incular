package dev.incular

import android.content.Context
import android.content.Intent
import android.content.pm.ShortcutInfo
import android.content.pm.ShortcutManager
import android.net.Uri

/** The shortcuts that a long press on the app's icon shows, for `icon.rs`. */
internal object IconShortcuts {
    /**
     * Shows [lines] below the shortcuts of the manifest, each a link, a space and a title. Launchers
     * open a link like any app does. False when Android takes no more for now.
     */
    fun set(context: Context, lines: String): Boolean {
        val manager = context.getSystemService(ShortcutManager::class.java) ?: return false
        val activity = context.packageManager.getLaunchIntentForPackage(context.packageName)?.component
            ?: return false
        val room = manager.maxShortcutCountPerActivity - manager.manifestShortcuts.size
        val shortcuts = lines.lineSequence()
            .filter { it.isNotEmpty() }
            .map { it.split(' ', limit = 2) }
            .distinctBy { (link, _) -> link }
            .take(room.coerceAtLeast(0))
            .mapIndexed { rank, (link, title) ->
                ShortcutInfo.Builder(context, link)
                    .setShortLabel(title)
                    .setRank(rank)
                    .setIntent(Intent(Intent.ACTION_VIEW, Uri.parse(link)).setComponent(activity))
                    .build()
            }
        return manager.setDynamicShortcuts(shortcuts.toList())
    }
}
