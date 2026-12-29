# incular-biometrics

| Contract | Status |
| --- | --- |
| Ownership | Fingerprint and face checks by the system, with fakes for tests. |
| Support | Android 8.0+ (biometrics alone from 9), iOS, macOS, Windows Hello and Linux with fprintd. The web through passkeys, over HTTPS. |
| API class | application; reached as `incular::biometrics`. |

Checks that the device's owner is there, by fingerprint or face, with one call
on Android, iOS, macOS, Windows, Linux and the web. Apps reach it as
`incular::biometrics` with the `biometrics` feature of `incular`.

```rust
use incular_biometrics::{self as biometrics, BiometricError};

async fn open_diary() -> Result<String, BiometricError> {
    biometrics::verify("Open your diary").await?;
    Ok("Dear diary".into())
}
```

`verify` returns `Ok` only when the system recognized the user. A closed
prompt is `BiometricError::Cancelled`, not an empty success, so `?` never lets
anyone past. Dropping the returned `Verification` closes the prompt.

| System | Asks through | Accepts instead |
| --- | --- | --- |
| Android 11+ | `BiometricPrompt` | PIN, pattern or password |
| Android 8 to 10 | the system's lock-screen page; `BiometricPrompt` (9+) for `biometrics_only` | PIN, pattern or password |
| iOS, macOS | `LAContext` | passcode or password |
| Windows | Windows Hello, over the app's window | PIN, always |
| Linux | fprintd, without a prompt of its own | nothing |
| Web | WebAuthn, with a passkey made at the first check | PIN, always |

`VerifyOptions::biometrics_only` refuses the third column. Windows and the web
answer `Unsupported` to it.

This guards a screen. It does not protect a secret: that takes a key which the
system releases only after the check.

## Inside

- `system` is one file per platform. It answers the requests that a
  `DeviceHost` of `incular-platform` passes on, or that a test's `fake` answers.
- `outcome` says what each system's codes mean. It compiles on every host for
  the tests in `tests/unit`.
- `android/` is the Kotlin half, which `cargo incular` adds to the app.

The web half believes the browser, as the others believe their system. It checks
the "user verified" flag of the answer and drops the signature, which only a
server could use. Chromium's DevTools have a virtual authenticator to try it.

To try the Linux half without a reader, run fprintd with libfprint's virtual
device (`FP_VIRTUAL_DEVICE=<socket>`).
