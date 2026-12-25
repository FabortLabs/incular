//! Ply's Snake example, ported to Incular's native retained renderer.
//!
//! Run from the Incular workspace: cargo run -p incular-snake-example
//! Reference: TheRedDeveloper/ply-website, interactive-examples/src/examples/snake.rs

use incular::time::{SystemTime, UNIX_EPOCH};
use std::{cell::Cell, rc::Rc, time::Duration};

use incular::prelude::*;

pub(crate) mod game;
pub(crate) mod view;

#[path = "../tests/support/mod.rs"]
pub(crate) mod example_support;
#[path = "tests/simulations.rs"]
pub(crate) mod simulations;

use game::{Dir, Game, TICK_MILLIS};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let manual_clock = simulations::enabled();
    let seed = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos() as u64;
    let initial = if manual_clock {
        simulations::initial_game()
    } else {
        Game::new(seed)
    };

    // Keep state, focus identity, and the timer gate OUTSIDE the builder.
    // Signal reads subscribe the builder; completions mutate it on the UI
    // thread. An async task never owns or accesses a non-Send Signal.
    let game = Signal::new(initial);
    let tick_pending = Rc::new(Cell::new(false));
    let focus = FocusNode::new();
    let options = WindowOptions {
        initial_logical_size: Size::new(800.0, 680.0),
        ..WindowOptions::new("Snake - Incular")
    };

    let app = Application::new_with_options(options, move |cx| -> Widget {
        let root: Widget = {
            let snapshot = game.get();
            if !manual_clock && snapshot.is_playing() && !tick_pending.replace(true) {
                let after_tick = game.clone();
                let pending = tick_pending.clone();
                let _ = cx.spawn_into(
                    async {
                        incular::runtime::sleep(Duration::from_millis(TICK_MILLIS)).await;
                    },
                    move |result, _runtime| {
                        pending.set(false);
                        match result {
                            Ok(()) => after_tick.update(Game::tick),
                            Err(error) => eprintln!("Snake timer stopped: {error:?}"),
                        }
                    },
                );
            }

            let keyboard_game = game.clone();
            let swiped = game.clone();
            let tapped = game.clone();
            let page = GestureDetector::new(view::root(snapshot, cx.viewport()))
                .on_pan_update(move |details| {
                    if let Some(direction) = swipe(details.delta) {
                        swiped.update(|game| game.set_dir(direction));
                    }
                })
                .on_tap(move || restart(&tapped));
            KeyboardListener::new(page)
                .focus_node(focus.clone())
                .autofocus(true)
                .on_key(move |event| {
                    if simulations::handle_step(manual_clock, &keyboard_game, &event) {
                        return true;
                    }
                    handle_key(&keyboard_game, &event)
                })
                .into()
        };
        Directionality::new(TextDirection::Ltr, root).into()
    })?;

    example_support::spawn_if_requested(app.simulation(), simulations::run);
    incular::run(app)?;
    Ok(())
}

pub(crate) fn handle_key(game: &Signal<Game>, event: &KeyboardEvent) -> bool {
    if event.state != KeyState::Down || event.repeat {
        return false;
    }
    let direction = match event.code {
        Code::ArrowUp | Code::KeyW => Some(Dir::Up),
        Code::ArrowDown | Code::KeyS => Some(Dir::Down),
        Code::ArrowLeft | Code::KeyA => Some(Dir::Left),
        Code::ArrowRight | Code::KeyD => Some(Dir::Right),
        _ => None,
    };
    if let Some(direction) = direction {
        game.update(|game| game.set_dir(direction));
        return true;
    }
    if event.code == Code::Space {
        restart(game);
        return true;
    }
    false
}

/// Starts over once the game has ended.
fn restart(game: &Signal<Game>) {
    if !game.get().is_playing() {
        game.update(Game::restart);
    }
}

/// The direction of a finger that moved by `delta`, unless it barely moved.
pub(crate) fn swipe(delta: Offset) -> Option<Dir> {
    if delta.x.abs().max(delta.y.abs()) < 3.0 {
        return None;
    }
    Some(if delta.x.abs() > delta.y.abs() {
        if delta.x > 0.0 { Dir::Right } else { Dir::Left }
    } else if delta.y > 0.0 {
        Dir::Down
    } else {
        Dir::Up
    })
}
