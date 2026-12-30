use incular_config::EdgeInsets;
use incular_core::Size;

const PIXELS_PER_INCH: f32 = 96.;
const MILLIMETERS_PER_INCH: f32 = 25.4;

/// The paper of a page and the empty border around its content, in logical
/// pixels, 96 to the inch.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PageFormat {
    size: Size,
    margin: EdgeInsets,
}

impl PageFormat {
    pub const A3: Self = Self::millimeters(297., 420.);
    pub const A4: Self = Self::millimeters(210., 297.);
    pub const A5: Self = Self::millimeters(148., 210.);
    pub const LETTER: Self = Self::inches(8.5, 11.);
    pub const LEGAL: Self = Self::inches(8.5, 14.);

    /// Paper of any size, with the margin of the constants: half an inch.
    #[must_use]
    pub const fn new(size: Size) -> Self {
        Self {
            size,
            margin: EdgeInsets::all(PIXELS_PER_INCH / 2.),
        }
    }

    #[must_use]
    pub const fn millimeters(width: f32, height: f32) -> Self {
        Self::inches(width / MILLIMETERS_PER_INCH, height / MILLIMETERS_PER_INCH)
    }

    #[must_use]
    pub const fn inches(width: f32, height: f32) -> Self {
        Self::new(Size {
            width: width * PIXELS_PER_INCH,
            height: height * PIXELS_PER_INCH,
        })
    }

    /// The same paper turned on its side. The margins stay where they are.
    #[must_use]
    pub const fn landscape(self) -> Self {
        let Size { width, height } = self.size;
        Self {
            size: if width < height {
                Size {
                    width: height,
                    height: width,
                }
            } else {
                self.size
            },
            margin: self.margin,
        }
    }

    /// Leaves this much empty around the content. Few printers reach the
    /// edge of the paper.
    #[must_use]
    pub const fn margin(mut self, margin: EdgeInsets) -> Self {
        self.margin = margin;
        self
    }

    /// The whole paper.
    #[must_use]
    pub const fn size(&self) -> Size {
        self.size
    }

    #[must_use]
    pub const fn margins(&self) -> EdgeInsets {
        self.margin
    }

    /// What the margins leave for widgets.
    #[must_use]
    pub fn content_size(&self) -> Size {
        let EdgeInsets {
            left,
            top,
            right,
            bottom,
        } = self.margin;
        Size {
            width: (self.size.width - left - right).max(0.),
            height: (self.size.height - top - bottom).max(0.),
        }
    }
}

/// [`PageFormat::A4`].
impl Default for PageFormat {
    fn default() -> Self {
        Self::A4
    }
}
