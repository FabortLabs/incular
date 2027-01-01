//! Runs one codec in a pipeline of its own: a source that takes buffers, the
//! codec with its helpers, and a sink that hands out samples. GStreamer's
//! thread does the work and calls back here.

use super::gst::{self, Buffer, Gst, Kinded, Object, ProbeInfo, Sample, SinkCallbacks};
use crate::{failure, port::Outlet};
use incular_platform::device::DeviceError;
use std::{
    ffi::{CStr, CString, c_int, c_void},
    ptr::{null, null_mut},
    sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError},
    time::Duration,
};

/// How soon a waiting thread notices that nobody wants the outputs any more.
const PATIENCE: Duration = Duration::from_millis(50);

/// How soon to look again whether a codec that has shown nothing yet broke
/// down.
const TRIAL: Duration = Duration::from_millis(10);

/// A codec that took so many inputs without an error works, though it may have
/// had nothing to show.
const TRIED: usize = 32;

/// How to build a pipeline.
pub(super) struct Recipe {
    /// The elements between the source and the sink, as `gst-launch` reads
    /// them. The codec has the name `codec`.
    pub(super) elements: String,
    /// Properties of the codec. Those that it lacks are left out.
    pub(super) settings: Vec<(&'static CStr, String)>,
    /// The encoder makes a key frame only at its start.
    pub(super) is_deaf: bool,
}

/// An input for a pipeline.
#[derive(Clone)]
pub(super) struct Input {
    pub(super) buffer: Buffer,
    /// An encoder has to make a key frame of it.
    pub(super) forces_key: bool,
}

/// What is the same for all pipelines that may do a job.
pub(super) struct Job<O> {
    pub(super) gst: &'static Gst,
    pub(super) outlet: Outlet<O>,
    pub(super) input_caps: String,
    pub(super) output_caps: &'static CStr,
    pub(super) convert: Convert<O>,
}

/// Makes an output of a sample, or nothing. The pad is the one through which
/// the codec gets its input.
pub(super) type Convert<O> =
    Arc<dyn Fn(&Sample, Object) -> Result<Option<O>, DeviceError> + Send + Sync>;

/// A job, with the best codec that manages it. What the first one took before
/// it broke down goes to the next one.
pub(super) struct Codec<O> {
    job: Job<O>,
    /// Those that were not tried yet, the best last.
    recipes: Vec<Recipe>,
    /// The one of `pipeline`.
    recipe: Option<Recipe>,
    pipeline: Option<Pipeline<O>>,
    /// The inputs so far, until something came out.
    kept: Vec<Input>,
    is_tried: bool,
}

impl<O: Send + 'static> Codec<O> {
    /// `recipes` are in order of preference.
    pub(super) fn open(job: Job<O>, mut recipes: Vec<Recipe>) -> Result<Self, DeviceError> {
        recipes.reverse();
        let mut codec = Self {
            job,
            recipes,
            recipe: None,
            pipeline: None,
            kept: Vec::new(),
            is_tried: false,
        };
        codec.open_next(DeviceError::Unsupported)?;
        Ok(codec)
    }

    pub(super) const fn gst(&self) -> &'static Gst {
        self.job.gst
    }

    /// `error` is why the one before did not work.
    fn open_next(&mut self, mut error: DeviceError) -> Result<(), DeviceError> {
        self.pipeline = None;
        while let Some(recipe) = self.recipes.pop() {
            match Pipeline::open(&self.job, &recipe) {
                Ok(pipeline) => {
                    self.recipe = Some(recipe);
                    self.pipeline = Some(pipeline);
                    return Ok(());
                }
                Err(new) => error = new,
            }
        }
        Err(error)
    }

    /// Hands over an input, and returns when the codec has begun with it.
    pub(super) fn push(&mut self, input: Input) -> Result<(), DeviceError> {
        if input.forces_key && self.recipe.as_ref().is_some_and(|recipe| recipe.is_deaf) {
            self.start_over()?;
        }
        if !self.is_tried {
            self.kept.push(input.clone());
        }
        if let Err(error) = self.running()?.push(input) {
            self.recover(error)?;
        }
        self.poll().map(drop)
    }

    /// Lets a new codec of the same kind go on, unless this one is new.
    fn start_over(&mut self) -> Result<(), DeviceError> {
        if self.running()?.shared.lock().pushed == 0 {
            return Ok(());
        }
        self.finish()?;
        self.pipeline = None;
        if let Some(recipe) = &self.recipe {
            let pipeline = Pipeline::open(&self.job, recipe)?;
            pipeline.shared.lock().is_trusted = true;
            self.pipeline = Some(pipeline);
        }
        self.is_tried = true;
        self.kept = Vec::new();
        Ok(())
    }

    /// Notices when a codec breaks down that has shown nothing yet; later the
    /// pipeline tells the app itself. `Some` is how soon to call this again.
    pub(super) fn poll(&mut self) -> Result<Option<Duration>, DeviceError> {
        if self.is_tried {
            return Ok(None);
        }
        let trial = {
            let mut status = self.running()?.shared.lock();
            match status.error.clone() {
                Some(error) => Err(error),
                None => {
                    status.is_trusted = status.has_output || self.kept.len() >= TRIED;
                    Ok(status.is_trusted)
                }
            }
        };
        match trial {
            Ok(false) => {}
            Ok(true) => {
                self.is_tried = true;
                self.kept = Vec::new();
            }
            Err(error) => self.recover(error)?,
        }
        Ok((!self.kept.is_empty()).then_some(TRIAL))
    }

    /// Waits for the outputs that are left.
    pub(super) fn finish(&mut self) -> Result<(), DeviceError> {
        while let Err(error) = self.running()?.finish() {
            self.recover(error)?;
        }
        Ok(())
    }

    fn running(&self) -> Result<&Pipeline<O>, DeviceError> {
        self.pipeline.as_ref().ok_or(DeviceError::Stopped)
    }

    /// Repeats the work with the next codec.
    fn recover(&mut self, mut error: DeviceError) -> Result<(), DeviceError> {
        loop {
            let has_output = self
                .pipeline
                .as_ref()
                .is_some_and(|running| running.shared.lock().has_output);
            if self.is_tried || has_output || self.job.outlet.is_abandoned() {
                return Err(error);
            }
            self.open_next(error)?;
            let running = self.running()?;
            match self
                .kept
                .iter()
                .try_for_each(|input| running.push(input.clone()))
            {
                Ok(()) => return Ok(()),
                Err(again) => error = again,
            }
        }
    }
}

/// What GStreamer's threads tell.
struct Status {
    pushed: u64,
    /// How many inputs have left the queue for the codec.
    begun: u64,
    has_output: bool,
    has_ended: bool,
    /// No other codec would do better: an error goes to the app at once.
    is_trusted: bool,
    error: Option<DeviceError>,
}

/// What the callbacks use. It outlives the pipeline.
struct Shared<O> {
    gst: &'static Gst,
    outlet: Outlet<O>,
    convert: Convert<O>,
    codec_input: Object,
    status: Mutex<Status>,
    changed: Condvar,
}

impl<O> Shared<O> {
    /// Nothing panics under the lock.
    fn lock(&self) -> MutexGuard<'_, Status> {
        self.status.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn change(&self, change: impl FnOnce(&mut Status)) {
        change(&mut self.lock());
        self.changed.notify_all();
    }

    fn fail(&self, error: DeviceError) {
        let mut status = self.lock();
        let is_first = status.error.is_none();
        let is_final = status.is_trusted;
        status.error.get_or_insert_with(|| error.clone());
        drop(status);
        self.changed.notify_all();
        if is_first && is_final {
            self.outlet.fail(error);
        }
    }

    /// Waits until `is_done`, an error, or the app going away.
    fn wait(&self, is_done: impl Fn(&Status) -> bool) -> Result<(), DeviceError> {
        let mut status = self.lock();
        loop {
            if let Some(error) = &status.error {
                return Err(error.clone());
            }
            if is_done(&status) {
                return Ok(());
            }
            if self.outlet.is_abandoned() {
                return Err(DeviceError::Stopped);
            }
            status = self
                .changed
                .wait_timeout(status, PATIENCE)
                .unwrap_or_else(PoisonError::into_inner)
                .0;
        }
    }
}

/// A running pipeline. Only one thread uses it and drops it, which waits for
/// GStreamer's threads to end.
struct Pipeline<O> {
    gst: &'static Gst,
    /// Dropped first, which ends the callbacks.
    elements: Elements,
    /// Lent to the callbacks.
    shared: Arc<Shared<O>>,
}

/// References to the pipeline and to what is used of it. Null if it lacks one.
struct Elements {
    gst: &'static Gst,
    pipeline: Object,
    source: Object,
    codec: Object,
    codec_input: Object,
    sink: Object,
}

impl Elements {
    fn build(gst: &'static Gst, elements: &str) -> Result<Self, DeviceError> {
        // The sink takes frames when they are ready, not when they are due, and
        // keeps none.
        let line = format!(
            "appsrc name=source format=time ! {elements} \
             ! appsink name=sink sync=false async=false qos=false enable-last-sample=false wait-on-eos=false"
        );
        let line = CString::new(line).map_err(|_| failure("a zero byte in a pipeline"))?;
        let mut error = null_mut();
        // SAFETY: the pipeline is ours after `gst_object_ref_sink`, and so are
        // the references that the getters return.
        unsafe {
            let pipeline = (gst.gst_parse_launch)(line.as_ptr(), &raw mut error);
            let mut built = Self {
                gst,
                pipeline: null_mut(),
                source: null_mut(),
                codec: null_mut(),
                codec_input: null_mut(),
                sink: null_mut(),
            };
            if !pipeline.is_null() {
                built.pipeline = (gst.gst_object_ref_sink)(pipeline);
            }
            // Even with an error there may be a pipeline without what is
            // missing.
            if pipeline.is_null() || !error.is_null() {
                return Err(gst.take_error(error));
            }
            let find = |name: &CStr| (gst.gst_bin_get_by_name)(pipeline, name.as_ptr());
            built.source = find(c"source");
            built.codec = find(c"codec");
            built.sink = find(c"sink");
            if built.source.is_null() || built.codec.is_null() || built.sink.is_null() {
                return Err(failure("GStreamer built a pipeline without its codec"));
            }
            built.codec_input = (gst.gst_element_get_static_pad)(built.codec, c"sink".as_ptr());
            if built.codec_input.is_null() {
                return Err(failure("the codec of GStreamer has no input"));
            }
            Ok(built)
        }
    }

    fn start(&self) -> Result<(), DeviceError> {
        // SAFETY: a live element.
        let started =
            unsafe { (self.gst.gst_element_set_state)(self.pipeline, gst::STATE_PLAYING) };
        if started == gst::STATE_CHANGE_FAILURE {
            return Err(failure("the codec of GStreamer does not start"));
        }
        Ok(())
    }
}

impl Drop for Elements {
    fn drop(&mut self) {
        // SAFETY: each is null or a reference of ours. The threads of the
        // pipeline end with the change of its state, and the bus lets go of
        // the handler.
        unsafe {
            if !self.pipeline.is_null() {
                (self.gst.gst_element_set_state)(self.pipeline, gst::STATE_NULL);
                let bus = (self.gst.gst_element_get_bus)(self.pipeline);
                if !bus.is_null() {
                    (self.gst.gst_bus_set_sync_handler)(bus, None, null_mut(), null());
                    gst::release(self.gst, bus);
                }
            }
            for object in [
                self.codec_input,
                self.source,
                self.codec,
                self.sink,
                self.pipeline,
            ] {
                gst::release(self.gst, object);
            }
        }
    }
}

impl<O: Send + 'static> Pipeline<O> {
    fn open(job: &Job<O>, recipe: &Recipe) -> Result<Self, DeviceError> {
        let gst = job.gst;
        let elements = Elements::build(gst, &recipe.elements)?;
        gst.set(elements.source, c"caps", &job.input_caps);
        gst.set(elements.sink, c"caps", &job.output_caps.to_string_lossy());
        for (name, value) in &recipe.settings {
            gst.set(elements.codec, name, value);
        }
        let shared = Arc::new(Shared {
            gst,
            outlet: job.outlet.clone(),
            convert: job.convert.clone(),
            codec_input: elements.codec_input,
            status: Mutex::new(Status {
                pushed: 0,
                begun: 0,
                has_output: false,
                has_ended: false,
                is_trusted: false,
                error: None,
            }),
            changed: Condvar::new(),
        });
        let pipeline = Self {
            gst,
            elements,
            shared,
        };
        pipeline.listen()?;
        match pipeline.elements.start() {
            // The bus knows better why.
            Err(error) => Err(pipeline.shared.lock().error.take().unwrap_or(error)),
            Ok(()) => Ok(pipeline),
        }
    }

    fn listen(&self) -> Result<(), DeviceError> {
        let Self { gst, elements, .. } = self;
        let shared = Arc::as_ptr(&self.shared).cast_mut().cast::<c_void>();
        let mut callbacks = SinkCallbacks {
            ended: Some(on_end::<O>),
            preroll: None,
            sample: Some(on_sample::<O>),
            reserved: [null_mut(); 4],
        };
        // SAFETY: the callbacks have the types that they are registered for
        // and `shared` outlives the pipeline, whose threads call them.
        unsafe {
            (gst.gst_app_sink_set_callbacks)(elements.sink, &raw mut callbacks, shared, null());
            let bus = (gst.gst_element_get_bus)(elements.pipeline);
            (gst.gst_bus_set_sync_handler)(bus, Some(on_message::<O>), shared, null());
            gst::release(gst, bus);
            let output = (gst.gst_element_get_static_pad)(elements.source, c"src".as_ptr());
            let input = (gst.gst_element_get_static_pad)(elements.sink, c"sink".as_ptr());
            if output.is_null() || input.is_null() {
                gst::release(gst, output);
                gst::release(gst, input);
                return Err(failure("a pipeline of GStreamer has no ends"));
            }
            (gst.gst_pad_add_probe)(output, gst::PROBE_BUFFER, on_begin::<O>, shared, null());
            (gst.gst_pad_add_probe)(
                input,
                gst::PROBE_QUERY_DOWNSTREAM,
                on_query::<O>,
                shared,
                null(),
            );
            gst::release(gst, output);
            gst::release(gst, input);
        }
        Ok(())
    }

    /// Returns when the codec has begun with the input, so that at most one
    /// waits for it.
    fn push(&self, input: Input) -> Result<(), DeviceError> {
        let Self { gst, elements, .. } = self;
        let number = {
            let mut status = self.shared.lock();
            status.pushed += 1;
            status.pushed
        };
        // SAFETY: live elements. The calls take over the event and the buffer.
        let flow = unsafe {
            // The first is one anyway. Asked for there, GStreamer 1.24 would
            // refuse all later ones of an encoder that moves its times.
            if input.forces_key && number > 1 {
                // It counts for the first frame from this time on.
                let event =
                    (gst.gst_video_event_new_upstream_force_key_unit)(input.buffer.time(), 1, 0);
                (gst.gst_element_send_event)(elements.codec, event);
            }
            (gst.gst_app_src_push_buffer)(elements.source, input.buffer.into_raw())
        };
        if flow != gst::FLOW_OK {
            let error = self.shared.lock().error.clone();
            return Err(error.unwrap_or_else(|| failure("the codec of GStreamer has stopped")));
        }
        self.shared.wait(|status| status.begun >= number)
    }

    fn finish(&self) -> Result<(), DeviceError> {
        // SAFETY: a live element.
        unsafe { (self.gst.gst_app_src_end_of_stream)(self.elements.source) };
        self.shared.wait(|status| status.has_ended)
    }
}

/// # Safety
///
/// `data` is what [`Pipeline::listen`] registered.
unsafe fn shared<'a, O>(data: *mut c_void) -> &'a Shared<O> {
    // SAFETY: guaranteed by the caller; the callbacks return before the
    // pipeline ends.
    unsafe { &*data.cast::<Shared<O>>() }
}

unsafe extern "C" fn on_begin<O>(_pad: Object, _info: *mut ProbeInfo, data: *mut c_void) -> c_int {
    // SAFETY: registered with this data.
    unsafe { shared::<O>(data) }.change(|status| status.begun += 1);
    gst::PROBE_OK
}

/// Tells the codec that pictures may have gaps between their rows, as decoders
/// have them. Otherwise they copy each into another buffer.
unsafe extern "C" fn on_query<O>(_pad: Object, info: *mut ProbeInfo, data: *mut c_void) -> c_int {
    // SAFETY: registered with this data, for queries, which may be changed.
    unsafe {
        let gst = shared::<O>(data).gst;
        let query = (*info).data.cast::<Kinded>();
        if query.is_null() || (*query).kind != gst::QUERY_ALLOCATION {
            return gst::PROBE_OK;
        }
        let kind = (gst.gst_video_meta_api_get_type)();
        (gst.gst_query_add_allocation_meta)(query, kind, null());
    }
    gst::PROBE_HANDLED
}

unsafe extern "C" fn on_sample<O>(sink: Object, data: *mut c_void) -> c_int {
    // SAFETY: registered with this data. The sample is ours.
    let (shared, sample) = unsafe {
        let shared = shared::<O>(data);
        let raw = (shared.gst.gst_app_sink_pull_sample)(sink);
        (shared, Sample::new(shared.gst, raw))
    };
    let Some(sample) = sample else {
        return gst::FLOW_OK;
    };
    match (shared.convert)(&sample, shared.codec_input) {
        Ok(Some(output)) => {
            shared.lock().has_output = true;
            shared.outlet.send(output);
        }
        Ok(None) => {}
        Err(error) => shared.fail(error),
    }
    gst::FLOW_OK
}

unsafe extern "C" fn on_end<O>(_sink: Object, data: *mut c_void) {
    // SAFETY: registered with this data.
    unsafe { shared::<O>(data) }.change(|status| status.has_ended = true);
}

/// Nobody reads the bus, so every message is dropped here.
unsafe extern "C" fn on_message<O>(_bus: Object, message: *mut Kinded, data: *mut c_void) -> c_int {
    // SAFETY: registered with this data. A handler that drops a message has to
    // free it.
    unsafe {
        let shared = shared::<O>(data);
        if (*message).kind == gst::MESSAGE_ERROR {
            let mut error = null_mut();
            (shared.gst.gst_message_parse_error)(message, &raw mut error, null_mut());
            shared.fail(shared.gst.take_error(error));
        }
        (shared.gst.gst_mini_object_unref)(message.cast());
    }
    gst::BUS_DROP
}
