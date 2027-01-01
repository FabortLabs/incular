//! Finds the system's codecs, which are transforms, and feeds one.
//!
//! There are two kinds. A synchronous one works inside our calls. An
//! asynchronous one, as all in hardware are, works on its own and sends events:
//! one for each input that it wants, and one for each output that it has.

use super::{error, sample};
use crate::worker::Work;
use incular_platform::device::DeviceError;
use std::{
    mem::ManuallyDrop,
    sync::Once,
    thread,
    time::{Duration, Instant},
};
use windows::{
    Win32::{
        Foundation::E_FAIL,
        Media::MediaFoundation::{
            IMFActivate, IMFMediaEventGenerator, IMFMediaType, IMFSample, IMFTransform,
            METransformDrainComplete, METransformHaveOutput, METransformNeedInput,
            MF_E_NO_EVENTS_AVAILABLE, MF_E_NOTACCEPTING, MF_E_TRANSFORM_NEED_MORE_INPUT,
            MF_E_TRANSFORM_STREAM_CHANGE, MF_EVENT_FLAG_NO_WAIT, MF_EVENT_TYPE, MF_TRANSFORM_ASYNC,
            MF_TRANSFORM_ASYNC_UNLOCK, MF_VERSION, MFSTARTUP_LITE, MFStartup, MFT_ENUM_FLAG,
            MFT_ENUM_FLAG_ASYNCMFT, MFT_ENUM_FLAG_HARDWARE, MFT_ENUM_FLAG_SORTANDFILTER,
            MFT_ENUM_FLAG_SYNCMFT, MFT_MESSAGE_COMMAND_DRAIN, MFT_MESSAGE_NOTIFY_BEGIN_STREAMING,
            MFT_MESSAGE_NOTIFY_END_OF_STREAM, MFT_MESSAGE_NOTIFY_START_OF_STREAM,
            MFT_OUTPUT_DATA_BUFFER, MFT_OUTPUT_DATA_BUFFER_NO_SAMPLE, MFT_OUTPUT_STREAM_INFO,
            MFT_OUTPUT_STREAM_PROVIDES_SAMPLES, MFT_REGISTER_TYPE_INFO, MFTEnumEx,
        },
        System::Com::{CoIncrementMTAUsage, CoTaskMemFree},
    },
    core::{Error, GUID, Interface as _, Result},
};

/// How long a transform may do nothing before it counts as broken.
const PATIENCE: Duration = Duration::from_secs(5);
const NAP: Duration = Duration::from_millis(1);
/// How many times in a row to look for an output after each [`NAP`], and how
/// often afterwards.
const EAGER_LOOKS: u32 = 200;
const LAZY_LOOK: Duration = Duration::from_millis(100);
/// How often in a row a transform may have an output without any contents.
const MOST_EMPTY: u32 = 100;

/// Lets every thread call COM, for as long as the app runs, and starts Media
/// Foundation.
fn start() {
    static STARTED: Once = Once::new();
    STARTED.call_once(|| {
        // SAFETY: neither has requirements. What fails here fails again in
        // the calls that need it, with an error of their own.
        unsafe {
            let _ = CoIncrementMTAUsage();
            let _ = MFStartup(MF_VERSION, MFSTARTUP_LITE);
        }
    });
}

/// Which transforms to look for.
pub(super) struct Search {
    pub(super) category: GUID,
    pub(super) input: Option<MFT_REGISTER_TYPE_INFO>,
    pub(super) output: Option<MFT_REGISTER_TYPE_INFO>,
    /// Whether those in hardware may be used. They come first.
    pub(super) hardware: bool,
}

impl Search {
    /// What `open` makes of the first transform that it does not refuse.
    pub(super) fn first<T>(
        &self,
        mut open: impl FnMut(Device) -> Result<T>,
    ) -> std::result::Result<T, DeviceError> {
        start();
        let software = MFT_ENUM_FLAG_SYNCMFT | MFT_ENUM_FLAG_ASYNCMFT;
        let kinds = [
            self.hardware.then_some(MFT_ENUM_FLAG_HARDWARE),
            Some(software),
        ];
        let mut reason = DeviceError::Unsupported;
        for kind in kinds.into_iter().flatten() {
            let found = match self.list(kind) {
                Ok(found) => found,
                Err(cause) => {
                    reason = error(&cause);
                    continue;
                }
            };
            for activate in found {
                match Device::open(activate).and_then(&mut open) {
                    Ok(opened) => return Ok(opened),
                    Err(cause) => {
                        tracing::debug!("a codec of the system refused: {cause}");
                        reason = error(&cause);
                    }
                }
            }
        }
        Err(reason)
    }

    fn list(&self, kind: MFT_ENUM_FLAG) -> Result<Vec<IMFActivate>> {
        let (mut list, mut length) = (std::ptr::null_mut(), 0);
        // SAFETY: the pointers lead to values that outlive the call. It
        // allocates the list and leaves the references in it to us, so each is
        // taken out once and only the memory is freed.
        unsafe {
            MFTEnumEx(
                self.category,
                kind | MFT_ENUM_FLAG_SORTANDFILTER,
                self.input.as_ref().map(std::ptr::from_ref),
                self.output.as_ref().map(std::ptr::from_ref),
                &raw mut list,
                &raw mut length,
            )?;
            if list.is_null() {
                return Ok(Vec::new());
            }
            let found = (0..length as usize)
                .filter_map(|index| list.add(index).read())
                .collect();
            CoTaskMemFree(Some(list.cast()));
            Ok(found)
        }
    }
}

/// A transform without its types.
pub(super) struct Device {
    activate: IMFActivate,
    pub(super) transform: IMFTransform,
    /// The numbers of its two streams.
    input: u32,
    output: u32,
    is_asynchronous: bool,
}

impl Drop for Device {
    fn drop(&mut self) {
        // Asynchronous transforms hold themselves until they are told.
        // SAFETY: nothing uses the transform any more.
        let _ = unsafe { self.activate.ShutdownObject() };
    }
}

impl Device {
    fn open(activate: IMFActivate) -> Result<Self> {
        let (mut input, mut output) = ([0], [0]);
        // SAFETY: calls with live objects and constants of Media Foundation.
        unsafe {
            let transform = activate.ActivateObject::<IMFTransform>()?;
            // Some synchronous ones have no attributes.
            let is_asynchronous = match transform.GetAttributes() {
                Ok(traits) if traits.GetUINT32(&MF_TRANSFORM_ASYNC).unwrap_or(0) != 0 => {
                    traits.SetUINT32(&MF_TRANSFORM_ASYNC_UNLOCK, 1)?;
                    true
                }
                _ => false,
            };
            if transform.GetStreamIDs(&mut input, &mut output).is_err() {
                // This is how it says that they are just counted.
                (input, output) = ([0], [0]);
            }
            Ok(Self {
                activate,
                transform,
                input: input[0],
                output: output[0],
                is_asynchronous,
            })
        }
    }

    pub(super) fn set_input(&self, kind: &IMFMediaType) -> Result<()> {
        // SAFETY: a call with live objects.
        unsafe { self.transform.SetInputType(self.input, kind, 0) }
    }

    pub(super) fn set_output(&self, kind: &IMFMediaType) -> Result<()> {
        // SAFETY: a call with live objects.
        unsafe { self.transform.SetOutputType(self.output, kind, 0) }
    }

    /// The type that the output has now.
    pub(super) fn output(&self) -> Result<IMFMediaType> {
        // SAFETY: a plain getter.
        unsafe { self.transform.GetOutputCurrentType(self.output) }
    }

    /// The types that the output may have.
    pub(super) fn outputs(&self) -> impl Iterator<Item = IMFMediaType> {
        // SAFETY: a plain getter, which fails after the last one.
        (0..).map_while(|index| unsafe {
            self.transform
                .GetOutputAvailableType(self.output, index)
                .ok()
        })
    }

    fn tell(
        &self,
        message: windows::Win32::Media::MediaFoundation::MFT_MESSAGE_TYPE,
    ) -> Result<()> {
        // SAFETY: none of the messages of this file has a parameter.
        unsafe { self.transform.ProcessMessage(message, 0) }
    }
}

/// What is particular to an encoder or a decoder.
pub(super) trait Client {
    type Input;

    /// Makes a sample of an input, just before the transform gets it.
    fn give(
        &mut self,
        device: &Device,
        input: Self::Input,
    ) -> std::result::Result<IMFSample, DeviceError>;

    /// Sends what the transform made.
    fn take(&mut self, device: &Device, sample: &IMFSample) -> Result<()>;

    /// Chooses a type for the output again, because the stream turned out to be
    /// another.
    fn renew(&mut self, device: &Device) -> Result<()>;

    /// Whether the app has lost interest.
    fn is_abandoned(&self) -> bool;
}

/// A transform at work.
pub(super) struct Machine<C> {
    client: C,
    device: Device,
    events: Option<Events>,
    traits: MFT_OUTPUT_STREAM_INFO,
    /// For the next output, since the last try had none.
    spare: Option<IMFSample>,
    /// Inputs without an output so far, about.
    pending: u32,
    /// How often it looked for an output since there was one.
    looks: u32,
}

/// What an asynchronous transform said, and what is left to do about it.
struct Events {
    source: IMFMediaEventGenerator,
    inputs: u32,
    outputs: u32,
    is_drained: bool,
}

impl Events {
    fn update(&mut self) -> Result<()> {
        loop {
            // SAFETY: plain getters.
            unsafe {
                let event = match self.source.GetEvent(MF_EVENT_FLAG_NO_WAIT) {
                    Ok(event) => event,
                    Err(cause) if cause.code() == MF_E_NO_EVENTS_AVAILABLE => return Ok(()),
                    Err(cause) => return Err(cause),
                };
                event.GetStatus()?.ok()?;
                match MF_EVENT_TYPE(event.GetType()?.cast_signed()) {
                    kind if kind == METransformNeedInput => self.inputs += 1,
                    kind if kind == METransformHaveOutput => self.outputs += 1,
                    kind if kind == METransformDrainComplete => self.is_drained = true,
                    _ => {}
                }
            }
        }
    }
}

enum Output {
    Sample(IMFSample),
    /// Ask again.
    Empty,
    /// It wants to be asked again, after another type is chosen.
    Changed,
    /// Not before the next input.
    None,
}

impl<C: Client> Machine<C> {
    /// Starts a transform whose types are set.
    pub(super) fn start(device: Device, client: C) -> Result<Self> {
        let events = if device.is_asynchronous {
            Some(Events {
                source: device.transform.cast()?,
                inputs: 0,
                outputs: 0,
                is_drained: false,
            })
        } else {
            None
        };
        let mut machine = Self {
            client,
            events,
            traits: MFT_OUTPUT_STREAM_INFO::default(),
            spare: None,
            pending: 0,
            looks: 0,
            device,
        };
        machine.read_traits()?;
        machine.device.tell(MFT_MESSAGE_NOTIFY_BEGIN_STREAMING)?;
        machine.device.tell(MFT_MESSAGE_NOTIFY_START_OF_STREAM)?;
        machine.wait_for_start()?;
        Ok(machine)
    }

    /// Some hardware only shows here that it is out of order or busy, when there
    /// is still time to take another transform.
    fn wait_for_start(&mut self) -> Result<()> {
        let since = Instant::now();
        while let Some(events) = &mut self.events {
            events.update()?;
            if events.inputs > 0 || !self.nap(since)? {
                break;
            }
        }
        Ok(())
    }

    fn read_traits(&mut self) -> Result<()> {
        let output = self.device.output;
        // SAFETY: a plain getter.
        self.traits = unsafe { self.device.transform.GetOutputStreamInfo(output)? };
        self.spare = None;
        Ok(())
    }

    /// Waits for an asynchronous transform. `false` if nobody else does.
    fn nap(&self, since: Instant) -> Result<bool> {
        if self.client.is_abandoned() {
            return Ok(false);
        }
        if since.elapsed() > PATIENCE {
            return Err(Error::new(E_FAIL, "the codec no longer answers"));
        }
        thread::sleep(NAP);
        Ok(true)
    }

    fn feed(&mut self, sample: &IMFSample) -> Result<()> {
        let mut since = Instant::now();
        while !self.offer(sample)? {
            if self.collect()? {
                since = Instant::now();
            } else if self.events.is_none() {
                // It takes nothing and has nothing.
                return Err(MF_E_NOTACCEPTING.into());
            } else if !self.nap(since)? {
                return Ok(());
            }
        }
        self.pending += 1;
        self.looks = 0;
        self.collect().map(drop)
    }

    /// Whether the transform had room for the sample.
    fn offer(&mut self, sample: &IMFSample) -> Result<bool> {
        if let Some(events) = &mut self.events {
            events.update()?;
            if events.inputs == 0 {
                return Ok(false);
            }
            events.inputs -= 1;
        }
        // SAFETY: a call with live objects.
        let taken = unsafe {
            self.device
                .transform
                .ProcessInput(self.device.input, sample, 0)
        };
        match taken {
            Err(cause) if cause.code() == MF_E_NOTACCEPTING => Ok(false),
            taken => taken.map(|()| true),
        }
    }

    /// Hands out all outputs that are ready. Whether there was any.
    fn collect(&mut self) -> Result<bool> {
        let (mut has_any, mut empty) = (false, 0);
        while self.has_output()? {
            match self.output()? {
                Output::Sample(sample) => {
                    self.client.take(&self.device, &sample)?;
                    self.pending = self.pending.saturating_sub(1);
                    (has_any, empty) = (true, 0);
                    continue;
                }
                Output::None => break,
                Output::Empty => {}
                Output::Changed => {
                    self.client.renew(&self.device)?;
                    self.read_traits()?;
                }
            }
            empty += 1;
            if empty > MOST_EMPTY {
                return Err(Error::new(E_FAIL, "the codec has only empty outputs"));
            }
        }
        Ok(has_any)
    }

    /// Whether it is worth asking for an output.
    fn has_output(&mut self) -> Result<bool> {
        let Some(events) = &mut self.events else {
            return Ok(true);
        };
        events.update()?;
        let has_output = events.outputs > 0;
        events.outputs = events.outputs.saturating_sub(1);
        Ok(has_output)
    }

    fn output(&mut self) -> Result<Output> {
        let MFT_OUTPUT_STREAM_INFO {
            dwFlags,
            cbSize,
            cbAlignment,
        } = self.traits;
        let ours = if dwFlags & MFT_OUTPUT_STREAM_PROVIDES_SAMPLES.0.cast_unsigned() != 0 {
            None
        } else if let Some(spare) = self.spare.take() {
            Some(spare)
        } else {
            Some(sample::empty(cbSize as usize, cbAlignment)?)
        };
        let mut outputs = [MFT_OUTPUT_DATA_BUFFER {
            dwStreamID: self.device.output,
            pSample: ManuallyDrop::new(ours),
            dwStatus: 0,
            pEvents: ManuallyDrop::new(None),
        }];
        let mut status = 0;
        // SAFETY: the pointers lead to values that outlive the call.
        let made = unsafe {
            self.device
                .transform
                .ProcessOutput(0, &mut outputs, &raw mut status)
        };
        // Both are ours now, whoever made them.
        let [output] = outputs;
        drop(ManuallyDrop::into_inner(output.pEvents));
        let sample = ManuallyDrop::into_inner(output.pSample);
        match made {
            Ok(()) => {
                const NOTHING: u32 = MFT_OUTPUT_DATA_BUFFER_NO_SAMPLE.0.cast_unsigned();
                Ok(match sample {
                    Some(sample) if output.dwStatus & NOTHING != NOTHING => Output::Sample(sample),
                    _ => Output::Empty,
                })
            }
            Err(cause) if cause.code() == MF_E_TRANSFORM_NEED_MORE_INPUT => {
                self.spare = sample;
                Ok(Output::None)
            }
            Err(cause) if cause.code() == MF_E_TRANSFORM_STREAM_CHANGE => Ok(Output::Changed),
            Err(cause) => Err(cause),
        }
    }

    fn drain(&mut self) -> Result<()> {
        self.device.tell(MFT_MESSAGE_NOTIFY_END_OF_STREAM)?;
        self.device.tell(MFT_MESSAGE_COMMAND_DRAIN)?;
        let mut since = Instant::now();
        loop {
            if self.collect()? {
                since = Instant::now();
            }
            if self.events.as_ref().is_none_or(|events| events.is_drained) || !self.nap(since)? {
                return Ok(());
            }
        }
    }

    /// An asynchronous transform finishes its outputs between the inputs.
    fn look(&mut self) -> Result<Option<Duration>> {
        if self.events.is_none() || self.pending == 0 {
            return Ok(None);
        }
        if self.collect()? {
            self.looks = 0;
        }
        self.looks += 1;
        Ok(if self.pending == 0 {
            None
        } else if self.looks < EAGER_LOOKS {
            // The worker's own way to wait may take 15 milliseconds.
            thread::sleep(NAP);
            Some(Duration::ZERO)
        } else {
            // It may keep one until the next input, which need not come soon.
            Some(LAZY_LOOK)
        })
    }
}

impl<C: Client> Work<C::Input> for Machine<C> {
    fn push(&mut self, input: C::Input) -> std::result::Result<(), DeviceError> {
        let sample = self.client.give(&self.device, input)?;
        self.feed(&sample).map_err(|cause| error(&cause))
    }

    fn finish(&mut self) -> std::result::Result<(), DeviceError> {
        self.drain().map_err(|cause| error(&cause))
    }

    fn poll(&mut self) -> std::result::Result<Option<Duration>, DeviceError> {
        self.look().map_err(|cause| error(&cause))
    }
}
