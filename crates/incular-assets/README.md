# incular-assets

## Architecture and support

| Contract | Status |
| --- | --- |
| Ownership | Font identities, shared font bytes, asset bundles and manifest metadata. |
| API class | application; re-exports and path overrides follow the [architecture contract](https://github.com/FabortLabs/incular/blob/master/system-design/ARCHITECTURE.md). |
| Support | Asset bundles and manifest metadata; raster decoding belongs to `incular-image`. |

Font handles, asset bundles (Flutter's `AssetBundle`: in-memory,
directory-backed, caching, and network bundles over an application-supplied
fetcher, since this crate takes no HTTP client) and future non-raster resource foundations for
Incular. Raster
image identities, decoding, and caching live in the dedicated `incular-image`
crate, so renderers and widgets can depend on images without pulling in future
asset categories.

`AssetManifest` reads the native binary or web JSON/base64 manifest through
the bundle, lists logical keys, and materializes resolution variants on demand.
`CachingAssetBundle` shares the decoded manifest among simultaneous callers
and evicts it with the corresponding structured asset.

## The files of an app

`app_asset_bundle` is what an app ships with: the files and fonts that
`Incular.toml` lists under `[assets]` and `[fonts]`, by default all of
`assets/`. It is also the root bundle, unless the app sets another.

- `AppFiles` finds the files in the app's source directory. `cargo incular`
  packages them, and an app started with `cargo run` reads them in place
  through `AppFiles::into_bundle`, by the same rules.
- A package holds each file under its key in `incular_assets/`, with
  `AssetManifest.bin` and `IncularAssets.json`, the list of fonts and preloaded
  files. `open_packaged` finds it from the executable.
- The Android and browser hosts read their packages themselves and call
  `set_app_asset_bundle`.

`load_font` keeps a font's bytes for as long as the app runs. Packages map the
file, so only the parts in use take memory.

## Typed assets and alternate paths

Use `load_typed::<FontBytes>(key)` on a `&dyn AssetBundle` to retain the
bundle's shared buffer. Use `load_typed_async::<FontBytes>(key).await` for
callback-based transports. Both decode on the calling thread. Applications
can implement `TypedAsset` for their own formats. Use the cached structured
data methods when multiple consumers should share one parsed value.

`PathOverrideBundle::new(bundle).with_override("logo", "preview/logo")`
routes one exact key in a shared bundle. Mappings apply once. Aliases share
the target's cached values and eviction. To cache a remapped manifest, put
`CachingAssetBundle` around the override bundle.
