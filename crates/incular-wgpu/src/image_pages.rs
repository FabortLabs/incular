//! Small, equal-sized nearest-sampled icons can share one vertical RGBA
//! texture. The shader adds the row offset *after* the local texel choice:
//! no gutter, edge bleed, or loss of precision at an exact texel boundary.
//! Pages are immutable. A new decode always has a new id, never a recycled
//! row, so an older submission can keep reading the previous version.
use crate::prelude::*;
use crate::{ATLAS_PAGE_SIZE, SharedGpuContext};
use incular_core::fast_hash::FastHashMap;
use incular_image::WeakImageHandle;

const MIN_IMAGES: usize = 4;
const MAX_IMAGES: usize = 64;
const MAX_PAGES: usize = 8;
const MAX_SIDE: u32 = 64;

pub(crate) fn page_sized(image: &ImageHandle) -> bool {
    image.decoded().width() <= MAX_SIDE && image.decoded().height() <= MAX_SIDE
}

/// No more than eight 64 x 1024 RGBA8 pages (2 MiB of decoded staging
/// per device). GPU copies go through the ordinary shared texture budget.
pub(crate) struct ImagePage {
    texture: ImageHandle,
    sources: FastHashMap<ImageId, (u32, WeakImageHandle)>,
}

impl ImagePage {
    pub(crate) fn bytes(&self) -> u64 {
        self.texture.decoded().pixels().len() as u64
    }
    pub(crate) fn texture_for(&self, image: ImageId) -> Option<ImageId> {
        self.sources.contains_key(&image).then(|| self.texture.id())
    }

    pub(crate) fn live(&self) -> bool {
        self.sources.values().any(|(_, owner)| !owner.is_dropped())
    }
}

#[derive(Default)]
pub(crate) struct ImageRun {
    remaining: usize,
    page: Option<ImageHandle>,
    offsets: Vec<Option<u32>>,
}

impl ImageRun {
    /// Scan each group just once, including groups that cannot be packed.
    /// Only consecutive plain nearest Image commands count. A tint, clip,
    /// filter or picture boundary ends the run, so neither the empty-clip
    /// gate nor picture capture can change mid-run. Recursive lowering has
    /// its own cursor. Keep this call before any per-image culling.
    pub(crate) fn next<'a>(
        &'a mut self,
        shared: &SharedGpuContext,
        commands: &[PaintCommand],
    ) -> Option<(&'a ImageHandle, u32)> {
        if self.remaining == 0 {
            let first = nearest(commands.first()?)?;
            if commands.len() < MIN_IMAGES || nearest(&commands[1]).is_none() {
                return None;
            }
            let (w, h) = (first.decoded().width(), first.decoded().height());
            if !page_sized(first) {
                return None;
            }
            // A renderer is only created if it supports ATLAS_PAGE_SIZE.
            let limit = MAX_IMAGES.min(usize::from(ATLAS_PAGE_SIZE) / h as usize);
            let count = commands
                .iter()
                .take(limit)
                .map_while(nearest)
                .take_while(|i| i.decoded().width() == w && i.decoded().height() == h)
                .count();
            self.remaining = count;
            self.page = None;
            self.offsets.clear();
            if count >= MIN_IMAGES
                && commands[..count]
                    .iter()
                    .filter_map(nearest)
                    .any(|other| other.id() != first.id())
            {
                self.page = shared.icon_page(&commands[..count], w, h, &mut self.offsets);
            }
        }
        self.remaining -= 1;
        let page = self.page.as_ref()?;
        self.offsets.pop().flatten().map(|y| (page, y))
    }
}

fn nearest(command: &PaintCommand) -> Option<&ImageHandle> {
    match command {
        PaintCommand::Image {
            image,
            sampling: ImageSampling::Nearest,
            ..
        } => Some(image),
        _ => None,
    }
}

impl SharedGpuContext {
    fn icon_page(
        &self,
        commands: &[PaintCommand],
        w: u32,
        h: u32,
        offsets: &mut Vec<Option<u32>>,
    ) -> Option<ImageHandle> {
        let images = || commands.iter().rev().filter_map(nearest);
        let mut resources = self.inner.resources.lock().expect("shared resource lock");
        // Prefer a page even after the caller reorders its images or changes
        // one icon. Unmatched draws retain their own texture and position.
        for page in &resources.image_pages {
            offsets.clear();
            offsets
                .extend(images().map(|image| page.sources.get(&image.id()).map(|(row, _)| *row)));
            if offsets.iter().any(Option::is_some) {
                return Some(page.texture.clone());
            }
        }
        if resources.image_pages.len() >= MAX_PAGES
            || images().any(|i| resources.images.contains_key(&i.id()))
        {
            return None;
        }
        // Pack each source once even when the draw list repeats a sprite.
        let mut sources = FastHashMap::default();
        offsets.clear();
        for image in images() {
            let row = sources.len() as u32 * h;
            let entry = sources
                .entry(image.id())
                .or_insert_with(|| (row, image.downgrade()));
            offsets.push(Some(entry.0));
        }
        let height = h * sources.len() as u32;
        let bytes = (w * height * 4) as usize;
        if sources.len() < MIN_IMAGES || !resources.image_textures.fits(bytes as u64) {
            return None;
        }
        let mut pixels = Vec::with_capacity(bytes);
        // Rows were numbered on first occurrence in this same order. An
        // earlier row is already packed when a duplicate reaches this loop.
        for image in images() {
            if sources[&image.id()].0 as usize * w as usize * 4 == pixels.len() {
                pixels.extend_from_slice(image.decoded().pixels());
            }
        }
        if !resources.icon_fits(pixels.len() as u64) {
            return None;
        }
        let texture = ImageHandle::from_rgba8(w, height, pixels).ok()?;
        resources.image_pages.push(ImagePage {
            texture: texture.clone(),
            sources,
        });
        Some(texture)
    }
}
