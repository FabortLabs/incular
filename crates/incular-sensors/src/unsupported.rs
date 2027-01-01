use crate::{Request, SensorError};
pub(crate) fn answer(request: Request) {
    match request {
        Request::Authorize(control) => control.fail(SensorError::Unsupported),
        Request::Start(emitter) => emitter.fail(SensorError::Unsupported),
        Request::Stop(_) => {}
    }
}
