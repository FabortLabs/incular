//! Opens real native windows and checks what the window system made of them:
//! dialogs, satellites, popups, tooltips, content sizing and fullscreen.
//!
//! Unit tests cover the decisions. This covers the parts only a window
//! system can answer, and runs in CI for the systems at hand there. It
//! exits with 1 when a check fails, and takes about ten seconds.
//!
//! ```text
//! cargo run -p incular-window-harness
//! ```

#[cfg(target_os = "macos")]
mod native_view;

use std::{
    cell::RefCell,
    process::ExitCode,
    rc::Rc,
    sync::{Arc, Mutex, PoisonError},
    time::{Duration, Instant},
};

use incular::{
    platform::PhysicalSize,
    prelude::{WindowPositionerAnchor as Anchor, *},
    wgpu::{GpuDevice, GpuTexture, GpuTextureSource, external_texture},
};

const TICK: Duration = Duration::from_millis(50);
/// How long the window system gets to do what a step asked for.
const PATIENCE: Duration = Duration::from_secs(4);
/// How long something that must stay as it is gets watched.
const QUIET: Duration = Duration::from_millis(600);
/// Rounding between logical and physical pixels.
const SLACK: f32 = 2.0;

const ANCHOR: Rect = Rect {
    origin: Offset { x: 40.0, y: 60.0 },
    size: Size {
        width: 80.0,
        height: 24.0,
    },
};
const CONTENT: Size = Size {
    width: 240.0,
    height: 120.0,
};

thread_local! {
    static HARNESS: RefCell<Option<Harness>> = const { RefCell::new(None) };
}

type Act = Box<dyn FnOnce(&mut Windows)>;
type Check = Box<dyn FnMut(&mut Windows) -> Result<(), String>>;

struct Step {
    name: &'static str,
    act: Option<Act>,
    check: Check,
    /// The check has to hold for all of [`QUIET`] instead of once.
    lasting: bool,
}

struct Harness {
    windows: Windows,
    steps: std::vec::IntoIter<Step>,
    current: Option<(Step, Instant)>,
    failures: u32,
    finished: bool,
}

/// The windows the steps share, by role.
struct Windows {
    opener: WindowOpener,
    main: WindowHandle,
    dialog: Option<WindowHandle>,
    tools: Option<WindowHandle>,
    popup: Option<WindowHandle>,
    tooltip: Option<WindowHandle>,
    other: Option<WindowHandle>,
    /// What an earlier step saw.
    seen: WindowObservedState,
    offset: Offset,
    closed: Rc<RefCell<Vec<WindowId>>>,
    devices: Devices,
    texture: TextureRegistration,
}

const TEXTURE: u64 = 1;

/// A texture source without a texture, which learns what device draws it.
#[derive(Clone, Default)]
struct Devices(Arc<Mutex<Option<GpuDevice>>>);

impl Devices {
    fn current(&self) -> Option<GpuDevice> {
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    fn set(&self, gpu: Option<GpuDevice>) {
        *self.0.lock().unwrap_or_else(PoisonError::into_inner) = gpu;
    }
}

impl GpuTextureSource for Devices {
    fn texture(&self, gpu: &GpuDevice, _: PhysicalSize) -> Option<GpuTexture> {
        self.set(Some(gpu.clone()));
        None
    }

    fn release(&self, _: &GpuDevice) {
        self.set(None);
    }
}

impl Windows {
    fn open(&self, options: WindowOptions) -> WindowHandle {
        let color = Color::rgba(90, 120, 200, 255);
        let window = self
            .opener
            .open_window(
                options,
                ColoredBox::new(color, SizedBox::from_size(CONTENT)).into(),
            )
            .expect("the window options are valid");
        let (id, closed) = (window.id(), self.closed.clone());
        self.opener.set_window_delegate(
            id,
            WindowDelegate::new().on_destroyed(move || closed.borrow_mut().push(id)),
        );
        window
    }

    fn is_closed(&self, window: &Option<WindowHandle>) -> bool {
        window
            .as_ref()
            .is_some_and(|window| self.closed.borrow().contains(&window.id()))
    }
}

fn get(window: &Option<WindowHandle>) -> &WindowHandle {
    window.as_ref().expect("an earlier step opened the window")
}

fn frame(window: &WindowHandle) -> Result<(PhysicalScreenPosition, [f32; 2]), String> {
    let state = window.observed_state();
    if state.visible == Some(false) {
        return Err("the window is hidden".into());
    }
    let (Some(origin), Some(size)) = (state.outer_position, state.outer_size) else {
        return Err("the window system reports no frame".into());
    };
    Ok((origin, [size.width as f32, size.height as f32]))
}

fn scale(window: &WindowHandle) -> f32 {
    window
        .current_display()
        .map_or(1.0, |display| display.scale_factor as f32)
}

fn near(what: &str, actual: [f32; 2], expected: [f32; 2], slack: f32) -> Result<(), String> {
    if (0..2).all(|axis| (actual[axis] - expected[axis]).abs() <= slack) {
        Ok(())
    } else {
        Err(format!("{what} is {actual:?} instead of {expected:?}"))
    }
}

fn offset(window: &WindowHandle) -> Result<[f32; 2], String> {
    window
        .offset_from_parent()
        .map(|offset| [offset.x, offset.y])
        .ok_or_else(|| "the window has no offset from its parent".into())
}

fn move_by(window: &WindowHandle, x: i32, y: i32) {
    if let Some(origin) = window.observed_state().outer_position {
        let _ = window.set_outer_position(PhysicalScreenPosition::new(origin.x + x, origin.y + y));
    }
}

fn ensure(condition: bool, otherwise: &str) -> Result<(), String> {
    condition.then_some(()).ok_or_else(|| otherwise.to_owned())
}

fn step(
    name: &'static str,
    act: impl FnOnce(&mut Windows) + 'static,
    check: impl FnMut(&mut Windows) -> Result<(), String> + 'static,
) -> Step {
    Step {
        name,
        act: Some(Box::new(act)),
        check: Box::new(check),
        lasting: false,
    }
}

fn lasting(
    name: &'static str,
    act: impl FnOnce(&mut Windows) + 'static,
    check: impl FnMut(&mut Windows) -> Result<(), String> + 'static,
) -> Step {
    Step {
        lasting: true,
        ..step(name, act, check)
    }
}

fn below_left() -> WindowPositioner {
    WindowPositioner::default()
        .parent_anchor(Anchor::BottomLeft)
        .child_anchor(Anchor::TopLeft)
}

fn all_steps() -> Vec<Step> {
    let steps = steps();
    #[cfg(target_os = "macos")]
    let steps = native_view::steps().into_iter().chain(steps).collect();
    steps
}

fn steps() -> Vec<Step> {
    vec![
        step("the main window shows", |_| {}, {
            // A window manager may still move a window it just mapped,
            // and what opens next is placed beside it.
            let mut settled = None;
            move |w| {
                let now = frame(&w.main)?;
                let (since, _) = settled
                    .take_if(|(_, last)| *last == now)
                    .unwrap_or_else(|| (Instant::now(), now));
                settled = Some((since, now));
                if since.elapsed() < Duration::from_millis(300) {
                    return Err("the main window has not settled".to_owned());
                }
                Ok(())
            }
        }),
        step(
            "a dialog opens centered on its parent",
            |w| {
                let options = WindowOptions {
                    initial_logical_size: Size::new(300.0, 160.0),
                    ..WindowOptions::dialog("Dialog").with_parent(w.main.id())
                };
                w.dialog = Some(w.open(options));
            },
            |w| {
                let (origin, size) = frame(get(&w.dialog))?;
                let (parent, extent) = frame(&w.main)?;
                // A macOS dialog is a sheet, which hangs from the title bar.
                let center = |origin: i32, size: f32| origin as f32 + size / 2.0;
                let mut actual = [center(origin.x, size[0]), center(origin.y, size[1])];
                let expected = [center(parent.x, extent[0]), center(parent.y, extent[1])];
                if cfg!(target_os = "macos") {
                    actual[1] = expected[1];
                }
                // Window managers may count their frames in later.
                let slack = if cfg!(target_os = "linux") {
                    40.0
                } else {
                    SLACK
                };
                near("the dialog's center", actual, expected, slack)
            },
        ),
        step(
            "a dialog closes",
            |w| {
                let _ = get(&w.dialog).close();
            },
            |w| ensure(w.is_closed(&w.dialog), "the dialog is open"),
        ),
        step(
            "a shrink-wrapped dialog takes its content's size",
            |w| {
                let options = WindowOptions {
                    decorations: false,
                    ..WindowOptions::dialog("Sized")
                        .with_parent(w.main.id())
                        .shrink_wrap()
                };
                w.dialog = Some(w.open(options));
            },
            |w| {
                let window = get(&w.dialog);
                let (_, size) = frame(window)?;
                let scale = scale(window);
                let expected = [CONTENT.width * scale, CONTENT.height * scale];
                near("the dialog's size", size, expected, SLACK)
            },
        ),
        step(
            "a satellite opens beside its parent",
            |w| {
                let _ = get(&w.dialog).close();
                let options = WindowOptions {
                    initial_logical_size: Size::new(160.0, 120.0),
                    ..WindowOptions::satellite(
                        "Tools",
                        w.main.id(),
                        WindowPositioner::default()
                            .parent_anchor(Anchor::TopRight)
                            .child_anchor(Anchor::TopLeft),
                    )
                };
                w.tools = Some(w.open(options));
            },
            |w| {
                let (origin, _) = frame(get(&w.tools))?;
                let (parent, size) = frame(&w.main)?;
                let slack = if cfg!(target_os = "linux") {
                    40.0
                } else {
                    SLACK
                };
                near(
                    "the satellite's corner",
                    [origin.x as f32, origin.y as f32],
                    [parent.x as f32 + size[0], parent.y as f32],
                    slack,
                )?;
                let [x, y] = offset(get(&w.tools))?;
                w.offset = Offset::new(x, y);
                w.seen = get(&w.tools).observed_state();
                Ok(())
            },
        ),
        step(
            "a satellite follows its parent",
            |w| move_by(&w.main, -40, 30),
            |w| {
                let Some(before) = w.seen.outer_position else {
                    return Err("the satellite never opened".into());
                };
                let (now, _) = frame(get(&w.tools))?;
                near(
                    "the satellite's corner",
                    [now.x as f32, now.y as f32],
                    [before.x as f32 - 40.0, before.y as f32 + 30.0],
                    SLACK,
                )?;
                let expected = [w.offset.x, w.offset.y];
                near("the offset", offset(get(&w.tools))?, expected, SLACK)
            },
        ),
        step(
            "a satellite may be moved to another place beside its parent",
            // Its own move has to be told apart from following.
            |w| {
                std::thread::sleep(Duration::from_millis(250));
                move_by(get(&w.tools), 20, 50);
            },
            |w| {
                let scale = scale(&w.main);
                near(
                    "the offset",
                    offset(get(&w.tools))?,
                    [w.offset.x + 20.0 / scale, w.offset.y + 50.0 / scale],
                    SLACK,
                )
            },
        ),
        step(
            "a satellite keeps the place it was moved to",
            |w| {
                let [x, y] = offset(get(&w.tools)).unwrap_or_default();
                w.offset = Offset::new(x, y);
                w.seen = w.main.observed_state();
                move_by(&w.main, 40, -30);
            },
            |w| {
                ensure(
                    w.main.observed_state().outer_position != w.seen.outer_position,
                    "the main window did not move",
                )?;
                let expected = [w.offset.x, w.offset.y];
                near("the offset", offset(get(&w.tools))?, expected, SLACK)
            },
        ),
        step(
            "a satellite outlives its parent once it has another",
            |w| {
                let options = WindowOptions {
                    initial_logical_size: Size::new(260.0, 200.0),
                    ..WindowOptions::new("Other")
                };
                w.other = Some(w.open(options));
                let (tools, other) = (get(&w.tools).clone(), get(&w.other).id());
                w.seen = tools.observed_state();
                let _ = tools.set_parent(other);
            },
            |w| {
                frame(get(&w.other))?;
                ensure(
                    get(&w.tools).observed_state().outer_position == w.seen.outer_position,
                    "changing its parent moved the satellite",
                )
            },
        ),
        step(
            "a window takes its satellites with it",
            |w| {
                let _ = get(&w.other).close();
            },
            |w| {
                ensure(
                    w.is_closed(&w.other) && w.is_closed(&w.tools),
                    "a window is left",
                )
            },
        ),
        step(
            "a popup opens at its anchor, the size of its content",
            |w| {
                let _ = w.main.request_focus();
                w.popup = Some(w.open(WindowOptions::popup(w.main.id(), ANCHOR, below_left())));
            },
            |w| {
                let window = get(&w.popup);
                let (_, size) = frame(window)?;
                let scale = scale(window);
                let expected = [CONTENT.width * scale, CONTENT.height * scale];
                near("the popup's size", size, expected, SLACK)?;
                let expected = [ANCHOR.origin.x, ANCHOR.origin.y + ANCHOR.size.height];
                near("the popup's offset", offset(window)?, expected, SLACK)
            },
        ),
        lasting(
            "a popup stays open beside its active parent",
            |_| {},
            |w| ensure(!w.is_closed(&w.popup), "the popup closed"),
        ),
        step(
            "a popup moves to another place",
            |w| {
                let anchor = Rect::from_origin_size(Offset::new(90.0, 100.0), ANCHOR.size);
                let _ = get(&w.popup).set_placement(WindowPlacement::at(anchor, below_left()));
            },
            |w| {
                near(
                    "the popup's offset",
                    offset(get(&w.popup))?,
                    [90.0, 124.0],
                    SLACK,
                )
            },
        ),
        step(
            "a popup closes when another window becomes active",
            |w| {
                w.other = Some(w.open(WindowOptions::new("Other")));
            },
            |w| ensure(w.is_closed(&w.popup), "the popup is open"),
        ),
        step(
            "a tooltip opens at its anchor",
            |w| {
                let _ = get(&w.other).close();
                w.tooltip = Some(w.open(WindowOptions::tooltip(w.main.id(), ANCHOR, below_left())));
            },
            |w| {
                let expected = [ANCHOR.origin.x, ANCHOR.origin.y + ANCHOR.size.height];
                frame(get(&w.tooltip))?;
                near(
                    "the tooltip's offset",
                    offset(get(&w.tooltip))?,
                    expected,
                    SLACK,
                )
            },
        ),
        step(
            "a tooltip closes when its parent is resized",
            |w| {
                let _ = w.main.request_logical_size(Size::new(560.0, 420.0));
            },
            |w| ensure(w.is_closed(&w.tooltip), "the tooltip is open"),
        ),
        step(
            "a window fills the display it is asked to",
            |w| {
                let target = w
                    .main
                    .primary_display()
                    .or_else(|| w.main.displays().into_iter().next())
                    .map_or(Fullscreen::Borderless, |display| {
                        Fullscreen::BorderlessOn(display.id)
                    });
                let _ = w.main.set_fullscreen(Some(target));
            },
            |w| {
                let state = w.main.observed_state();
                ensure(
                    state.fullscreen == Some(true),
                    "the window is not fullscreen",
                )?;
                let display = w
                    .main
                    .current_display()
                    .ok_or("the window has no display")?;
                let size = state.outer_size.ok_or("the window has no size")?;
                near(
                    "the window's size",
                    [size.width as f32, size.height as f32],
                    [
                        display.physical_size.width as f32,
                        display.physical_size.height as f32,
                    ],
                    SLACK,
                )
            },
        ),
        step(
            "a window leaves fullscreen",
            |w| {
                let _ = w.main.set_fullscreen(None);
            },
            |w| {
                ensure(
                    w.main.observed_state().fullscreen == Some(false),
                    "the window is fullscreen",
                )
            },
        ),
        step(
            "a window opens to lose its device with the others",
            |w| {
                let options = WindowOptions {
                    initial_logical_size: Size::new(300.0, 160.0),
                    ..WindowOptions::dialog("Dialog").with_parent(w.main.id())
                };
                w.dialog = Some(w.open(options));
                w.texture.mark_frame_available();
            },
            |w| {
                frame(get(&w.dialog))?;
                ensure(w.devices.current().is_some(), "the texture was not drawn")
            },
        ),
        step(
            "windows draw with a new GPU device after a loss",
            |w| {
                if let Some(gpu) = w.devices.current() {
                    gpu.lose();
                }
                w.texture.mark_frame_available();
            },
            |w| {
                let gpu = w.devices.current().ok_or("no device draws")?;
                ensure(!gpu.is_lost(), "the lost device draws")?;
                ensure(!w.is_closed(&w.dialog), "the dialog closed")
            },
        ),
    ]
}

impl Harness {
    /// Advances the current step. Returns `false` once all are done.
    /// Closes every window, which ends the application.
    fn close(&self) {
        let windows = &self.windows;
        for window in [
            &windows.dialog,
            &windows.tools,
            &windows.popup,
            &windows.tooltip,
            &windows.other,
        ]
        .into_iter()
        .flatten()
        {
            let _ = window.close();
        }
        let _ = windows.main.close();
    }

    fn turn(&mut self) -> bool {
        let Some((mut step, since)) = self.current.take() else {
            let Some(mut step) = self.steps.next() else {
                return false;
            };
            if let Some(act) = step.act.take() {
                act(&mut self.windows);
            }
            self.current = Some((step, Instant::now()));
            return true;
        };
        let elapsed = since.elapsed();
        let result = (step.check)(&mut self.windows);
        let settled = match &result {
            Ok(()) => !step.lasting || elapsed >= QUIET,
            Err(_) => step.lasting || elapsed >= PATIENCE,
        };
        if !settled {
            self.current = Some((step, since));
            return true;
        }
        match result {
            Ok(()) => println!("ok    {} ({} ms)", step.name, elapsed.as_millis()),
            Err(problem) => {
                self.failures += 1;
                println!("FAIL  {}: {problem}", step.name);
            }
        }
        true
    }
}

fn main() -> ExitCode {
    let opener = Rc::new(RefCell::new(None));
    let dispatcher = Rc::new(RefCell::new(None));
    let options = WindowOptions {
        initial_logical_size: Size::new(480.0, 360.0),
        ..WindowOptions::new("Window harness")
    };
    let textures = TextureRegistry::new();
    let texture = textures.register(TEXTURE).expect("a free texture ID");
    let devices = Devices::default();
    texture.set_external_texture(external_texture(devices.clone()));
    let app = Application::new_with_options(options, {
        let (opener, dispatcher) = (opener.clone(), dispatcher.clone());
        move |context| {
            opener.replace(context.window_opener());
            dispatcher.replace(Some(context.dispatcher()));
            let background = Color::rgba(240, 242, 246, 255);
            textures.scope(ColoredBox::new(background, Texture::new(TEXTURE)))
        }
    })
    .expect("the harness builds");
    let main = app
        .window_handle(app.primary_window())
        .expect("the main window is open");
    HARNESS.set(Some(Harness {
        windows: Windows {
            opener: opener.take().expect("the main window was built"),
            main,
            dialog: None,
            tools: None,
            popup: None,
            tooltip: None,
            other: None,
            seen: WindowObservedState::default(),
            offset: Offset::ZERO,
            closed: Rc::default(),
            devices,
            texture,
        },
        steps: all_steps().into_iter(),
        current: None,
        failures: 0,
        finished: false,
    }));
    let dispatcher = dispatcher.take().expect("the main window was built");
    std::thread::spawn(move || {
        loop {
            std::thread::sleep(TICK);
            dispatcher.dispatch(|_| {
                HARNESS.with_borrow_mut(|harness| {
                    let harness = harness.as_mut().expect("the harness is set up");
                    if !harness.finished && !harness.turn() {
                        harness.finished = true;
                        harness.close();
                    }
                });
            });
        }
    });
    match incular::run(app) {
        Ok(()) => {
            let (finished, failures) = HARNESS.with_borrow(|harness| {
                let harness = harness.as_ref().expect("the harness is set up");
                (harness.finished, harness.failures)
            });
            if !finished {
                println!("FAIL  the application stopped early");
            }
            println!("{failures} failed");
            ExitCode::from(u8::from(!finished || failures > 0))
        }
        Err(error) => {
            println!("FAIL  {error}");
            ExitCode::FAILURE
        }
    }
}
