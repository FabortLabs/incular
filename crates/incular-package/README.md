# incular-package

| Contract | Status |
| --- | --- |
| Ownership | What a package says about itself, and the signed feed of updates, shared by `cargo incular` and the updater. |
| Support | Windows, macOS and Linux. |
| API class | backend; apps use `incular::updates`. |

`cargo incular` writes both of these and `incular-updater` reads them, so their
form is in one place:

- `PackageInfo` is `incular-package.json`, which every package holds: the app's
  id and version, the kind of package, and where updates come from.
- `Feed` is the list of releases and when it was signed. On the web it is an envelope,
  `{"signed": "<the feed as JSON text>", "signatures": ["<base64>"]}`.
  `Feed::open` is the only way to read one, and it checks an Ed25519 signature
  first. The signature covers `incular update feed v1`, a line break and the text.

`Digest` is the SHA-256 that the feed gives for each package. Signatures and
digests come from `ring`, which `rustls` brings anyway.
