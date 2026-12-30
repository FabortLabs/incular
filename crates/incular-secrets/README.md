# incular-secrets

| Contract | Status |
| --- | --- |
| Ownership | Small secrets in the store that each system has for them, with fakes for tests. |
| Support | Android 8.0+, iOS, macOS, Windows, and Linux with a Secret Service. The web without protection by the system, over HTTPS. |
| API class | application; reached as `incular::secrets`. |

Keeps tokens, passwords and keys with the same calls on Android, iOS, macOS,
Windows, Linux and the web. Apps reach it as `incular::secrets` with the
`secrets` feature of `incular`.

```rust
use incular_platform::device::DeviceError;
use incular_secrets::Secrets;

async fn keep_login(token: &str) -> Result<Option<String>, DeviceError> {
    let secrets = Secrets::open("com.example.app");
    secrets.set("token", token).await?;
    secrets.get("token").await
}
```

| System | Keeps the value | Who holds the key |
| --- | --- | --- |
| Android | a file outside backups, AES-GCM | the Android Keystore, in hardware where there is some |
| iOS | the app's keychain, on this device only | the system |
| macOS | the user's login keychain | the system |
| Windows | a file, through `CryptProtectData` | the user's account |
| Linux | the default collection of the Secret Service | the keyring program |
| Web | IndexedDB, AES-GCM | the browser, which uses it for any script of the page |

The Credential Manager of Windows takes only 2,560 bytes, too few for some
tokens, so the Windows half writes files.

A value whose key is gone reads as `None`. The Android Keystore and
`CryptProtectData` lose keys in rare cases, and nothing brings them back.

## Inside

- `system` is one file per platform. It answers the requests that a
  `DeviceHost` of `incular-platform` passes on, or that a test's `fake` answers.
- `queue` answers one request after the other. A `set` that nobody awaits comes
  before the `get` after it.
- `android/` is the Kotlin half, which `cargo incular` adds to the app.
- `src/secrets.js` is the web half. Its key is made with `extractable: false`.

The unit tests play the Secret Service over a socket, so they need no keyring.
The `secrets` example saves, reads and removes a value when it starts, on every
system.
