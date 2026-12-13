//! Sprite placement in a Canvas image atlas.

use incular_core::{Color, Offset, Rect, Size, Transform};

/// A uniform scale and rotation followed by a logical translation.
/// Coefficients match the order used by Flutter's raw atlas arrays.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RSTransform {
    pub scos: f32,
    pub ssin: f32,
    pub tx: f32,
    pub ty: f32,
}

impl RSTransform {
    pub const IDENTITY: Self = Self::new(1., 0., 0., 0.);

    #[must_use]
    pub const fn new(scos: f32, ssin: f32, tx: f32, ty: f32) -> Self {
        Self { scos, ssin, tx, ty }
    }

    /// Maps the sprite-local anchor to the requested destination after
    /// rotating and scaling the geometry around that anchor.
    #[must_use]
    pub fn from_components(rotation: f64, scale: f64, anchor: Offset, destination: Offset) -> Self {
        let (sin, cos) = rotation.sin_cos();
        let (scos, ssin) = (cos * scale, sin * scale);
        let (x, y) = (f64::from(anchor.x), f64::from(anchor.y));
        Self::new(
            scos as f32,
            ssin as f32,
            (f64::from(destination.x) - scos * x + ssin * y) as f32,
            (f64::from(destination.y) - ssin * x - scos * y) as f32,
        )
    }

    #[must_use]
    pub fn as_transform(self) -> Transform {
        Transform::from_coefficients(
            [
                self.scos, self.ssin, -self.ssin, self.scos, self.tx, self.ty,
            ]
            .map(f64::from),
        )
    }
}

/// A region of an atlas and its sprite-local placement.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AtlasSprite {
    source: Rect,
    transform: RSTransform,
    color: Option<Color>,
}

impl AtlasSprite {
    #[must_use]
    pub const fn new(source: Rect, transform: RSTransform) -> Self {
        Self {
            source,
            transform,
            color: None,
        }
    }

    /// Sets the constant blend destination for this sprite, behind its
    /// sampled atlas texel.
    #[must_use]
    pub const fn with_color(mut self, color: Color) -> Self {
        self.color = Some(color);
        self
    }

    #[must_use]
    pub const fn color(self) -> Option<Color> {
        self.color
    }

    #[must_use]
    pub const fn source(self) -> Rect {
        self.source
    }

    #[must_use]
    pub const fn transform(self) -> RSTransform {
        self.transform
    }
}

/// A malformed packed atlas input. Recording is all-or-nothing for malformed
/// arrays; no sprites are appended before validation succeeds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RawAtlasError {
    TransformLength { entries: usize },
    SourceLength { entries: usize },
    SpriteCount { transforms: usize, sources: usize },
    ColorCount { sprites: usize, colors: usize },
    InvalidTransform { sprite: usize },
    InvalidSource { sprite: usize },
}

impl std::fmt::Display for RawAtlasError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::TransformLength { entries } => write!(
                f,
                "atlas transform array has {entries} entries; expected groups of four"
            ),
            Self::SourceLength { entries } => write!(
                f,
                "atlas source array has {entries} entries; expected groups of four"
            ),
            Self::SpriteCount {
                transforms,
                sources,
            } => write!(
                f,
                "atlas has {transforms} transforms but {sources} source rectangles"
            ),
            Self::ColorCount { sprites, colors } => {
                write!(f, "atlas has {sprites} sprites but {colors} colors")
            }
            Self::InvalidTransform { sprite } => write!(
                f,
                "atlas transform {sprite} contains a non-finite coefficient"
            ),
            Self::InvalidSource { sprite } => write!(
                f,
                "atlas source rectangle {sprite} is inverted or non-finite"
            ),
        }
    }
}

impl std::error::Error for RawAtlasError {}

pub(crate) fn unpack_atlas_sprites<'a>(
    transforms: &'a [f32],
    sources: &'a [f32],
    colors: Option<&'a [u32]>,
) -> Result<impl Iterator<Item = AtlasSprite> + 'a, RawAtlasError> {
    if !transforms.len().is_multiple_of(4) {
        return Err(RawAtlasError::TransformLength {
            entries: transforms.len(),
        });
    }
    if !sources.len().is_multiple_of(4) {
        return Err(RawAtlasError::SourceLength {
            entries: sources.len(),
        });
    }
    let count = transforms.len() / 4;
    if sources.len() / 4 != count {
        return Err(RawAtlasError::SpriteCount {
            transforms: count,
            sources: sources.len() / 4,
        });
    }
    if let Some(colors) = colors
        && colors.len() != count
    {
        return Err(RawAtlasError::ColorCount {
            sprites: count,
            colors: colors.len(),
        });
    }
    let parse = move |(index, (&[c, s, x, y], &[l, t, r, b])): (usize, (&[f32; 4], &[f32; 4]))| {
        if ![c, s, x, y].into_iter().all(f32::is_finite) {
            return Err(RawAtlasError::InvalidTransform { sprite: index });
        }
        let Some(size) = Size::maybe_new(r - l, b - t) else {
            return Err(RawAtlasError::InvalidSource { sprite: index });
        };
        if ![l, t, r, b].into_iter().all(f32::is_finite) {
            return Err(RawAtlasError::InvalidSource { sprite: index });
        }
        let sprite = AtlasSprite::new(
            Rect::from_origin_size(Offset::new(l, t), size),
            RSTransform::new(c, s, x, y),
        );
        Ok(if let Some(colors) = colors {
            let [a, r, g, b] = colors[index].to_be_bytes();
            sprite.with_color(Color::rgba(r, g, b, a))
        } else {
            sprite
        })
    };
    let records = transforms
        .as_chunks::<4>()
        .0
        .iter()
        .zip(sources.as_chunks::<4>().0)
        .enumerate();
    for item in records.clone() {
        parse(item)?;
    }
    Ok(records.map(move |item| parse(item).expect("immutable atlas arrays were validated above")))
}
