//! `dev.incular.location.Locations` in Kotlin talks to Android; this calls it
//! on the main thread and gets the positions there.

use crate::{LocationRequest, Position, PositionSender};
use incular_android::native::{activity, with_env};
use incular_core::time::{Duration, UNIX_EPOCH};
use incular_platform::{
    CapabilitySupport,
    device::{DeviceError, post_to_ui_thread},
};
use jni::{
    Env, NativeMethod, jni_sig, jni_str, native_method,
    objects::{JClass, JValue},
    refs::Global,
    sys::{jdouble, jlong},
};
use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
};

struct Watch {
    positions: PositionSender,
    limited: bool,
}

thread_local! {
    static CLASS: RefCell<Option<Global<JClass<'static>>>> = const { RefCell::new(None) };
    static WATCHES: RefCell<HashMap<jlong, Watch>> = RefCell::default();
    static NEXT: Cell<jlong> = const { Cell::new(0) };
}

pub(crate) const fn support() -> CapabilitySupport {
    CapabilitySupport::Supported
}

pub(crate) fn start(request: LocationRequest, limited: bool) {
    post_to_ui_thread(move || {
        let LocationRequest {
            options, positions, ..
        } = request;
        let id = NEXT.replace(NEXT.get() + 1);
        positions.on_stop(move || post_to_ui_thread(move || stop(id)));
        // First, because Android may report at once.
        WATCHES.with_borrow_mut(|watches| watches.insert(id, Watch { positions, limited }));
        let started = with_class(|env, class| {
            // The app has one while the user looks at it, and only then may it
            // know the position.
            let Some(activity) = activity(env)? else {
                return Ok(false);
            };
            env.call_static_method(
                class,
                jni_str!("start"),
                jni_sig!("(Landroid/content/Context;JZF)Z"),
                &[
                    JValue::Object(&activity),
                    JValue::Long(id),
                    JValue::Bool(options.is_approximate()),
                    JValue::Float(options.meters() as f32),
                ],
            )?
            .z()
        });
        let error = match started {
            Ok(true) => return,
            Ok(false) => DeviceError::Unavailable,
            Err(error) => error,
        };
        if let Some(watch) = WATCHES.with_borrow_mut(|watches| watches.remove(&id)) {
            watch.positions.fail(error);
        }
    });
}

fn stop(id: jlong) {
    WATCHES.with_borrow_mut(|watches| watches.remove(&id));
    // Fails only if the class did not load, and then nothing runs.
    let _ = with_class(|env, class| {
        env.call_static_method(
            class,
            jni_str!("stop"),
            jni_sig!("(J)V"),
            &[JValue::Long(id)],
        )?;
        Ok(())
    });
}

/// Runs `work` with the Kotlin class. Main thread.
fn with_class<T>(
    work: impl FnOnce(&mut Env<'_>, &JClass<'static>) -> jni::errors::Result<T>,
) -> Result<T, DeviceError> {
    with_env(|env| {
        let known = CLASS.with_borrow(|class| {
            class
                .as_ref()
                .map(|class| env.new_global_ref(class))
                .transpose()
        })?;
        let class = match known {
            Some(class) => class,
            None => {
                let class = load(env)?;
                let kept = env.new_global_ref(&class)?;
                CLASS.set(Some(kept));
                class
            }
        };
        work(env, &class)
    })
}

#[allow(deprecated, reason = "code that jni's `native_method!` writes")]
fn load(env: &mut Env<'_>) -> jni::errors::Result<Global<JClass<'static>>> {
    const METHODS: [NativeMethod<'static>; 1] = [native_method! {
        static fn native_position(
            id: jlong,
            latitude: jdouble,
            longitude: jdouble,
            accuracy: jdouble,
            altitude: jdouble,
            altitude_accuracy: jdouble,
            heading: jdouble,
            speed: jdouble,
            time: jlong,
        ),
        fn = native_position,
    }];
    let class = env.load_class(jni_str!("dev.incular.location.Locations"))?;
    // SAFETY: a static method of the class, with this signature.
    unsafe { env.register_native_methods(&class, &METHODS)? };
    env.new_global_ref(&class)
}

#[allow(
    clippy::too_many_arguments,
    reason = "an object would cost a lookup for each field"
)]
fn native_position<'local>(
    _env: &mut Env<'local>,
    _class: JClass<'local>,
    id: jlong,
    latitude: jdouble,
    longitude: jdouble,
    accuracy: jdouble,
    altitude: jdouble,
    altitude_accuracy: jdouble,
    heading: jdouble,
    speed: jdouble,
    time: jlong,
) -> jni::errors::Result<()> {
    let known = |value: jdouble| value.is_finite().then_some(value);
    let mut position = Position::new(latitude, longitude, accuracy);
    position.altitude = known(altitude);
    position.altitude_accuracy = known(altitude_accuracy);
    position.heading = known(heading);
    position.speed = known(speed);
    position.time = UNIX_EPOCH + Duration::from_millis(time.unsigned_abs());
    WATCHES.with_borrow(|watches| {
        if let Some(watch) = watches.get(&id) {
            position.is_approximate |= watch.limited;
            watch.positions.send(position);
        }
    });
    Ok(())
}
