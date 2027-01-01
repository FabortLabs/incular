# incular-updater

| Contract | Status |
| --- | --- |
| Ownership | Self-update of installed desktop apps, with a way back when a version fails. |
| Support | AppImages on Linux, app bundles on macOS and MSIX packages on Windows 10 1809+. Flatpak, stores and browsers update their apps themselves. |
| API class | application; reached as `incular::updates`. |

Lets an app that `cargo incular package` made update itself. Apps reach it as
`incular::updates` with the `updater` feature of `incular`.

```rust,no_run
use incular_updater::{self as updates, UpdateError};

fn main() {
    // First, so that it runs even when the rest of the app cannot.
    updates::start();
    // … make and run the application …
}

async fn update() -> Result<(), UpdateError> {
    if let Some(update) = updates::check().await? {
        update.install().await?;
        updates::restart();
    }
    Ok(())
}
```

The feed's address and the public key are in the package, from `[updates]` in
`Incular.toml`. The guide is `docs/content/docs/api/platform/updates.mdx`.

| Copy of the app | `updated_by()` | `check()` |
| --- | --- | --- |
| AppImage, macOS bundle, MSIX | `App` | asks the feed |
| Flatpak | `Flatpak` | `UpdatedElsewhere` |
| Android, iOS, Microsoft Store | `Store` | `UpdatedElsewhere` |
| Web | `Browser` | `UpdatedElsewhere` |
| `cargo incular run` | `Nobody` | `UpdatedElsewhere` |
| A package without `[updates]` | `Nobody` | `NotConfigured` |

## Inside

- `desktop/mod.rs` is the order of things: what is checked, saved and replaced
  when. `desktop/state.rs` keeps it in one small file between runs, with the path
  of the copy that it is about.
- `desktop/turn.rs` keeps Windows' installer and running copies apart, with two
  lock files. No copy is closed for an installation.
- `desktop/download.rs` is the only part that talks to the web. A package is
  used only after its size and SHA-256 match the signed feed.
- `appimage`, `bundle` and `msix` are the installed app on each system. An
  AppImage is replaced by a rename. A bundle changes places with the new one
  in one step (`renamex_np`), after `codesign` finds the same developer. Windows
  installs an MSIX itself, once a hidden PowerShell has seen the app end.
- A new version is on trial until `confirm`, by itself after ten seconds or when
  the user quits (`at_quit` of `incular-platform`). The third `start` without one puts the saved version back.

The files are in `updates` under the app's id in the user's data directory
(`LocalState` of the package on Windows).

`tests/appimage.rs` updates a stand-in AppImage for real, over a server on the
same computer. `tests/unit` runs the platform-independent half of `bundle` and
`turn` on Linux. `scripts/check-updates.py` updates real packages on each system in CI.

Downloads use the proxy from the environment (`HTTPS_PROXY`) or the settings of
Windows, but not the one in the settings of macOS.
