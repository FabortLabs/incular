use std::{
    io::Cursor,
    num::{NonZeroU64, NonZeroUsize},
    sync::Arc,
    time::Duration,
};

use gif::{ColorOutput, DecodeOptions, Decoder, DisposalMethod, MemoryLimit, Repeat};

use crate::{DecodedImageFrame, ImageError, ImageHandle, ImageInfo, MAX_DECODE_OUTPUT_BYTES};

type GifReader = Decoder<Cursor<Arc<[u8]>>>;

#[derive(Clone, Copy)]
struct Region {
    x: usize,
    y: usize,
    width: usize,
    height: usize,
}

impl Region {
    fn rows(self, stride: usize) -> impl Iterator<Item = std::ops::Range<usize>> {
        (self.y..self.y + self.height).map(move |row| {
            let start = row * stride + self.x * 4;
            start..start + self.width * 4
        })
    }
}

/// Incremental GIF decoder. Frame counting reads compressed metadata only;
/// playback keeps one compositing canvas and the last saved disposal region.
pub struct AnimatedGifDecoder {
    bytes: Arc<[u8]>,
    reader: GifReader,
    width: u32,
    height: u32,
    frame_count: NonZeroUsize,
    repetition_count: Option<usize>,
    next_index: usize,
    canvas: Vec<u8>,
    prior: Option<(Region, DisposalMethod)>,
    saved: Vec<u8>,
}

fn decode_error(error: gif::DecodingError) -> ImageError {
    ImageError::Decode(format!("GIF: {error}"))
}

fn reader(bytes: Arc<[u8]>, metadata_only: bool) -> Result<GifReader, ImageError> {
    let mut options = DecodeOptions::new();
    options.set_color_output(ColorOutput::RGBA);
    options.set_memory_limit(MemoryLimit::Bytes(
        NonZeroU64::new(MAX_DECODE_OUTPUT_BYTES).expect("nonzero image decode limit"),
    ));
    options.check_frame_consistency(true);
    options.skip_frame_decoding(metadata_only);
    options.read_info(Cursor::new(bytes)).map_err(decode_error)
}

impl AnimatedGifDecoder {
    /// Opens a GIF without retaining decoded frames. A still GIF has one
    /// frame and does not repeat, even if it declares a loop count.
    pub fn from_bytes(bytes: Arc<[u8]>) -> Result<Self, ImageError> {
        let mut metadata = reader(bytes.clone(), true)?;
        let width = u32::from(metadata.width());
        let height = u32::from(metadata.height());
        ImageHandle::check_decode_policy(width, height)?;
        let mut count = 0usize;
        while metadata.read_next_frame().map_err(decode_error)?.is_some() {
            count += 1;
        }
        let frame_count = NonZeroUsize::new(count)
            .ok_or_else(|| ImageError::Decode("GIF contains no images".into()))?;
        let repetition_count = match (count, metadata.repeat()) {
            (1, _) => Some(0),
            (_, Repeat::Infinite) => None,
            (_, Repeat::Finite(repeats)) => Some(usize::from(repeats)),
        };
        Ok(Self {
            reader: reader(bytes.clone(), false)?,
            bytes,
            width,
            height,
            frame_count,
            repetition_count,
            next_index: 0,
            canvas: vec![0; width as usize * height as usize * 4],
            prior: None,
            saved: Vec::new(),
        })
    }

    #[must_use]
    pub fn frame_count(&self) -> NonZeroUsize {
        self.frame_count
    }

    /// Repetitions after the first play, or none for an infinite animation.
    #[must_use]
    pub fn repetition_count(&self) -> Option<usize> {
        self.repetition_count
    }

    /// Decodes the next fully composed RGBA frame at encoded canvas size.
    pub fn decode_next(&mut self) -> Result<DecodedImageFrame, ImageError> {
        let stride = self.width as usize * 4;
        if self.next_index == self.frame_count.get() {
            self.reader = reader(self.bytes.clone(), false)?;
            self.next_index = 0;
            self.canvas.fill(0);
            self.prior = None;
        }
        if let Some((region, dispose)) = self.prior.take() {
            match dispose {
                DisposalMethod::Background => {
                    for row in region.rows(stride) {
                        self.canvas[row].fill(0);
                    }
                }
                DisposalMethod::Previous => {
                    for (row, saved) in region
                        .rows(stride)
                        .zip(self.saved.chunks_exact(region.width * 4))
                    {
                        self.canvas[row].copy_from_slice(saved);
                    }
                }
                DisposalMethod::Any | DisposalMethod::Keep => {}
            }
        }
        self.saved.clear();
        let frame = self
            .reader
            .read_next_frame()
            .map_err(decode_error)?
            .ok_or_else(|| ImageError::Decode("GIF ended before the next frame".into()))?;
        let region = Region {
            x: usize::from(frame.left),
            y: usize::from(frame.top),
            width: usize::from(frame.width),
            height: usize::from(frame.height),
        };
        let row_bytes = region.width * 4;
        if row_bytes == 0
            || region.height == 0
            || region.x + region.width > self.width as usize
            || region.y + region.height > self.height as usize
            || frame.buffer.len() != row_bytes * region.height
        {
            return Err(ImageError::Decode("invalid GIF frame rectangle".into()));
        }
        for (row, source) in region
            .rows(stride)
            .zip(frame.buffer.chunks_exact(row_bytes))
        {
            let target = &mut self.canvas[row];
            if frame.dispose == DisposalMethod::Previous {
                self.saved.extend_from_slice(target);
            }
            for (dst, src) in target
                .as_chunks_mut::<4>()
                .0
                .iter_mut()
                .zip(source.as_chunks::<4>().0)
            {
                if src[3] != 0 {
                    dst.copy_from_slice(src);
                }
            }
        }
        self.prior = Some((region, frame.dispose));
        self.next_index += 1;
        Ok(DecodedImageFrame {
            image: ImageInfo::new(ImageHandle::from_rgba8(
                self.width,
                self.height,
                Arc::<[u8]>::from(self.canvas.as_slice()),
            )?),
            duration: Duration::from_millis(u64::from(frame.delay) * 10),
        })
    }
}

#[doc(hidden)]
pub fn has_gif_signature(bytes: &[u8]) -> bool {
    bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a")
}
