//! Offline example: the OAuth library/app owns state; the host returns only
//! the browser callback. The real OAuth2/PKCE example is in the web-auth docs.
use incular_platform::web_auth::{self, Outcome};
use std::{
    future::Future,
    pin::pin,
    task::{Context, Poll, Waker},
};

fn main() {
    // Synthetic fixture: a real app uses a fresh random OAuth state.
    let _browser = web_auth::fake(|session| {
        session.redirect("example-auth:/callback?code=synthetic-code&state=example-state");
    });
    let answer = web_auth::open(
        "https://issuer.example/authorize?state=example-state",
        "example-auth:/callback",
    );
    let Poll::Ready(Ok(Outcome::Redirect(callback))) =
        pin!(answer).poll(&mut Context::from_waker(Waker::noop()))
    else {
        return;
    };
    let matched = callback
        .query_pairs()
        .any(|(name, value)| name == "state" && value == "example-state");
    // Never print the callback URL or authorization code.
    assert!(matched);
    println!("Browser callback validated");
}
