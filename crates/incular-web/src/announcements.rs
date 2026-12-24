//! Announcements through live regions, as in Flutter's web engine.

use std::cell::Cell;

use incular_platform::Assertiveness;
use wasm_bindgen::{JsCast as _, closure::Closure};

/// How long a message stays in the page for a reader to pick up.
const DURATION_MS: i32 = 300;

const STYLE: &str = "position:fixed;overflow:hidden;transform:translate(-99999px,-99999px);\
     width:1px;height:1px;";

thread_local! {
    static REGIONS: Option<Regions> = Regions::create();
}

struct Regions {
    polite: web_sys::HtmlElement,
    assertive: web_sys::HtmlElement,
    /// VoiceOver says nothing if a text comes twice, so every other message
    /// ends with a space.
    appends_space: Cell<bool>,
}

impl Regions {
    fn create() -> Option<Self> {
        let document = web_sys::window()?.document()?;
        let body = document.body()?;
        let region = |live: &str| {
            let element = document.create_element("div").ok()?;
            element.set_attribute("aria-live", live).ok()?;
            element.set_attribute("style", STYLE).ok()?;
            body.append_child(&element).ok()?;
            element.dyn_into::<web_sys::HtmlElement>().ok()
        };
        Some(Self {
            polite: region("polite")?,
            assertive: region("assertive")?,
            appends_space: Cell::new(false),
        })
    }
}

/// Creates the live regions. A reader only watches those it saw while they
/// were empty.
pub(crate) fn prepare() {
    REGIONS.with(|_| {});
}

pub(crate) fn announce(message: &str, assertiveness: Assertiveness) {
    if message.is_empty() {
        return;
    }
    REGIONS.with(|regions| {
        let Some(regions) = regions else {
            return;
        };
        let region = match assertiveness {
            Assertiveness::Polite => &regions.polite,
            Assertiveness::Assertive => &regions.assertive,
        }
        .clone();
        let mut text = message.to_owned();
        if regions.appends_space.replace(!regions.appends_space.get()) {
            text.push('\u{a0}');
        }
        // A reader ignores what is outside of a modal dialog.
        let modal = topmost_modal();
        if let Some(modal) = &modal {
            let _ = modal.append_child(&region);
        }
        // With the next event, so that VoiceOver first says the button that
        // was pressed.
        after(0, {
            let region = region.clone();
            move || region.set_text_content(Some(&text))
        });
        after(DURATION_MS, move || {
            region.set_text_content(None);
            if modal.is_some()
                && let Some(body) = web_sys::window()
                    .and_then(|window| window.document())
                    .and_then(|document| document.body())
            {
                let _ = body.append_child(&region);
            }
        });
    });
}

fn topmost_modal() -> Option<web_sys::Element> {
    let dialogs = web_sys::window()?
        .document()?
        .query_selector_all("[aria-modal=\"true\"]")
        .ok()?;
    let last = dialogs.length().checked_sub(1)?;
    dialogs.get(last)?.dyn_into().ok()
}

fn after(milliseconds: i32, run: impl FnOnce() + 'static) {
    if let Some(window) = web_sys::window() {
        let callback = Closure::once_into_js(run);
        let _ = window.set_timeout_with_callback_and_timeout_and_arguments_0(
            callback.unchecked_ref(),
            milliseconds,
        );
    }
}
