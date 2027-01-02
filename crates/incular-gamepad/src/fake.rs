use crate::{
    Backend, ButtonState, DeviceError, Frame, Sample, Samples, Subscription, session::Session,
};
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
};

/// Synthetic standard pad; connection_key identifies one connected device
/// for its lifetime. The fake uses the same sanitation and edge detector.
#[derive(Clone, Debug)]
pub struct FakePad {
    pub connection_key: u64,
    pub name: String,
    pub buttons: [Option<ButtonState>; 17],
    pub axes: [Option<f32>; 4],
}
impl FakePad {
    pub fn new(connection_key: u64, name: impl Into<String>) -> Self {
        Self {
            connection_key,
            name: name.into(),
            buttons: [None; 17],
            axes: [None; 4],
        }
    }
}
#[derive(Default)]
struct Input {
    pads: RefCell<Vec<FakePad>>,
    unmapped: Cell<usize>,
    polls: Cell<usize>,
    unsupported: Cell<bool>,
}
struct FakeBackend(Rc<Input>);
impl Backend for FakeBackend {
    fn poll(&mut self) -> Result<Samples, DeviceError> {
        self.0.polls.set(self.0.polls.get() + 1);
        if self.0.unsupported.get() {
            return Err(DeviceError::Unsupported);
        }
        Ok(Samples {
            pads: self
                .0
                .pads
                .borrow()
                .iter()
                .map(|p| {
                    let mut sample = Sample::new(p.connection_key, p.name.clone());
                    sample.buttons = p.buttons;
                    sample.axes = p.axes;
                    sample
                })
                .collect(),
            unmapped: self.0.unmapped.get(),
        })
    }
}
/// Isolated UI-thread fake, driven by the real frame scheduler.
pub struct FakeGamepads {
    session: Rc<Session>,
    input: Rc<Input>,
}
impl Default for FakeGamepads {
    fn default() -> Self {
        Self::new()
    }
}
impl FakeGamepads {
    pub fn new() -> Self {
        let input = Rc::new(Input::default());
        let source = input.clone();
        Self {
            session: Session::new(
                Box::new(move || Ok(Box::new(FakeBackend(source.clone())))),
                1,
            ),
            input,
        }
    }
    pub fn subscribe(
        &self,
        callback: impl FnMut(Result<&Frame, &DeviceError>) + 'static,
    ) -> Subscription {
        self.session.listen(Box::new(callback))
    }
    pub fn set_pads(&self, pads: Vec<FakePad>, unmapped: usize) {
        self.input.pads.replace(pads);
        self.input.unmapped.set(unmapped);
    }
    pub fn set_visible(&self, visible: bool) {
        self.session.set_visible(visible);
    }
    pub fn set_unsupported(&self, unsupported: bool) {
        self.input.unsupported.set(unsupported);
    }
    pub fn poll_count(&self) -> usize {
        self.input.polls.get()
    }
}
