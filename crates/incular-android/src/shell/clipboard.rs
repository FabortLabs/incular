//! The system clipboard. Kotlin's `SystemClipboard` talks to Android, on any
//! thread.

use crate::native::with_env;
use incular_platform::{
    CapabilitySupport, Clipboard, ClipboardCapabilities, ClipboardError, ClipboardWriteReport,
    DataTransfer, TransferFormat, TransferFormatCapabilities, TransferImage, TransferItem,
    TransferReadRequest, TransferRepresentation,
    clipboard::{BlockingClipboard, Capabilities, install_blocking_host, report_change},
    device::DeviceError,
};
use jni::{
    Env, jni_sig, jni_str,
    objects::{JByteBuffer, JClass, JObject, JObjectArray, JString, JValue},
};
use jni_sys::{JNIEnv, jclass};
use std::path::PathBuf;

/// The numbers `SystemClipboard` knows the formats by.
const FLAGS: [(TransferFormat, i32); 4] = [
    (TransferFormat::PlainText, 1),
    (TransferFormat::Html, 1 << 1),
    (TransferFormat::Rgba8Image, 1 << 2),
    (TransferFormat::Files, 1 << 3),
];

const FORMATS: TransferFormatCapabilities = TransferFormatCapabilities {
    plain_text: CapabilitySupport::Supported,
    html: CapabilitySupport::Supported,
    files: CapabilitySupport::Supported,
    rgba8_image: CapabilitySupport::Supported,
    ..TransferFormatCapabilities::all(CapabilitySupport::Unsupported)
};

pub(super) struct AndroidClipboard;

/// Lets `incular_platform::clipboard` use the clipboard in the background.
/// On the UI thread.
pub(super) fn install() {
    if let Err(error) = prepare() {
        eprintln!("Incular: cannot prepare the clipboard: {error}");
    }
    install_blocking_host(BlockingClipboard {
        capabilities: Capabilities::new(FORMATS),
        open: || Box::new(AndroidClipboard),
        watch: Some(watch),
    });
}

/// Before Android 9 the clipboard's worker could not be the first to ask for it.
fn prepare() -> Result<(), DeviceError> {
    with_env(|env| {
        let (class, context) = system_clipboard(env)?;
        env.call_static_method(
            class,
            jni_str!("prepare"),
            jni_sig!("(Landroid/content/Context;)V"),
            &[JValue::Object(&context)],
        )?;
        Ok(())
    })
}

/// Android tells only the app in front. Kotlin finds out what it missed when it
/// comes back.
fn watch() -> Result<(), DeviceError> {
    let watches = with_env(|env| {
        let (class, context) = system_clipboard(env)?;
        env.call_static_method(
            class,
            jni_str!("watch"),
            jni_sig!("(Landroid/content/Context;)Z"),
            &[JValue::Object(&context)],
        )?
        .z()
    })?;
    if watches {
        Ok(())
    } else {
        Err(DeviceError::Unavailable)
    }
}

pub(super) extern "system" fn native_changed(_env: *mut JNIEnv, _class: jclass) {
    report_change();
}

/// The Kotlin object, and the application context it takes.
fn system_clipboard<'local>(
    env: &mut Env<'local>,
) -> jni::errors::Result<(JClass<'local>, JObject<'local>)> {
    let class = env.load_class(jni_str!("dev.incular.SystemClipboard"))?;
    let context = ndk_context::android_context().context();
    // SAFETY: the shell published a global reference to the application
    // context there, which it never deletes. `JObject` does not either.
    let context = unsafe { JObject::from_raw(env, context.cast()) };
    Ok((class, context))
}

impl Clipboard for AndroidClipboard {
    fn capabilities(&self) -> ClipboardCapabilities {
        ClipboardCapabilities {
            read: FORMATS,
            write: FORMATS,
            lazy_write: CapabilitySupport::Unsupported,
        }
    }

    fn read(&mut self, request: TransferReadRequest) -> Result<DataTransfer, ClipboardError> {
        let formats = FLAGS
            .iter()
            .filter(|(format, _)| request.includes(format))
            .fold(0, |formats, (_, flag)| formats | flag);
        if formats == 0 {
            return Err(ClipboardError::UnsupportedFormat(
                request.requested_formats()[0].clone(),
            ));
        }
        let (text, html, image, files) = with_env(|env| read(env, formats))
            .map_err(failed)?
            .ok_or(ClipboardError::Unavailable)?;
        let image = image
            .map(|(width, height, rgba)| TransferImage::new(width, height, rgba))
            .transpose()?;
        let found: Vec<_> = text
            .map(TransferRepresentation::plain_text)
            .into_iter()
            .chain(html.map(TransferRepresentation::html))
            .chain(image.map(TransferRepresentation::rgba8_image))
            .chain(files.map(TransferRepresentation::files))
            .collect();
        if found.is_empty() {
            return Err(ClipboardError::Unavailable);
        }
        Ok(DataTransfer::single(TransferItem::new(found)?))
    }

    fn write(&mut self, transfer: DataTransfer) -> Result<ClipboardWriteReport, ClipboardError> {
        if transfer.items().len() != 1 {
            return Err(ClipboardError::UnsupportedCombination);
        }
        let contents = Contents {
            text: transfer.plain_text_value()?,
            html: transfer.html_value()?,
            image: transfer.image_value()?,
            files: transfer.files_value()?,
        };
        let flags = with_env(|env| contents.write(env)).map_err(failed)?;
        let (written, skipped) = transfer.formats().into_iter().partition(|format| {
            FLAGS
                .iter()
                .any(|(known, flag)| known == format && flags & flag != 0)
        });
        let report = ClipboardWriteReport { written, skipped };
        if report.written.is_empty() {
            return Err(report.skipped.into_iter().next().map_or(
                ClipboardError::UnsupportedCombination,
                ClipboardError::UnsupportedFormat,
            ));
        }
        Ok(report)
    }

    /// Android does not report this to the user as a read.
    fn has_text(&mut self) -> bool {
        with_env(|env| {
            let (class, context) = system_clipboard(env)?;
            env.call_static_method(
                class,
                jni_str!("hasText"),
                jni_sig!("(Landroid/content/Context;)Z"),
                &[JValue::Object(&context)],
            )?
            .z()
        })
        .unwrap_or(false)
    }
}

fn failed(error: DeviceError) -> ClipboardError {
    ClipboardError::Backend(match error {
        DeviceError::Platform { message, .. } => message,
        error => error.to_string(),
    })
}

/// Width, height and RGBA pixels that are not premultiplied.
type Pixels = (u32, u32, Vec<u8>);
type Found = (
    Option<String>,
    Option<String>,
    Option<Pixels>,
    Option<Vec<PathBuf>>,
);

fn read(env: &mut Env<'_>, formats: i32) -> jni::errors::Result<Option<Found>> {
    let (class, context) = system_clipboard(env)?;
    let found = env
        .call_static_method(
            class,
            jni_str!("read"),
            jni_sig!("(Landroid/content/Context;I)[Ljava/lang/Object;"),
            &[JValue::Object(&context), JValue::Int(formats)],
        )?
        .l()?;
    if found.is_null() {
        return Ok(None);
    }
    let found = env.cast_local::<JObjectArray<JObject>>(found)?;
    let text = found.get_element(env, 0)?;
    let text = string(env, text)?;
    let html = found.get_element(env, 1)?;
    let html = string(env, html)?;
    let bitmap = found.get_element(env, 2)?;
    let image = pixels(env, &bitmap)?;
    let paths = found.get_element(env, 3)?;
    let files = if paths.is_null() {
        None
    } else {
        let paths = env.cast_local::<JObjectArray<JString>>(paths)?;
        let files = (0..paths.len(env)?).map(|index| {
            let path = paths.get_element(env, index)?;
            path.try_to_string(env).map(PathBuf::from)
        });
        Some(files.collect::<jni::errors::Result<_>>()?)
    };
    Ok(Some((text, html, image, files)))
}

fn string<'local>(
    env: &mut Env<'local>,
    string: JObject<'local>,
) -> jni::errors::Result<Option<String>> {
    if string.is_null() {
        return Ok(None);
    }
    env.cast_local::<JString>(string)?
        .try_to_string(env)
        .map(Some)
}

/// Copies an `ARGB_8888` bitmap, whose bytes are in the order RGBA.
fn pixels(env: &mut Env<'_>, bitmap: &JObject<'_>) -> jni::errors::Result<Option<Pixels>> {
    if bitmap.is_null() {
        return Ok(None);
    }
    let mut size = |name| env.call_method(bitmap, name, jni_sig!("()I"), &[])?.i();
    // Android's sizes are positive.
    let width = size(jni_str!("getWidth"))?.unsigned_abs();
    let height = size(jni_str!("getHeight"))?.unsigned_abs();
    let mut rgba = vec![0; width as usize * height as usize * 4];
    // SAFETY: `rgba` outlives the buffer, which only this call uses.
    let buffer = unsafe { env.new_direct_byte_buffer(rgba.as_mut_ptr(), rgba.len()) }?;
    env.call_method(
        bitmap,
        jni_str!("copyPixelsToBuffer"),
        jni_sig!("(Ljava/nio/Buffer;)V"),
        &[JValue::Object(&buffer)],
    )?;
    // Java would keep the memory until it collects garbage.
    env.call_method(bitmap, jni_str!("recycle"), jni_sig!("()V"), &[])?;
    Ok(Some((width, height, rgba)))
}

struct Contents {
    text: Option<std::sync::Arc<str>>,
    html: Option<std::sync::Arc<str>>,
    image: Option<TransferImage>,
    files: Option<std::sync::Arc<[PathBuf]>>,
}

impl Contents {
    /// Returns the flags of what was written.
    fn write(&self, env: &mut Env<'_>) -> jni::errors::Result<i32> {
        let (class, context) = system_clipboard(env)?;
        let text = optional_string(env, self.text.as_deref())?;
        let html = optional_string(env, self.html.as_deref())?;
        let (pixels, width, height) = match &self.image {
            Some(image) => {
                let rgba = image.rgba();
                // SAFETY: the image outlives the buffer, which Kotlin only
                // reads, and only during the call below.
                let pixels =
                    unsafe { env.new_direct_byte_buffer(rgba.as_ptr().cast_mut(), rgba.len()) }?;
                (pixels, image.width(), image.height())
            }
            None => (JByteBuffer::null(), 0, 0),
        };
        let files = match &self.files {
            Some(paths) => {
                let empty = JString::null();
                let files = JObjectArray::<JString>::new(env, paths.len(), empty)?;
                for (index, path) in paths.iter().enumerate() {
                    let path = env.new_string(path.to_string_lossy())?;
                    files.set_element(env, index, path)?;
                }
                files
            }
            None => JObjectArray::<JString>::null(),
        };
        env.call_static_method(
            class,
            jni_str!("write"),
            jni_sig!(
                "(Landroid/content/Context;Ljava/lang/String;Ljava/lang/String;Ljava/nio/ByteBuffer;II[Ljava/lang/String;)I"
            ),
            &[
                JValue::Object(&context),
                JValue::Object(&text),
                JValue::Object(&html),
                JValue::Object(&pixels),
                JValue::Int(width.cast_signed()),
                JValue::Int(height.cast_signed()),
                JValue::Object(&files),
            ],
        )?
        .i()
    }
}

fn optional_string<'local>(
    env: &mut Env<'local>,
    text: Option<&str>,
) -> jni::errors::Result<JString<'local>> {
    text.map_or_else(|| Ok(JString::null()), |text| env.new_string(text))
}
