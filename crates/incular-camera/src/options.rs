//! Which camera to open, and how.

use incular_platform::PhysicalSize;

/// Where a camera looks.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Facing {
    /// At the user, who looks at the screen.
    Front,
    /// Away from the user.
    Back,
}

/// One camera of the device.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct CameraInfo {
    id: String,
    name: String,
    facing: Option<Facing>,
}

impl CameraInfo {
    /// For a [`TestCamera`](crate::TestCamera).
    #[must_use]
    pub fn new(id: impl Into<String>, name: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            name: name.into(),
            facing: None,
        }
    }

    #[must_use]
    pub const fn with_facing(mut self, facing: Facing) -> Self {
        self.facing = Some(facing);
        self
    }

    /// Names the camera for [`CameraOptions::camera`], also the next time the
    /// app runs.
    #[must_use]
    pub fn id(&self) -> &str {
        &self.id
    }

    /// What to call it in a menu. Empty where a browser does not tell yet.
    #[must_use]
    pub fn name(&self) -> &str {
        &self.name
    }

    /// `None` for most webcams, whose system cannot know.
    #[must_use]
    pub const fn facing(&self) -> Option<Facing> {
        self.facing
    }
}

/// How [`open_with`](crate::open_with) opens a camera.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CameraOptions {
    pub(crate) id: Option<String>,
    pub(crate) facing: Option<Facing>,
    pub(crate) size: PhysicalSize,
    pub(crate) frame_rate: u32,
}

impl CameraOptions {
    #[must_use]
    pub const fn new() -> Self {
        Self {
            id: None,
            facing: None,
            size: PhysicalSize::new(1280, 720),
            frame_rate: 30,
        }
    }

    /// The camera that looks at the user. Where no camera is known to, such as
    /// on a computer, one that does not tell will do.
    #[must_use]
    pub const fn front(self) -> Self {
        self.facing(Facing::Front)
    }

    /// The camera that looks away from the user, or one that does not tell.
    #[must_use]
    pub const fn back(self) -> Self {
        self.facing(Facing::Back)
    }

    #[must_use]
    pub const fn facing(mut self, facing: Facing) -> Self {
        self.facing = Some(facing);
        self
    }

    /// The camera with this [`CameraInfo::id`], and no other: without it the
    /// answer is
    /// [`Unavailable`](incular_platform::device::DeviceError::Unavailable).
    #[must_use]
    pub fn camera(mut self, id: impl Into<String>) -> Self {
        self.id = Some(id.into());
        self
    }

    /// How large the frames of the preview should be: 1280 by 720 by default,
    /// the longer side first. The camera takes the closest it has.
    #[must_use]
    pub const fn size(mut self, width: u32, height: u32) -> Self {
        self.size = PhysicalSize::new(width, height);
        self
    }

    /// How many frames a second the camera should take: 30 by default. In the
    /// dark it may take fewer, to see more. iPhones take at most what they
    /// usually do at that size, which is 30 for most.
    #[must_use]
    pub const fn frame_rate(mut self, frames: u32) -> Self {
        self.frame_rate = if frames == 0 { 1 } else { frames };
        self
    }

    /// Takes the camera that these options mean out of `cameras`.
    pub(crate) fn choose(&self, mut cameras: Vec<CameraInfo>) -> Option<CameraInfo> {
        let index = match (&self.id, self.facing) {
            (Some(id), _) => cameras.iter().position(|camera| camera.id == *id),
            (None, Some(_)) => cameras
                .iter()
                .position(|camera| camera.facing == self.facing)
                .or_else(|| cameras.iter().position(|camera| camera.facing.is_none())),
            (None, None) => (!cameras.is_empty()).then_some(0),
        };
        index.map(|index| cameras.swap_remove(index))
    }
}

impl Default for CameraOptions {
    fn default() -> Self {
        Self::new()
    }
}
