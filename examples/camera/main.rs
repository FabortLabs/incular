//! The device's camera: a preview that stays on the GPU, photos, zoom and the
//! light, with the same code on phones, computers and the web.
use incular::{
    camera::{self, Camera, CameraOptions, Facing, Photo},
    device::DeviceError,
    material::{FilledButton, OutlinedButton},
    prelude::*,
    reactive::{Action, ActionError, ActionState},
};
use ui::Ui;

#[path = "../tests/support/mod.rs"]
pub(crate) mod example_support;
#[path = "tests/simulations.rs"]
pub(crate) mod simulations;
#[path = "../ui/mod.rs"]
mod ui;

/// Opens the camera it is told, or with `None` only lets go of the last one.
type Power = Action<Option<CameraOptions>, Option<Camera>, DeviceError>;
type Shutter = Action<Camera, Photo, DeviceError>;

type Demo = (Power, Shutter);
thread_local! {
    static DEMO: std::cell::RefCell<Option<Demo>> = const { std::cell::RefCell::new(None) };
    static SHOT: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

fn demo_open(power: &Power, shutter: &Shutter) {
    if DEMO.with_borrow(Option::is_some) {
        return;
    }
    power.mount();
    shutter.mount();
    DEMO.set(Some((power.clone(), shutter.clone())));
    incular::device::post_to_ui_thread(|| {
        DEMO.with_borrow(|demo| {
            let _ = demo
                .as_ref()
                .unwrap()
                .0
                .dispatch(Some(CameraOptions::new()));
        });
    });
}

fn demo_photo(camera: &Camera) {
    if SHOT.replace(true) {
        return;
    }
    let camera = camera.clone();
    drop(incular::device::spawn(async move {
        let mut frames = camera.frames();
        for index in 0..20 {
            let frame = frames.try_next().await?.ok_or(DeviceError::Stopped)?;
            tracing_line(&format!(
                "CAMERA frame {index}: {frame:?} size {:?}",
                frame.size()
            ));
            if index == 5 {
                let zoomed = camera.set_zoom(2.0).await;
                tracing_line(&format!("CAMERA zoom {:?} {zoomed:?}", camera.zoom_range()));
            }
            if index == 10 {
                let read = frame.read().await.map(|pixels| pixels.to_luma().len());
                tracing_line(&format!("CAMERA read {read:?}"));
            }
        }
        if camera.has_torch() {
            let torch = camera.set_torch(true).await;
            tracing_line(&format!("CAMERA torch {torch:?}"));
        }
        let shot = camera.clone();
        incular::device::on_ui_thread(move || {
            DEMO.with_borrow(|demo| {
                let _ = demo.as_ref().unwrap().1.dispatch(shot);
            });
            Ok(())
        })
        .await
    }));
}

fn tracing_line(line: &str) {
    tracing::warn!("{line}");
}

fn main() {
    let power = Power::new(|options: Option<CameraOptions>| async move {
        match options {
            Some(options) => camera::open_with(options).await.map(Some),
            None => Ok(None),
        }
    });
    let shutter = Shutter::new(|camera: Camera| async move {
        let photo = camera.photo().await;
        tracing_line(&format!("CAMERA photo {:?} bytes", photo.as_ref().map(|photo| photo.jpeg().len())));
        photo
    });

    let mut options = WindowOptions::new("Camera");
    options.initial_logical_size = Size::new(800.0, 740.0);
    let app = Application::new_with_options(options, move |cx| {
        let ui = Ui::new(cx);
        demo_open(&power, &shutter);
        ui.page(
            "Camera",
            "What the device sees, and photos of it.",
            [
                preview(&ui, &power, &shutter),
                last_photo(&ui, &shutter.state()),
            ],
        )
    })
    .expect("valid application");
    example_support::spawn_if_requested(app.simulation(), simulations::run);
    incular::run(app).expect("native camera application");
}

fn preview(ui: &Ui, power: &Power, shutter: &Shutter) -> Widget {
    let (picture, controls): (Widget, Widget) = match power.state() {
        ActionState::Ready(Some(camera)) => {
            demo_photo(&camera);
            let picture = camera.view().fit(BoxFit::Cover);
            (picture.into(), controls(ui, &camera, power, shutter))
        }
        state => {
            let note = match &state {
                ActionState::Loading => "Opening the camera".into(),
                ActionState::Error(ActionError::Operation(error)) => error.to_string(),
                ActionState::Error(ActionError::Runtime(_)) => "The camera did not answer".into(),
                ActionState::Idle | ActionState::Ready(_) => "The camera is off".into(),
            };
            let turn_on = button("Turn on", power, Some(CameraOptions::new()));
            (Center::new(ui.muted(note)).into(), ui.flow([turn_on]))
        }
    };
    ui.section(
        "Preview",
        "Frames go from the camera to the screen without rebuilding a widget.",
        ui.stack([
            SizedBox::new()
                .height(300.0)
                .child(ClipRRect::new(8.0, picture))
                .into(),
            controls,
        ]),
    )
}

fn button(label: &str, power: &Power, options: Option<CameraOptions>) -> Widget {
    let power = power.clone();
    OutlinedButton::new(label)
        // Fails only when the window is closing.
        .on_click(move || _ = power.dispatch(options.clone()))
        .into()
}

fn controls(ui: &Ui, camera: &Camera, power: &Power, shutter: &Shutter) -> Widget {
    let (take, taken) = (shutter.clone(), camera.clone());
    let mut controls: Vec<Widget> = vec![
        FilledButton::new("Take a photo")
            .on_click(move || _ = take.dispatch(taken.clone()))
            .into(),
    ];
    let range = camera.zoom_range();
    for factor in [0.5, 1.0, 2.0, 4.0] {
        if range.contains(&factor) {
            let camera = camera.clone();
            let zoom = move || drop(camera.set_zoom(factor));
            let label = format!("{factor}x");
            controls.push(OutlinedButton::new(label).on_click(zoom).into());
        }
    }
    if camera.has_torch() {
        for (label, on) in [("Light on", true), ("Light off", false)] {
            let camera = camera.clone();
            let light = move || drop(camera.set_torch(on));
            controls.push(OutlinedButton::new(label).on_click(light).into());
        }
    }
    if let Some(facing) = camera.info().facing() {
        let other = match facing {
            Facing::Front => CameraOptions::new().back(),
            Facing::Back => CameraOptions::new().front(),
        };
        controls.push(button("Turn around", power, Some(other)));
    }
    controls.push(button("Turn off", power, None));
    controls.push(ui.tag(camera.info().name(), ui::TEAL));
    ui.flow(controls)
}

fn last_photo(ui: &Ui, photo: &ActionState<Photo, DeviceError>) -> Widget {
    let content = match photo {
        ActionState::Idle => ui.muted("None yet").into(),
        ActionState::Loading => ui.muted("Hold still").into(),
        ActionState::Ready(photo) => ui.stack([
            SizedBox::new()
                .height(220.0)
                .child(Image::memory(photo.jpeg()).fit(BoxFit::Contain))
                .into(),
            ui.muted(format!("{} KB of JPEG", photo.jpeg().len() / 1024))
                .into(),
        ]),
        ActionState::Error(ActionError::Operation(error)) => ui.muted(error.to_string()).into(),
        ActionState::Error(ActionError::Runtime(_)) => ui.muted("There is no photo").into(),
    };
    ui.section("Last photo", "A JPEG file, ready to save or send.", content)
}
