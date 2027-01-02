//! The screens of `benchmarks/tokens`, mounted as an application would, so
//! that the counted code is code that works.

use std::time::{Duration, Instant};

use incular::material_prelude::*;

#[path = "../../../benchmarks/tokens/incular/chat.rs"]
mod chat;
#[path = "../../../benchmarks/tokens/incular/dashboard.rs"]
mod dashboard;
#[path = "../../../benchmarks/tokens/incular/list_details.rs"]
mod list_details;
#[path = "../../../benchmarks/tokens/incular/media.rs"]
mod media;
#[path = "../../../benchmarks/tokens/incular/onboarding.rs"]
mod onboarding;
#[path = "../../../benchmarks/tokens/incular/profile_form.rs"]
mod profile_form;
#[path = "../../../benchmarks/tokens/incular/search.rs"]
mod search;
#[path = "../../../benchmarks/tokens/incular/settings.rs"]
mod settings;
#[path = "../../../benchmarks/tokens/incular/sign_in.rs"]
mod sign_in;
#[path = "../../../benchmarks/tokens/incular/tabs.rs"]
mod tabs;

/// Lays a screen out as on a phone and as on a desktop.
fn show(screen: impl Fn() -> Widget + 'static) {
    let screen = std::rc::Rc::new(screen);
    for size in [Size::new(400., 800.), Size::new(1200., 800.)] {
        let screen = screen.clone();
        let mut app =
            Application::new(move |_cx| MaterialApp::new(screen()).into()).expect("mounts");
        let window = app.primary_window();
        app.run_window_frame_at(window, Constraints::tight(size), Instant::now())
            .expect("lays out");
    }
}

#[test]
fn chat_shows() {
    let message = |text: &str, mine| chat::Message {
        text: text.into(),
        time: "10:30".into(),
        mine,
    };
    let messages = vec![message("Lunch?", false), message("Yes", true)];
    show(move || chat::chat("Grace", messages.clone(), || "10:31".into()));
}

#[test]
fn dashboard_shows() {
    show(|| {
        Builder::new(|cx| {
            let stat = |label: &str, change| dashboard::Stat {
                label: label.into(),
                value: "128".into(),
                change,
                icon: Icons::SHOPPING_CART,
            };
            let activity = dashboard::Activity {
                title: "Order 7".into(),
                detail: "Paid".into(),
                time: "10:30".into(),
            };
            dashboard::dashboard(
                cx,
                &[stat("Orders", 4.5), stat("Returns", -1.0)],
                &[("Mon".into(), 3), ("Tue".into(), 0)],
                &[activity],
                || {},
            )
        })
        .into()
    });
}

#[test]
fn list_details_shows() {
    let contact = list_details::Contact {
        name: "Ada".into(),
        role: "Engineer".into(),
        email: "ada@example.com".into(),
        phone: "555 0100".into(),
    };
    show(move || list_details::list_details([contact.clone()].into(), |_| {}));
}

#[test]
fn media_shows() {
    let track = media::Track {
        title: "Notes".into(),
        artist: "Ada".into(),
        cover: "cover.png".into(),
        duration: Duration::from_secs(95),
    };
    show(move || media::media_player(track.clone(), || {}, || {}));
}

#[test]
fn onboarding_shows() {
    show(|| onboarding::onboarding(|| {}));
}

#[test]
fn profile_form_shows() {
    show(|| profile_form::profile_form(profile_form::Profile::default(), |_| {}));
}

#[test]
fn search_shows() {
    show(|| search::city_search(vec!["Oslo".into(), "Pune".into()], |_| {}));
}

#[test]
fn settings_shows() {
    show(|| settings::settings(|| {}, || {}, || {}));
}

#[test]
fn sign_in_shows() {
    show(|| {
        let request = sign_in::SignInRequest::new(|_| async { Ok(()) });
        sign_in::sign_in(request, || {})
    });
}

#[test]
fn tabs_shows() {
    show(|| tabs::home_tabs(|| {}));
}
