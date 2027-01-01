//! Phones and browsers: a store or the page's server updates the app. Systems
//! without packages of Incular's are here too.

use crate::{Started, UpdateError, UpdateRequest, UpdatedBy};

/// No update comes from here.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Source {}

pub const fn updated_by() -> UpdatedBy {
    if cfg!(target_arch = "wasm32") {
        UpdatedBy::Browser
    } else if cfg!(any(target_os = "android", target_os = "ios")) {
        UpdatedBy::Store
    } else {
        UpdatedBy::Nobody
    }
}

pub const fn start() -> Started {
    Started::Normally
}

pub const fn confirm() {}

pub const fn current_version() -> Option<String> {
    None
}

pub fn answer(request: UpdateRequest) {
    let error = UpdateError::UpdatedElsewhere(updated_by());
    match request {
        UpdateRequest::Check { reply } => reply.send(Err(error)),
        UpdateRequest::Install { reply, .. } => reply.send(Err(error)),
        UpdateRequest::RollBack { reply } => reply.send(Err(error)),
        // These systems start and stop apps themselves.
        UpdateRequest::Restart => {}
    }
}
