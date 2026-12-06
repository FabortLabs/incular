//! Validated indexed triangle geometry recorded by Canvas.

use std::{fmt, sync::Arc};

use incular_core::{Color, Offset, Rect, Size};

use crate::PathId;

/// How consecutive indices (or positions when unindexed) assemble triangles.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum VertexMode {
    #[default]
    Triangles,
    TriangleStrip,
    TriangleFan,
}

/// A rejected vertex mesh; no drawing is recorded.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VerticesError {
    NonFinitePosition,
    IndexOutOfRange,
    ColorCountMismatch,
    MissingColors,
    TextureCoordinateCountMismatch,
    NonFiniteTextureCoordinate,
    GradientRequired,
    TooLarge,
}

impl fmt::Display for VerticesError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::NonFinitePosition => "vertex positions and bounds must be finite",
            Self::IndexOutOfRange => "vertex index is not in the position array",
            Self::ColorCountMismatch => "one color is required per vertex position",
            Self::MissingColors => "the mesh has no vertex colors",
            Self::TextureCoordinateCountMismatch => "one texture coordinate is required per vertex",
            Self::NonFiniteTextureCoordinate => "texture coordinates must be finite",
            Self::GradientRequired => "the mesh shader must be a gradient",
            Self::TooLarge => "mesh exceeds the 32-bit vertex or index limit",
        })
    }
}

impl std::error::Error for VerticesError {}

/// An immutable triangle mesh with a stable backend cache identity.
/// Clones share the positions and normalized triangle indices.
#[derive(Clone, Debug)]
pub struct Vertices(Arc<Geometry>);

#[derive(Debug)]
struct Geometry {
    id: PathId,
    positions: Arc<[Offset]>,
    triangles: Arc<[u32]>,
    colors: Option<Arc<[Color]>>,
    texture: Option<Arc<[Offset]>>,
    bounds: Rect,
}

impl PartialEq for Vertices {
    fn eq(&self, other: &Self) -> bool {
        self.0.id == other.0.id
    }
}

impl Vertices {
    /// Builds hard-edged triangles, optionally indexing the positions with
    /// 16-bit indices as in Flutter. Incomplete trailing triangles are ignored.
    ///
    /// # Errors
    ///
    /// Returns an error for nonfinite positions, out-of-bounds indices,
    /// or meshes that cannot fit in the portable index range.
    pub fn new(
        mode: VertexMode,
        positions: &[Offset],
        indices: Option<&[u16]>,
    ) -> Result<Self, VerticesError> {
        if positions.len() > u32::MAX as usize {
            return Err(VerticesError::TooLarge);
        }
        if positions
            .iter()
            .any(|p| !p.x.is_finite() || !p.y.is_finite())
        {
            return Err(VerticesError::NonFinitePosition);
        }
        if indices.is_some_and(|indices| {
            indices
                .iter()
                .any(|&index| usize::from(index) >= positions.len())
        }) {
            return Err(VerticesError::IndexOutOfRange);
        }

        // Flutter treats an explicitly empty index buffer as unindexed.
        let indices = indices.filter(|indices| !indices.is_empty());
        let count = indices.map_or(positions.len(), <[u16]>::len);
        let index = |i: usize| indices.map_or(i as u32, |indices| u32::from(indices[i]));
        let triangle_count = match mode {
            VertexMode::Triangles => count / 3,
            VertexMode::TriangleStrip | VertexMode::TriangleFan => count.saturating_sub(2),
        };
        let capacity = triangle_count
            .checked_mul(3)
            .filter(|&size| size <= u32::MAX as usize)
            .ok_or(VerticesError::TooLarge)?;
        let mut triangles = Vec::with_capacity(capacity);
        for i in 0..triangle_count {
            let vertices = match mode {
                VertexMode::Triangles => [index(i * 3), index(i * 3 + 1), index(i * 3 + 2)],
                VertexMode::TriangleFan => [index(0), index(i + 1), index(i + 2)],
                VertexMode::TriangleStrip if i % 2 == 0 => [index(i), index(i + 1), index(i + 2)],
                VertexMode::TriangleStrip => [index(i + 1), index(i), index(i + 2)],
            };
            triangles.extend(vertices);
        }

        let bounds = if let Some((&first, rest)) = positions.split_first() {
            let (min, max) = rest.iter().fold((first, first), |(min, max), p| {
                (
                    Offset::new(min.x.min(p.x), min.y.min(p.y)),
                    Offset::new(max.x.max(p.x), max.y.max(p.y)),
                )
            });
            let size = Size::maybe_new(max.x - min.x, max.y - min.y)
                .ok_or(VerticesError::NonFinitePosition)?;
            Rect::from_origin_size(min, size)
        } else {
            Rect::default()
        };
        Ok(Self(Arc::new(Geometry {
            id: crate::paths::next_path_id(),
            positions: positions.into(),
            triangles: triangles.into(),
            colors: None,
            texture: None,
            bounds,
        })))
    }

    /// Adds one color per local vertex. Indices address both its color and position.
    ///
    /// # Errors
    ///
    /// Returns an error when the color count disagrees with the position count.
    pub fn with_colors(&self, colors: &[Color]) -> Result<Self, VerticesError> {
        if colors.len() != self.positions().len() {
            return Err(VerticesError::ColorCountMismatch);
        }
        Ok(Self(Arc::new(Geometry {
            id: crate::paths::next_path_id(),
            positions: self.0.positions.clone(),
            triangles: self.0.triangles.clone(),
            colors: Some(colors.into()),
            texture: self.0.texture.clone(),
            bounds: self.0.bounds,
        })))
    }

    /// Adds one explicit shader coordinate per vertex. Without them, the
    /// mesh position also serves as the shader coordinate.
    ///
    /// # Errors
    ///
    /// Returns an error for a coordinate count mismatch or a nonfinite coordinate.
    pub fn with_texture_coordinates(&self, texture: &[Offset]) -> Result<Self, VerticesError> {
        if texture.len() != self.positions().len() {
            return Err(VerticesError::TextureCoordinateCountMismatch);
        }
        if texture.iter().any(|p| !p.x.is_finite() || !p.y.is_finite()) {
            return Err(VerticesError::NonFiniteTextureCoordinate);
        }
        Ok(Self(Arc::new(Geometry {
            id: crate::paths::next_path_id(),
            positions: self.0.positions.clone(),
            triangles: self.0.triangles.clone(),
            colors: self.0.colors.clone(),
            texture: Some(texture.into()),
            bounds: self.0.bounds,
        })))
    }

    /// Explicit local shader coordinates, when supplied.
    #[must_use]
    pub fn texture_coordinates(&self) -> Option<&[Offset]> {
        self.0.texture.as_deref()
    }

    /// Per-vertex colors, when supplied by the caller.
    #[must_use]
    pub fn colors(&self) -> Option<&[Color]> {
        self.0.colors.as_deref()
    }

    /// Bounds of the supplied positions, including any unused positions.
    #[must_use]
    pub fn bounds(&self) -> Rect {
        self.0.bounds
    }

    /// Local position array.
    #[must_use]
    pub fn positions(&self) -> &[Offset] {
        &self.0.positions
    }

    /// Ordered index triples, preserving overlaps and shared edges.
    #[must_use]
    pub fn triangle_indices(&self) -> &[u32] {
        &self.0.triangles
    }

    /// Cache identity from the same namespace as other retained path meshes.
    #[doc(hidden)]
    #[must_use]
    pub fn mesh_id(&self) -> PathId {
        self.0.id
    }
}
