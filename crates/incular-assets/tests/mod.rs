//! Integration tests of `incular-assets`, compiled into the workspace test binary
//! (`crates/incular-tests`). Every `*.rs` file in this directory is listed
//! here; `crates/incular-tests/tests/registration.rs` fails when one is missing.

#[path = "app_files.rs"]
mod app_files;
#[path = "asset_loading.rs"]
mod asset_loading;
#[path = "bundle.rs"]
mod bundle;
#[path = "flutter350_asset_cache_generation.rs"]
mod flutter350_asset_cache_generation;
#[path = "flutter350_asset_cache_invalidation_parity.rs"]
mod flutter350_asset_cache_invalidation_parity;
#[path = "flutter350_asset_manifest.rs"]
mod flutter350_asset_manifest;
#[path = "flutter350_consolidate_response.rs"]
mod flutter350_consolidate_response;
#[path = "flutter350_license_notices.rs"]
mod flutter350_license_notices;
#[path = "flutter_asset_bundle_parity.rs"]
mod flutter_asset_bundle_parity;
#[path = "network_bundle.rs"]
mod network_bundle;
#[path = "public_api.rs"]
mod public_api;
#[path = "shared_parse_waits.rs"]
mod shared_parse_waits;
