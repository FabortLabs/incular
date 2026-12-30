//! Camera2, which `dev.incular.camera` talks to in Kotlin. It draws to the
//! surface of a [`FrameReader`], so the frames never pass through Java.

use crate::{
    Camera, CameraCapabilities, CameraInfo, CameraOptions, CameraRequest, Facing, Photo,
    handle::{Command, Control, Opened},
    output::Output,
};
use incular_android::native::{activity, with_env};
use incular_platform::{
    CapabilitySupport::Supported,
    PhysicalSize,
    device::{DeviceError, DeviceReply, on_ui_thread, post_to_ui_thread, spawn},
    permissions::{self, Permission},
};
use incular_video::{FrameReader, Rotation};
use jni::{
    Env, NativeMethod, jni_sig, jni_str, native_method,
    objects::{JByteArray, JClass, JFloatArray, JObject, JObjectArray, JString, JValue},
    refs::Global,
    sys::{jint, jlong},
};
use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    ops::RangeInclusive,
    sync::{
        Arc,
        atomic::{AtomicI32, Ordering},
    },
};

pub(crate) const CAPABILITIES: CameraCapabilities = CameraCapabilities {
    open: Supported,
    torch: Supported,
    full_size_photos: Supported,
};

/// What `Cameras.nativeFailed` tells; 0 is that there is no such camera.
const BUSY: jint = 1;
const REFUSED: jint = 2;

/// A camera between the app and Kotlin, on the main thread.
struct Entry {
    /// Until it has opened.
    opening: Option<(DeviceReply<Camera>, CameraInfo, Traits)>,
    output: Output,
    /// How far to turn its frames, in degrees.
    rotation: Arc<AtomicI32>,
    /// Keeps the surface that Android draws to.
    _reader: FrameReader,
}

thread_local! {
    static CLASS: RefCell<Option<Global<JClass<'static>>>> = const { RefCell::new(None) };
    static CAMERAS: RefCell<HashMap<jlong, Entry>> = RefCell::default();
    /// The photos that were asked for, each with its camera.
    static PHOTOS: RefCell<HashMap<jlong, (jlong, DeviceReply<Photo>)>> = RefCell::default();
    static NEXT: Cell<jlong> = const { Cell::new(0) };
}

pub(crate) fn answer(request: CameraRequest) {
    match request {
        CameraRequest::List { reply } => post_to_ui_thread(move || reply.send(cameras())),
        // The future of `spawn` only says when the work ended.
        CameraRequest::Open { options, reply } => drop(spawn(async move {
            let allowed = permissions::request(Permission::Camera).await;
            match allowed.and_then(|status| status.require(Permission::Camera)) {
                Ok(()) => post_to_ui_thread(move || open(&options, reply)),
                Err(error) => reply.send(Err(error)),
            }
            Ok(())
        })),
    }
}

/// Runs `work` with the current activity and the Kotlin class. Main thread.
fn with_class<T>(
    work: impl for<'local> FnOnce(
        &mut Env<'local>,
        &JClass<'static>,
        &JObject<'local>,
    ) -> jni::errors::Result<T>,
) -> Result<T, DeviceError> {
    with_env(|env| {
        let Some(activity) = activity(env)? else {
            return Ok(None);
        };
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
        work(env, &class, &activity).map(Some)
    })?
    .ok_or(DeviceError::Unavailable)
}

#[allow(deprecated, reason = "code that jni's `native_method!` writes")]
fn load(env: &mut Env<'_>) -> jni::errors::Result<Global<JClass<'static>>> {
    const METHODS: [NativeMethod<'static>; 4] = [
        native_method! {
            static fn native_opened(camera: jlong),
            fn = native_opened,
        },
        native_method! {
            static fn native_failed(camera: jlong, reason: jint, message: JString),
            fn = native_failed,
        },
        native_method! {
            static fn native_turned(camera: jlong, degrees: jint),
            fn = native_turned,
        },
        native_method! {
            static fn native_photo(photo: jlong, jpeg: jbyte[]),
            fn = native_photo,
        },
    ];
    let class = env.load_class(jni_str!("dev.incular.camera.Cameras"))?;
    // SAFETY: all are static methods of the class, with these signatures.
    unsafe { env.register_native_methods(&class, &METHODS)? };
    env.new_global_ref(&class)
}

/// What `Cameras.describe` found out about a camera.
#[derive(Clone)]
struct Traits {
    facing: Option<Facing>,
    has_torch: bool,
    zoom: RangeInclusive<f32>,
    size: PhysicalSize,
}

fn describe(id: &str, wanted: PhysicalSize) -> Result<Traits, DeviceError> {
    let side = |length: u32| jint::try_from(length).unwrap_or(jint::MAX);
    with_class(|env, class, activity| {
        let id = env.new_string(id)?;
        let found = env
            .call_static_method(
                class,
                jni_str!("describe"),
                jni_sig!("(Landroid/content/Context;Ljava/lang/String;II)[F"),
                &[
                    JValue::Object(activity),
                    JValue::Object(&id),
                    JValue::Int(side(wanted.width)),
                    JValue::Int(side(wanted.height)),
                ],
            )?
            .l()?;
        let found = env.cast_local::<JFloatArray>(found)?;
        let mut traits = [0.; 6];
        found.get_region(env, 0, &mut traits)?;
        let [facing, torch, least_zoom, most_zoom, width, height] = traits;
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "small whole numbers"
        )]
        Ok(Traits {
            // `CameraMetadata.LENS_FACING_*`.
            facing: match facing as i32 {
                0 => Some(Facing::Front),
                1 => Some(Facing::Back),
                _ => None,
            },
            has_torch: torch != 0.,
            zoom: least_zoom..=most_zoom.max(least_zoom),
            size: PhysicalSize::new(width as u32, height as u32),
        })
    })
}

/// Android has no names for them.
fn cameras() -> Result<Vec<CameraInfo>, DeviceError> {
    let ids = with_class(|env, class, activity| {
        let ids = env
            .call_static_method(
                class,
                jni_str!("list"),
                jni_sig!("(Landroid/content/Context;)[Ljava/lang/String;"),
                &[JValue::Object(activity)],
            )?
            .l()?;
        let ids = env.cast_local::<JObjectArray<JString>>(ids)?;
        (0..ids.len(env)?)
            .map(|index| ids.get_element(env, index)?.try_to_string(env))
            .collect::<jni::errors::Result<Vec<String>>>()
    })?;
    let mut cameras: Vec<CameraInfo> = ids
        .into_iter()
        .filter_map(|id| {
            let facing = describe(&id, PhysicalSize::new(1, 1)).ok()?.facing;
            Some(match facing {
                Some(Facing::Back) => CameraInfo::new(id, "Back camera").with_facing(Facing::Back),
                Some(Facing::Front) => {
                    CameraInfo::new(id, "Front camera").with_facing(Facing::Front)
                }
                None => CameraInfo::new(id, "External camera"),
            })
        })
        .collect();
    cameras.sort_by_key(|camera| match camera.facing() {
        Some(Facing::Back) => 0,
        Some(Facing::Front) => 1,
        None => 2,
    });
    Ok(cameras)
}

fn open(options: &CameraOptions, reply: DeviceReply<Camera>) {
    let prepared = cameras().and_then(|cameras| {
        let info = options.choose(cameras).ok_or(DeviceError::Unavailable)?;
        let traits = describe(info.id(), options.size)?;
        let output = Output::new();
        let rotation = Arc::new(AtomicI32::new(0));
        let reader = FrameReader::camera(traits.size, {
            let (output, rotation) = (output.clone(), rotation.clone());
            move |frame| {
                let turn = Rotation::from_degrees(rotation.load(Ordering::Relaxed));
                output.show(frame.with_rotation(turn));
            }
        })?;
        Ok((info, traits, output, rotation, reader))
    });
    let (info, traits, output, rotation, reader) = match prepared {
        Ok(prepared) => prepared,
        Err(error) => return reply.send(Err(error)),
    };
    let window = match reader.window() {
        Ok(window) => window,
        Err(error) => return reply.send(Err(error)),
    };
    let id = NEXT.replace(NEXT.get() + 1);
    let camera_id = info.id().to_owned();
    let size = traits.size;
    let entry = Entry {
        opening: Some((reply, info, traits)),
        output,
        rotation,
        _reader: reader,
    };
    // First, because Kotlin may answer at once.
    CAMERAS.with_borrow_mut(|cameras| cameras.insert(id, entry));
    let started = with_class(|env, class, activity| {
        let camera_id = env.new_string(&camera_id)?;
        // SAFETY: the environment is this thread's, and the result is a local
        // reference of it.
        let surface = unsafe {
            let surface = window.to_surface(env.get_raw().cast());
            JObject::from_raw(env, surface.cast())
        };
        env.call_static_method(
            class,
            jni_str!("open"),
            jni_sig!("(Landroid/content/Context;JLjava/lang/String;Landroid/view/Surface;III)V"),
            &[
                JValue::Object(activity),
                JValue::Long(id),
                JValue::Object(&camera_id),
                JValue::Object(&surface),
                JValue::Int(size.width.cast_signed()),
                JValue::Int(size.height.cast_signed()),
                JValue::Int(jint::try_from(options.frame_rate).unwrap_or(jint::MAX)),
            ],
        )?;
        Ok(())
    });
    if let Err(error) = started {
        fail(id, error);
    }
}

/// Turns the camera off when the app drops it.
struct Close(jlong);

impl Drop for Close {
    fn drop(&mut self) {
        let id = self.0;
        post_to_ui_thread(move || close(id));
    }
}

impl Control for Close {
    fn run(&self, command: Command) {
        run(self.0, command);
    }
}

fn close(id: jlong) {
    let known = CAMERAS.with_borrow_mut(|cameras| cameras.remove(&id));
    if known.is_none() {
        // It has stopped by itself.
        return;
    }
    // The dropped replies answer that the camera has stopped.
    let photos = PHOTOS.with_borrow_mut(|photos| {
        let of_this = photos.extract_if(|_, (camera, _)| *camera == id);
        of_this.collect::<Vec<_>>()
    });
    drop(photos);
    let closed = with_env(|env| {
        let class = CLASS.with_borrow(|class| {
            class
                .as_ref()
                .map(|class| env.new_global_ref(class))
                .transpose()
        })?;
        if let Some(class) = class {
            env.call_static_method(
                &class,
                jni_str!("close"),
                jni_sig!("(J)V"),
                &[JValue::Long(id)],
            )?;
        }
        Ok(())
    });
    if let Err(error) = closed {
        tracing::warn!("cannot close the camera: {error}");
    }
}

fn run(id: jlong, command: Command) {
    match command {
        // The answer comes from `spawn`, so the futures can go.
        Command::Torch(on, reply) => drop(spawn(async move {
            let set = on_ui_thread(move || {
                with_class(|env, class, _activity| {
                    env.call_static_method(
                        class,
                        jni_str!("setTorch"),
                        jni_sig!("(JZ)V"),
                        &[JValue::Long(id), JValue::Bool(on)],
                    )?;
                    Ok(())
                })
            });
            reply.send(set.await);
            Ok(())
        })),
        Command::Zoom(factor, reply) => drop(spawn(async move {
            let set = on_ui_thread(move || {
                with_class(|env, class, _activity| {
                    env.call_static_method(
                        class,
                        jni_str!("setZoom"),
                        jni_sig!("(JF)V"),
                        &[JValue::Long(id), JValue::Float(factor)],
                    )?;
                    Ok(())
                })
            });
            reply.send(set.await);
            Ok(())
        })),
        Command::Photo(reply) => post_to_ui_thread(move || take_photo(id, reply)),
    }
}

fn take_photo(id: jlong, reply: DeviceReply<Photo>) {
    let photo = NEXT.replace(NEXT.get() + 1);
    // First, because Kotlin may answer at once.
    PHOTOS.with_borrow_mut(|photos| photos.insert(photo, (id, reply)));
    let asked = with_class(|env, class, _activity| {
        env.call_static_method(
            class,
            jni_str!("takePhoto"),
            jni_sig!("(JJ)V"),
            &[JValue::Long(id), JValue::Long(photo)],
        )?;
        Ok(())
    });
    if let Err(error) = asked {
        finish_photo(photo, Err(error));
    }
}

fn finish_photo(photo: jlong, result: Result<Photo, DeviceError>) {
    let reply = PHOTOS.with_borrow_mut(|photos| photos.remove(&photo));
    if let Some((_, reply)) = reply {
        reply.send(result);
    }
}

fn fail(id: jlong, error: DeviceError) {
    let entry = CAMERAS.with_borrow_mut(|cameras| cameras.remove(&id));
    let Some(entry) = entry else {
        return;
    };
    match entry.opening {
        Some((reply, ..)) => reply.send(Err(error)),
        None => entry.output.fail(error),
    }
}

fn native_opened<'local>(
    _env: &mut Env<'local>,
    _class: JClass<'local>,
    camera: jlong,
) -> jni::errors::Result<()> {
    let opened = CAMERAS.with_borrow_mut(|cameras| {
        let entry = cameras.get_mut(&camera)?;
        Some((entry.opening.take()?, entry.output.clone()))
    });
    let Some(((reply, info, traits), output)) = opened else {
        return Ok(());
    };
    let opened = Opened {
        info,
        has_torch: traits.has_torch,
        takes_photos: true,
        zoom: Some(traits.zoom),
        control: Box::new(Close(camera)),
    };
    reply.send(Ok(Camera::new(opened, output)));
    Ok(())
}

fn native_failed<'local>(
    env: &mut Env<'local>,
    _class: JClass<'local>,
    camera: jlong,
    reason: jint,
    message: JString<'local>,
) -> jni::errors::Result<()> {
    // It has failed, whether or not the text can be read.
    let message = message.try_to_string(env).unwrap_or_default();
    tracing::warn!("the camera stopped: {message}");
    fail(
        camera,
        match reason {
            BUSY => DeviceError::Busy,
            REFUSED => DeviceError::PermissionDenied {
                permission: Permission::Camera,
                can_ask_again: false,
            },
            _ => DeviceError::Unavailable,
        },
    );
    Ok(())
}

fn native_turned<'local>(
    _env: &mut Env<'local>,
    _class: JClass<'local>,
    camera: jlong,
    degrees: jint,
) -> jni::errors::Result<()> {
    CAMERAS.with_borrow(|cameras| {
        if let Some(entry) = cameras.get(&camera) {
            entry.rotation.store(degrees, Ordering::Relaxed);
        }
    });
    Ok(())
}

fn native_photo<'local>(
    env: &mut Env<'local>,
    _class: JClass<'local>,
    photo: jlong,
    jpeg: JByteArray<'local>,
) -> jni::errors::Result<()> {
    let result = if jpeg.is_null() {
        Err(DeviceError::Unavailable)
    } else {
        Ok(Photo::new(env.convert_byte_array(&jpeg)?))
    };
    finish_photo(photo, result);
    Ok(())
}
