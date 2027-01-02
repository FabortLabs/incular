# incular-gamepad

| Contract | Status |
| --- | --- |
| Ownership | Standard game controller snapshots, button edges, and foreground subscription lifetime. |
| Support | Android mapped input devices, Apple extended GameController profiles, Windows Gaming.Input, Linux with runtime SDL2, and browser standard gamepads. Unsupported otherwise. |
| API class | application; reached as incular::gamepads. |

See the game controllers API guide.

Enable the facade's opt-in gamepads feature. Keep the guard returned by
subscribe on the application UI thread (for example, as mounted state).
Multiple guards share a single frame ticker and backend. Dropping the last
one stops polling and releases its native source. Hidden/paused applications
do not poll, and a resumed epoch establishes fresh button baselines.

PadId identifies a connection observed by this session, not persistent
hardware. The frame contains connected pads and observed connect/disconnect
and button transitions. Controls are W3C positional indices, with sticks
right/down positive; no extra framework deadzone. An absent or unreported
control is None. Digital triggers are supported, analog trigger values use
0.5 as the pressed threshold when the native API reports only a value.
First samples, newly subscribed callbacks and resumed observations cannot
produce spurious press events. A press and release entirely between samples
may be missed, like the browser Gamepad API. Controllers absent from a
platform's standard mapping are not guessed. Enumeration is bounded to 32
pads per session.

Linux loads the system SDL2 GameController ABI (2.0.14+, zlib license) when
first needed. SDL2 is not bundled or linked into the executable; the app
gets Unsupported if unavailable. The source owns its SDL subsystem while
active; if the app already initialized SDL, it returns Busy rather than
alter its input queue or lifecycle. On Android, input comes only from the
owned activity and standard gamepad sources. Buttons not yet observed are
unknown, not released. Ordinary key dispatch is unchanged. The optional plugin installs a delegating
Window.Callback on the Java main looper and restores it only if still owned;
apps without the plugin acquire no Activity hooks. On Apple, only
the extended profile is mapped. Windows uses Gaming.Input. Browser policy,
user activation and the available hardware determine which gamepads are
visible; nonstandard layouts are not treated as standard.

Run the deterministic example with cargo run -p incular-gamepad --example standard.
