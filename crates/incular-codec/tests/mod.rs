//! Integration tests of `incular-codec`, compiled into the workspace test
//! binary (`crates/incular-tests`). Every `*.rs` file in this directory is
//! listed here; `crates/incular-tests/tests/registration.rs` fails when one is
//! missing.

#[path = "codec.rs"]
mod codec;

#[path = "round_trip.rs"]
mod round_trip;
