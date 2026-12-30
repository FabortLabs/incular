//! X servers, which show every app the whole screen. A thread for each capture
//! copies it whenever something on it has changed.

use super::memory::{self, Mapping};
use crate::{CaptureOptions, DisplayInfo, ScreenCapture, output::Output};
use incular_platform::{
    PhysicalSize,
    device::{DeviceError, DeviceReply},
};
use incular_video::{FramePlanes, PixelPlane, RgbLayout, VideoFrame};
use std::{
    os::fd::AsFd as _,
    sync::{Arc, Mutex, PoisonError, Weak, mpsc},
    thread,
    time::Instant,
};
use x11rb::{
    connection::{Connection as _, RequestConnection as _},
    errors::{ConnectError, ConnectionError, ReplyError, ReplyOrIdError},
    protocol::{
        ErrorKind, Event,
        damage::{self, ConnectionExt as _, ReportLevel},
        randr::{self, ConnectionExt as _},
        shm::{self, ConnectionExt as _},
        xfixes::{self, ConnectionExt as _},
        xproto::{ConnectionExt as _, ImageFormat, ImageOrder, Window},
    },
    rust_connection::RustConnection,
};

const ALL_PLANES: u32 = !0;

/// The most frames in use at once. More only fill the memory of an app that
/// collects them.
const MOST_BUFFERS: usize = 8;

fn connect_error(error: ConnectError) -> DeviceError {
    tracing::warn!("cannot reach the X server: {error}");
    DeviceError::Unavailable
}

fn reply_error(error: ReplyError) -> DeviceError {
    match error {
        ReplyError::ConnectionError(_) => DeviceError::Unavailable,
        ReplyError::X11Error(error) => DeviceError::Platform {
            code: error.error_code.into(),
            message: format!("the X server refused: {:?}", error.error_kind),
        },
    }
}

fn connection_error(error: ConnectionError) -> DeviceError {
    reply_error(error.into())
}

fn id_error(error: ReplyOrIdError) -> DeviceError {
    match error {
        ReplyOrIdError::IdsExhausted => DeviceError::Unavailable,
        ReplyOrIdError::ConnectionError(error) => connection_error(error),
        ReplyOrIdError::X11Error(error) => reply_error(ReplyError::X11Error(error)),
    }
}

/// A part of the root window.
#[derive(Clone, Copy, PartialEq, Eq)]
struct Area {
    x: i16,
    y: i16,
    width: u16,
    height: u16,
}

impl Area {
    fn size(self) -> PhysicalSize {
        PhysicalSize::new(self.width.into(), self.height.into())
    }

    fn overlaps(self, other: Self) -> bool {
        let meet = |start: i16, length: u16, other: i16, other_length: u16| {
            i32::from(start) < i32::from(other) + i32::from(other_length)
                && i32::from(other) < i32::from(start) + i32::from(length)
        };
        meet(self.x, self.width, other.x, other.width)
            && meet(self.y, self.height, other.y, other.height)
    }
}

struct Display {
    name: String,
    area: Area,
}

/// The displays, the main one first.
fn find_displays(connection: &RustConnection, root: Window) -> Result<Vec<Display>, DeviceError> {
    // Monitors are new in version 1.5.
    let has_monitors = connection
        .extension_information(randr::X11_EXTENSION_NAME)
        .map_err(connection_error)?
        .is_some()
        && connection
            .randr_query_version(1, 5)
            .map_err(connection_error)?
            .reply()
            .is_ok_and(|version| (version.major_version, version.minor_version) >= (1, 5));
    let mut displays = Vec::new();
    if has_monitors {
        let mut monitors = connection
            .randr_get_monitors(root, true)
            .map_err(connection_error)?
            .reply()
            .map_err(reply_error)?
            .monitors;
        monitors.sort_by_key(|monitor| !monitor.primary);
        for monitor in monitors {
            let name = connection
                .get_atom_name(monitor.name)
                .map_err(connection_error)?
                .reply()
                .map_err(reply_error)?
                .name;
            displays.push(Display {
                name: String::from_utf8_lossy(&name).into_owned(),
                area: Area {
                    x: monitor.x,
                    y: monitor.y,
                    width: monitor.width,
                    height: monitor.height,
                },
            });
        }
    }
    if displays.is_empty() {
        let whole = connection
            .get_geometry(root)
            .map_err(connection_error)?
            .reply()
            .map_err(reply_error)?;
        displays.push(Display {
            name: "screen".into(),
            area: Area {
                x: 0,
                y: 0,
                width: whole.width,
                height: whole.height,
            },
        });
    }
    Ok(displays)
}

pub(super) fn displays() -> Result<Vec<DisplayInfo>, DeviceError> {
    let (connection, screen) = RustConnection::connect(None).map_err(connect_error)?;
    let root = connection.setup().roots[screen].root;
    let displays = find_displays(&connection, root)?;
    let info = |display: Display| {
        DisplayInfo::new(display.name.clone(), display.name, display.area.size())
    };
    Ok(displays.into_iter().map(info).collect())
}

/// Captures the display that the options name, or the main one.
pub(super) fn start(options: CaptureOptions, reply: DeviceReply<Option<ScreenCapture>>) {
    // Without a thread, the dropped reply answers.
    drop(
        thread::Builder::new()
            .name("incular-screen".into())
            .spawn(move || run(&options, reply)),
    );
}

fn run(options: &CaptureOptions, reply: DeviceReply<Option<ScreenCapture>>) {
    let mut screen = match Screen::open(options) {
        Ok(screen) => screen,
        Err(error) => return reply.send(Err(error)),
    };
    let output = Output::new();
    // The capture has the other end: when it goes, the wait below ends.
    let (running, dropped) = mpsc::channel::<()>();
    reply.send(Ok(Some(ScreenCapture::new(
        output.clone(),
        Mutex::new(running),
    ))));
    let interval = options.interval();
    let started = Instant::now();
    let mut next = started;
    loop {
        match screen.capture() {
            Ok(Some(frame)) => output.show(frame.with_timestamp(started.elapsed())),
            Ok(None) => {}
            Err(error) => return output.fail(error),
        }
        // After a frame that took too long, the clock starts anew.
        next = (next + interval).max(Instant::now());
        let wait = next.saturating_duration_since(Instant::now());
        if dropped.recv_timeout(wait) != Err(mpsc::RecvTimeoutError::Timeout) {
            return;
        }
    }
}

struct Pointer {
    image: xfixes::GetCursorImageReply,
    position: (i16, i16),
}

impl Pointer {
    fn area(&self) -> Area {
        let start = |place: i16, hot: u16| place.saturating_sub_unsigned(hot);
        Area {
            x: start(self.position.0, self.image.xhot),
            y: start(self.position.1, self.image.yhot),
            width: self.image.width,
            height: self.image.height,
        }
    }
}

struct Screen {
    connection: Arc<RustConnection>,
    root: Window,
    layout: RgbLayout,
    /// The name of the display.
    name: String,
    area: Area,
    /// Tells what has changed. Without it, every frame may have.
    damage: Option<damage::Damage>,
    /// `None` if it is left out, or if the server cannot show it.
    pointer: Option<Pointer>,
    /// `None` if the server cannot share memory, as over a network.
    buffers: Option<Buffers>,
    has_changed: bool,
}

impl Screen {
    fn open(options: &CaptureOptions) -> Result<Self, DeviceError> {
        let (connection, number) = RustConnection::connect(None).map_err(connect_error)?;
        let connection = Arc::new(connection);
        let setup = connection.setup();
        let root = setup.roots[number].root;
        let layout = layout(setup, number).ok_or(DeviceError::Unsupported)?;
        let mut displays = find_displays(&connection, root)?.into_iter();
        let display = match &options.display {
            Some(wanted) => displays.find(|display| display.name == *wanted),
            None => displays.next(),
        };
        let display = display.ok_or(DeviceError::Unavailable)?;
        let has = |name| {
            let found = connection.extension_information(name);
            found
                .map(|extension| extension.is_some())
                .map_err(connection_error)
        };
        if has(randr::X11_EXTENSION_NAME)? {
            let mask = randr::NotifyMask::SCREEN_CHANGE | randr::NotifyMask::CRTC_CHANGE;
            connection
                .randr_select_input(root, mask)
                .map_err(connection_error)?;
        }
        let has_xfixes = has(xfixes::X11_EXTENSION_NAME)?;
        if has_xfixes {
            // The server wants to be asked before it answers anything else.
            connection
                .xfixes_query_version(4, 0)
                .map_err(connection_error)?
                .reply()
                .map_err(reply_error)?;
        }
        let damage = if has_xfixes && has(damage::X11_EXTENSION_NAME)? {
            connection
                .damage_query_version(1, 1)
                .map_err(connection_error)?
                .reply()
                .map_err(reply_error)?;
            let id = connection.generate_id().map_err(id_error)?;
            connection
                .damage_create(id, root, ReportLevel::BOUNDING_BOX)
                .map_err(connection_error)?;
            Some(id)
        } else {
            None
        };
        let pointer = if !options.has_pointer {
            None
        } else if has_xfixes {
            connection
                .xfixes_select_cursor_input(root, xfixes::CursorNotifyMask::DISPLAY_CURSOR)
                .map_err(connection_error)?;
            pointer(&connection)?
        } else {
            tracing::warn!("this X server does not show the pointer to a screen capture");
            None
        };
        let buffers = has(shm::X11_EXTENSION_NAME)? && {
            let version = connection.shm_query_version().map_err(connection_error)?;
            let version = version.reply().map_err(reply_error)?;
            // Descriptors are new in version 1.2.
            (version.major_version, version.minor_version) >= (1, 2)
        };
        Ok(Self {
            buffers: buffers.then(|| Buffers::new(connection.clone())),
            connection,
            root,
            layout,
            name: display.name,
            area: display.area,
            damage,
            pointer,
            has_changed: true,
        })
    }

    /// A picture of the display, if it has changed since the last.
    fn capture(&mut self) -> Result<Option<VideoFrame>, DeviceError> {
        self.look()?;
        if !self.has_changed {
            return Ok(None);
        }
        if let Some(damage) = self.damage {
            // Before the picture is taken: what changes later is reported
            // again.
            self.connection
                .damage_subtract(damage, x11rb::NONE, x11rb::NONE)
                .map_err(connection_error)?;
        }
        let frame = match self.picture() {
            Ok(Some(frame)) => frame,
            // The app holds all of the buffers. It gets the change later.
            Ok(None) => return Ok(None),
            // The display became smaller a moment ago. The news of it is on
            // its way.
            Err(ReplyError::X11Error(error)) if error.error_kind == ErrorKind::Match => {
                return Ok(None);
            }
            Err(error) => return Err(reply_error(error)),
        };
        self.has_changed = self.damage.is_none();
        Ok(Some(frame))
    }

    /// Reads what the server has reported.
    fn look(&mut self) -> Result<(), DeviceError> {
        let (mut has_moved, mut has_new_pointer) = (false, false);
        while let Some(event) = self.connection.poll_for_event().map_err(connection_error)? {
            match event {
                Event::DamageNotify(event) => {
                    self.has_changed |= self.area.overlaps(Area {
                        x: event.area.x,
                        y: event.area.y,
                        width: event.area.width,
                        height: event.area.height,
                    });
                }
                Event::RandrScreenChangeNotify(_) | Event::RandrNotify(_) => has_moved = true,
                Event::XfixesCursorNotify(_) => has_new_pointer = true,
                Event::Error(error) => tracing::debug!("the X server refused: {error:?}"),
                _ => {}
            }
        }
        if has_moved {
            let mut displays = find_displays(&self.connection, self.root)?.into_iter();
            let display = displays.find(|display| display.name == self.name);
            // Its plug was pulled.
            let area = display.ok_or(DeviceError::Unavailable)?.area;
            self.has_changed |= area != self.area;
            self.area = area;
        }
        if self.pointer.is_some() {
            if has_new_pointer {
                self.pointer = pointer(&self.connection)?;
                self.has_changed = true;
            } else {
                let place = self
                    .connection
                    .query_pointer(self.root)
                    .map_err(connection_error)?
                    .reply()
                    .map_err(reply_error)?;
                let place = (place.root_x, place.root_y);
                if let Some(pointer) = &mut self.pointer
                    && pointer.position != place
                {
                    let before = pointer.area();
                    pointer.position = place;
                    self.has_changed |=
                        self.area.overlaps(before) || self.area.overlaps(pointer.area());
                }
            }
        }
        Ok(())
    }

    fn picture(&mut self) -> Result<Option<VideoFrame>, ReplyError> {
        let Area {
            x,
            y,
            width,
            height,
        } = self.area;
        let size = self.area.size();
        let stride = size.width * 4;
        let shared = self.buffers.as_mut().map(|buffers| buffers.take(size));
        let frame = match shared {
            Some(Ok(None)) => return Ok(None),
            Some(Ok(Some(mut buffer))) => {
                let segment = buffer.segment.as_mut().expect("only a drop takes it");
                self.connection
                    .shm_get_image(
                        self.root,
                        x,
                        y,
                        width,
                        height,
                        ALL_PLANES,
                        ImageFormat::Z_PIXMAP.into(),
                        segment.id,
                        0,
                    )?
                    .reply()?;
                self.draw_pointer(segment.memory.bytes_mut());
                VideoFrame::from_planes(self.layout, size, buffer)
            }
            other => {
                if let Some(Err(error)) = other {
                    tracing::debug!("the X server shares no memory: {error}");
                    self.buffers = None;
                }
                let mut pixels = self
                    .connection
                    .get_image(
                        ImageFormat::Z_PIXMAP,
                        self.root,
                        x,
                        y,
                        width,
                        height,
                        ALL_PLANES,
                    )?
                    .reply()?
                    .data;
                self.draw_pointer(&mut pixels);
                VideoFrame::from_planes(self.layout, size, Copied { pixels, stride })
            }
        };
        Ok(Some(frame.expect("the server fills the whole picture")))
    }

    /// Draws the pointer over the picture, which the server leaves out.
    fn draw_pointer(&self, picture: &mut [u8]) {
        let Some(Pointer { image, position }) = &self.pointer else {
            return;
        };
        let (width, height) = (i32::from(self.area.width), i32::from(self.area.height));
        let left = i32::from(position.0) - i32::from(image.xhot) - i32::from(self.area.x);
        let top = i32::from(position.1) - i32::from(image.yhot) - i32::from(self.area.y);
        let rows = image
            .cursor_image
            .chunks_exact(usize::from(image.width).max(1));
        for (y, row) in (top..).zip(rows) {
            if !(0..height).contains(&y) {
                continue;
            }
            for (x, pixel) in (left..).zip(row) {
                if !(0..width).contains(&x) || *pixel == 0 {
                    continue;
                }
                let place = (y * width + x) as usize * 4;
                let Some(under) = picture.get_mut(place..place + 4) else {
                    return;
                };
                // Its colors are multiplied with its alpha already.
                let [mut blue, green, mut red, alpha] = pixel.to_le_bytes();
                if self.layout == RgbLayout::Rgba {
                    std::mem::swap(&mut blue, &mut red);
                }
                for (under, over) in under.iter_mut().zip([blue, green, red]) {
                    let shown = u32::from(*under) * (255 - u32::from(alpha)) / 255;
                    *under = over.saturating_add(shown as u8);
                }
            }
        }
    }
}

fn pointer(connection: &RustConnection) -> Result<Option<Pointer>, DeviceError> {
    let image = connection
        .xfixes_get_cursor_image()
        .map_err(connection_error)?
        .reply()
        .map_err(reply_error)?;
    Ok(Some(Pointer {
        position: (image.x, image.y),
        image,
    }))
}

/// How the pixels of the root window lie in memory. `None` for the rare screens
/// of fewer or more than 8 bits a color.
fn layout(setup: &x11rb::protocol::xproto::Setup, screen: usize) -> Option<RgbLayout> {
    let screen = &setup.roots[screen];
    let format = setup
        .pixmap_formats
        .iter()
        .find(|format| format.depth == screen.root_depth)?;
    if format.bits_per_pixel != 32 || setup.image_byte_order != ImageOrder::LSB_FIRST {
        return None;
    }
    let mut visuals = screen
        .allowed_depths
        .iter()
        .flat_map(|depth| &depth.visuals);
    let visual = visuals.find(|visual| visual.visual_id == screen.root_visual)?;
    match (visual.red_mask, visual.green_mask, visual.blue_mask) {
        (0xff_0000, 0xff00, 0xff) => Some(RgbLayout::Bgra),
        (0xff, 0xff00, 0xff_0000) => Some(RgbLayout::Rgba),
        _ => None,
    }
}

/// A picture that came over the connection.
struct Copied {
    pixels: Vec<u8>,
    stride: u32,
}

impl FramePlanes for Copied {
    fn plane(&self, _index: usize) -> PixelPlane<'_> {
        PixelPlane {
            data: &self.pixels,
            stride: self.stride,
        }
    }
}

/// Memory that the server writes to.
struct Segment {
    id: shm::Seg,
    memory: Mapping,
    size: PhysicalSize,
    connection: Arc<RustConnection>,
}

impl Drop for Segment {
    fn drop(&mut self) {
        // Fails only without a server, which has forgotten it then.
        let _ = self.connection.shm_detach(self.id);
        let _ = self.connection.flush();
    }
}

/// Memory for the pictures, which is used again.
struct Buffers {
    connection: Arc<RustConnection>,
    spare: Arc<Mutex<Vec<Segment>>>,
    /// Counts those that exist.
    all: Vec<Weak<()>>,
}

/// A buffer that a frame uses. [`Buffers`] gets it back afterwards.
struct Taken {
    segment: Option<Segment>,
    spare: Weak<Mutex<Vec<Segment>>>,
    _count: Arc<()>,
}

impl Buffers {
    fn new(connection: Arc<RustConnection>) -> Self {
        Self {
            connection,
            spare: Arc::default(),
            all: Vec::new(),
        }
    }

    /// `None` while the app holds on to too many.
    fn take(&mut self, size: PhysicalSize) -> Result<Option<Taken>, Box<dyn std::error::Error>> {
        self.all.retain(|count| count.strong_count() > 0);
        if self.all.len() >= MOST_BUFFERS {
            return Ok(None);
        }
        let known = {
            let mut spare = self.spare.lock().unwrap_or_else(PoisonError::into_inner);
            // The display had another size.
            spare.retain(|segment| segment.size == size);
            spare.pop()
        };
        let segment = match known {
            Some(segment) => segment,
            None => self.allocate(size)?,
        };
        let count = Arc::new(());
        self.all.push(Arc::downgrade(&count));
        Ok(Some(Taken {
            segment: Some(segment),
            spare: Arc::downgrade(&self.spare),
            _count: count,
        }))
    }

    fn allocate(&self, size: PhysicalSize) -> Result<Segment, Box<dyn std::error::Error>> {
        let length = size.width as usize * size.height as usize * 4;
        let shared = memory::allocate(length)?;
        let memory = Mapping::new(shared.as_fd(), 0, length, true)?;
        let id = self.connection.generate_id()?;
        self.connection.shm_attach_fd(id, shared, false)?.check()?;
        Ok(Segment {
            id,
            memory,
            size,
            connection: self.connection.clone(),
        })
    }
}

impl FramePlanes for Taken {
    fn plane(&self, _index: usize) -> PixelPlane<'_> {
        let segment = self.segment.as_ref().expect("only a drop takes it");
        PixelPlane {
            data: segment.memory.bytes(),
            stride: segment.size.width * 4,
        }
    }
}

impl Drop for Taken {
    fn drop(&mut self) {
        // Afterwards nobody needs it, and it goes too.
        if let (Some(spare), Some(segment)) = (self.spare.upgrade(), self.segment.take()) {
            let mut spare = spare.lock().unwrap_or_else(PoisonError::into_inner);
            spare.push(segment);
        }
    }
}
