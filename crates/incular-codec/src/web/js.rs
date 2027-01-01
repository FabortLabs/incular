//! The parts of WebCodecs that `web-sys` does not call stable yet.

use incular_platform::device::DeviceError;
use js_sys::{Array, Function, Object, Promise, Reflect, Uint8Array};
use wasm_bindgen::{JsCast as _, JsValue, prelude::wasm_bindgen};
use wasm_bindgen_futures::JsFuture;

#[wasm_bindgen]
extern "C" {
    /// An object of any [`Class`]: they differ in little.
    pub(super) type JsCoder;

    #[wasm_bindgen(method, catch)]
    pub(super) fn configure(this: &JsCoder, config: &JsValue) -> Result<(), JsValue>;

    #[wasm_bindgen(method, catch)]
    pub(super) fn decode(this: &JsCoder, chunk: &JsValue) -> Result<(), JsValue>;

    #[wasm_bindgen(method, catch)]
    pub(super) fn encode(this: &JsCoder, input: &JsValue, options: &JsValue)
    -> Result<(), JsValue>;

    #[wasm_bindgen(method, catch)]
    pub(super) fn flush(this: &JsCoder) -> Result<Promise, JsValue>;

    #[wasm_bindgen(method, catch)]
    pub(super) fn close(this: &JsCoder) -> Result<(), JsValue>;

    #[wasm_bindgen(method, setter)]
    pub(super) fn set_ondequeue(this: &JsCoder, listener: &JsValue);

    /// An `EncodedVideoChunk` or an `EncodedAudioChunk`.
    pub(super) type JsChunk;

    #[wasm_bindgen(method, catch, js_name = copyTo)]
    fn copy_to(this: &JsChunk, bytes: &Uint8Array) -> Result<(), JsValue>;

    pub(super) type JsAudioData;

    #[wasm_bindgen(method, catch, js_name = copyTo)]
    pub(super) fn copy_to(
        this: &JsAudioData,
        samples: &js_sys::Float32Array,
        options: &JsValue,
    ) -> Result<(), JsValue>;

    #[wasm_bindgen(method)]
    pub(super) fn close(this: &JsAudioData);
}

#[derive(Clone, Copy)]
pub(super) enum Class {
    VideoDecoder,
    VideoEncoder,
    AudioDecoder,
    AudioEncoder,
}

impl Class {
    const fn name(self) -> &'static str {
        match self {
            Self::VideoDecoder => "VideoDecoder",
            Self::VideoEncoder => "VideoEncoder",
            Self::AudioDecoder => "AudioDecoder",
            Self::AudioEncoder => "AudioEncoder",
        }
    }

    /// The property that says how many inputs wait.
    pub(super) const fn queue_size(self) -> &'static str {
        match self {
            Self::VideoDecoder | Self::AudioDecoder => "decodeQueueSize",
            Self::VideoEncoder | Self::AudioEncoder => "encodeQueueSize",
        }
    }

    /// `None` in browsers without it and on pages that are not served securely.
    /// The first versions of Chrome with it do not tell when an input was used,
    /// and count as without.
    pub(super) fn find(self) -> Option<Function> {
        let class = global(self.name())?;
        let prototype: Object = get(&class, "prototype").dyn_into().ok()?;
        Reflect::has(&prototype, &"ondequeue".into())
            .unwrap_or(false)
            .then_some(class)
    }

    /// The first of `configs` that the browser has a codec for.
    pub(super) async fn choose(self, configs: Vec<JsValue>) -> Option<JsValue> {
        for config in configs {
            if self.supports(&config).await {
                return Some(config);
            }
        }
        None
    }

    async fn supports(self, config: &JsValue) -> bool {
        let ask = async {
            let class = self.find()?;
            let ask: Function = get(&class, "isConfigSupported").dyn_into().ok()?;
            let answer: Promise = ask.call1(&class, config).ok()?.dyn_into().ok()?;
            // It fails for a config that cannot be right.
            let answer = JsFuture::from(answer).await.ok()?;
            Some(get(&answer, "supported").is_truthy())
        };
        ask.await.unwrap_or(false)
    }
}

fn global(name: &str) -> Option<Function> {
    get(&js_sys::global(), name).dyn_into().ok()
}

/// `new name(init)`.
pub(super) fn construct(name: &str, init: &JsValue) -> Result<JsValue, DeviceError> {
    let class = global(name).ok_or(DeviceError::Unsupported)?;
    Reflect::construct(&class, &Array::of1(init)).map_err(|error| failure(&error))
}

/// A new coder that calls these functions.
pub(super) fn coder(
    class: Class,
    output: &JsValue,
    error: &JsValue,
) -> Result<JsCoder, DeviceError> {
    let init = object([("output", output.clone()), ("error", error.clone())]);
    construct(class.name(), &init).map(JsValue::unchecked_into)
}

/// An object with these properties.
pub(super) fn object<const N: usize>(properties: [(&str, JsValue); N]) -> JsValue {
    let object = Object::new().into();
    for (name, value) in properties {
        set(&object, name, &value);
    }
    object
}

pub(super) fn set(object: &JsValue, name: &str, value: &JsValue) {
    // Fails only for objects that are frozen.
    let _ = Reflect::set(object, &name.into(), value);
}

/// `undefined` if there is no such property.
pub(super) fn get(object: &JsValue, name: &str) -> JsValue {
    Reflect::get(object, &name.into()).unwrap_or_default()
}

pub(super) fn number(object: &JsValue, name: &str) -> f64 {
    get(object, name).as_f64().unwrap_or_default()
}

/// What the browser says went wrong.
pub(super) fn failure(error: &JsValue) -> DeviceError {
    let text = |name| get(error, name).as_string().unwrap_or_default();
    let name = text("name");
    match name.as_str() {
        "NotSupportedError" => DeviceError::Unsupported,
        // Taken away for another page.
        "QuotaExceededError" => DeviceError::Unavailable,
        _ => crate::failure(format!("{name}: {}", text("message"))),
    }
}

/// An `EncodedVideoChunk` or an `EncodedAudioChunk`, which copies `data`.
pub(super) fn chunk(
    name: &str,
    data: &[u8],
    time: f64,
    is_key: bool,
) -> Result<JsValue, DeviceError> {
    let init = object([
        ("type", if is_key { "key" } else { "delta" }.into()),
        ("timestamp", time.into()),
        ("data", Uint8Array::from(data).into()),
    ]);
    construct(name, &init)
}

impl JsChunk {
    pub(super) fn bytes(&self) -> Result<Vec<u8>, DeviceError> {
        let bytes = Uint8Array::new_with_length(number(self, "byteLength") as u32);
        self.copy_to(&bytes).map_err(|error| failure(&error))?;
        Ok(bytes.to_vec())
    }
}
