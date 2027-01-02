use crate::{Backend, ButtonState, DeviceError, MAX_PADS, Sample, Samples};
use incular_android::native::{activity, with_env};
use jni::{
    jni_sig, jni_str,
    objects::{JFloatArray, JObject, JObjectArray, JString, JValue},
};

struct Source;
pub(crate) fn open() -> Result<Box<dyn Backend>, DeviceError> {
    Ok(Box::new(Source))
}
impl Backend for Source {
    fn poll(&mut self) -> Result<Samples, DeviceError> {
        let found = with_env(|env| {
            let Some(activity) = activity(env)? else {
                return Ok(None);
            };
            let class = env.load_class(jni_str!("dev.incular.gamepad.Gamepads"))?;
            let result = env
                .call_static_method(
                    class,
                    jni_str!("snapshot"),
                    jni_sig!("(Landroid/app/Activity;)[Ldev/incular/gamepad/Gamepads$Snapshot;"),
                    &[JValue::Object(&activity)],
                )?
                .l()?;
            if result.is_null() {
                return Ok(Some(Err(DeviceError::Unsupported)));
            }
            let array = env.cast_local::<JObjectArray<JObject>>(result)?;
            let mut samples = Samples::default();
            for i in 0..array.len(env)?.min(MAX_PADS) {
                let row = array.get_element(env, i)?;
                let key = env
                    .call_method(&row, jni_str!("getKey"), jni_sig!("()J"), &[])?
                    .j()? as u64;
                let name = env
                    .call_method(
                        &row,
                        jni_str!("getName"),
                        jni_sig!("()Ljava/lang/String;"),
                        &[],
                    )?
                    .l()?;
                let name = env.cast_local::<JString>(name)?.try_to_string(env)?;
                let values = env
                    .call_method(&row, jni_str!("getValues"), jni_sig!("()[F"), &[])?
                    .l()?;
                let values = env.cast_local::<JFloatArray>(values)?;
                let mut raw = [f32::NAN; 21];
                values.get_region(env, 0, &mut raw)?;
                let pressed = env
                    .call_method(&row, jni_str!("getPressed"), jni_sig!("()I"), &[])?
                    .i()? as u32;
                let mut sample = Sample::new(key, name);
                for (index, value) in raw[..17].iter().copied().enumerate() {
                    if value.is_finite() {
                        sample.buttons[index] = Some(ButtonState {
                            value,
                            pressed: pressed & (1 << index) != 0,
                        });
                    }
                }
                for (index, value) in raw[17..].iter().copied().enumerate() {
                    sample.axes[index] = value.is_finite().then_some(value);
                }
                sample.baseline_buttons = env
                    .call_method(&row, jni_str!("getBaseline"), jni_sig!("()I"), &[])?
                    .i()? as u32;
                sample.observed_press = env
                    .call_method(&row, jni_str!("getObservedPress"), jni_sig!("()I"), &[])?
                    .i()? as u32;
                samples.pads.push(sample);
            }
            Ok(Some(Ok(samples)))
        })?;
        found.ok_or(DeviceError::Unavailable)?
    }
    fn suspend(&mut self) {
        let _ = with_env(|env| {
            let class = env.load_class(jni_str!("dev.incular.gamepad.Gamepads"))?;
            env.call_static_method(class, jni_str!("pause"), jni_sig!("()V"), &[])?;
            Ok(())
        });
    }
}
impl Drop for Source {
    fn drop(&mut self) {
        let _ = with_env(|env| {
            let class = env.load_class(jni_str!("dev.incular.gamepad.Gamepads"))?;
            env.call_static_method(class, jni_str!("stop"), jni_sig!("()V"), &[])?;
            Ok(())
        });
    }
}
