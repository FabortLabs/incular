//! Shapes the paragraphs of a long text on several threads.
//!
//! Opening or pasting a long text shapes all of it before its next frame,
//! because that frame needs its height. Paragraphs don't depend on each
//! other, so once a text has proved to need that much shaping, threads share
//! what it still needs, a stretch of it at a time. The frame waits for them: its
//! layout is the one a single thread makes, and there is nothing to cancel or to
//! replace later.

use super::{TextEngine, TextLayoutOptions};
use crate::{TextLayout, TextStyle};
use std::{borrow::Cow, iter::Peekable, sync::Arc, vec};

/// Text one layout shapes before it asks for help, and the least it leaves
/// to others: about two milliseconds of work, many times what starting the
/// threads takes.
const ALONE_BYTES: u64 = 4096;

/// Text to look through for paragraphs that need shaping. In a log that
/// repeats itself there are few, and a look at all of it would cost more than
/// they do.
#[cfg(not(target_arch = "wasm32"))]
const STRETCH_BYTES: usize = 1024 * 1024;

/// The paragraphs of one layout that were shaped before their turn.
pub(super) struct Ahead {
    /// [`TextEngine::shaped_bytes`] at which the layout asks for help, or
    /// `None` when there is none.
    help_at: Option<u64>,
    /// With the byte each starts at, in text order. Of paragraphs with the
    /// same text only the first: the others find it retained.
    layouts: Peekable<vec::IntoIter<(usize, Arc<TextLayout>)>>,
}

impl Ahead {
    pub(super) fn new(engine: &TextEngine) -> Self {
        Self {
            help_at: (available_threads() > 1).then(|| engine.shaped_bytes + ALONE_BYTES),
            layouts: Vec::new().into_iter().peekable(),
        }
    }
}

impl TextEngine {
    /// The layout of a document's paragraph that starts at byte `start`.
    /// `following` lists the paragraphs to lay out after it, with their
    /// starts.
    pub(super) fn next_paragraph<'a, I>(
        &mut self,
        ahead: &mut Ahead,
        (start, paragraph): (usize, &str),
        style: &TextStyle,
        options: TextLayoutOptions,
        following: impl FnOnce() -> I,
    ) -> Arc<TextLayout>
    where
        I: Iterator<Item = (usize, Cow<'a, str>)>,
    {
        if let Some((_, layout)) = ahead.layouts.next_if(|(at, _)| *at == start) {
            return layout;
        }
        let layout = self.document_paragraph(paragraph, style, options);
        if ahead.help_at.is_some_and(|bytes| self.shaped_bytes > bytes)
            && ahead.layouts.peek().is_none()
        {
            #[cfg(not(target_arch = "wasm32"))]
            {
                let missing = self.missing(following(), style, options);
                let layouts = self.shape_together(&missing, style, options);
                ahead.layouts = layouts.into_iter().peekable();
            }
            #[cfg(target_arch = "wasm32")]
            let _ = following;
            ahead.help_at = Some(self.shaped_bytes + ALONE_BYTES);
        }
        layout
    }
}

/// The threads that may shape a text, this one included.
#[cfg(not(target_arch = "wasm32"))]
fn available_threads() -> usize {
    /// More would wait for memory rather than shape.
    const MAX_THREADS: usize = 8;
    /// Asking Linux reads files.
    static THREADS: std::sync::OnceLock<usize> = std::sync::OnceLock::new();
    *THREADS.get_or_init(|| {
        std::thread::available_parallelism().map_or(1, |threads| threads.get().min(MAX_THREADS))
    })
}

#[cfg(target_arch = "wasm32")]
const fn available_threads() -> usize {
    1
}

#[cfg(not(target_arch = "wasm32"))]
mod threads {
    use super::{ALONE_BYTES, Arc, Cow, STRETCH_BYTES, TextEngine, TextLayout};
    use super::{TextLayoutOptions, TextStyle, available_threads};
    use crate::engine::{
        TextDiagnostics, font_context, note_missing_characters, take_missing_characters,
    };
    use std::{
        collections::HashSet,
        hash::{BuildHasher as _, RandomState},
        panic::resume_unwind,
        sync::atomic::{AtomicUsize, Ordering},
        thread,
    };

    /// Text a thread takes at a time: enough to rarely meet the others, and
    /// little enough for a slow core not to keep them waiting at the end.
    const BATCH_BYTES: usize = 4096;

    type Shaped = Vec<(usize, Arc<TextLayout>)>;

    impl TextEngine {
        /// The paragraphs of the next [`STRETCH_BYTES`] that have to be shaped,
        /// each text once.
        pub(super) fn missing<'a>(
            &self,
            paragraphs: impl Iterator<Item = (usize, Cow<'a, str>)>,
            style: &TextStyle,
            options: TextLayoutOptions,
        ) -> Vec<(usize, Cow<'a, str>)> {
            // Two texts with the same hash only mean that the second is not
            // shaped ahead.
            let hashes = RandomState::new();
            let mut seen = HashSet::new();
            let mut bytes = 0;
            paragraphs
                .take_while(|(_, paragraph)| {
                    let more = bytes < STRETCH_BYTES;
                    bytes += paragraph.len() + 1;
                    more
                })
                .filter(|(_, paragraph)| {
                    seen.insert(hashes.hash_one(paragraph))
                        && !self.retains(paragraph, style, options)
                })
                .collect()
        }

        /// Lays out `paragraphs` on this thread and some more, and retains
        /// them as if this engine had done so alone. Leaves them to the
        /// caller if they are too few to share.
        pub(super) fn shape_together(
            &mut self,
            paragraphs: &[(usize, Cow<'_, str>)],
            style: &TextStyle,
            options: TextLayoutOptions,
        ) -> Shaped {
            let batches = batches(paragraphs);
            let threads = available_threads()
                .min(batches.len() / (ALONE_BYTES as usize).div_ceil(BATCH_BYTES));
            if threads < 2 {
                return Vec::new();
            }
            let next = AtomicUsize::new(0);
            let work = |engine: &mut Self| {
                let mut shaped = Vec::new();
                while let Some(batch) = batches.get(next.fetch_add(1, Ordering::Relaxed)) {
                    shaped.extend(batch.iter().map(|(start, paragraph)| {
                        (*start, engine.document_paragraph(paragraph, style, options))
                    }));
                }
                shaped
            };
            let mut shaped = thread::scope(|scope| {
                let helpers = (1..threads)
                    .filter_map(|_| {
                        let mut helper = self.helper(paragraphs.len(), threads);
                        // Without a thread, the others do its share.
                        thread::Builder::new()
                            .name("incular-text".into())
                            .spawn_scoped(scope, || {
                                let shaped = work(&mut helper);
                                (shaped, helper, take_missing_characters())
                            })
                            .ok()
                    })
                    .collect::<Vec<_>>();
                let mut shaped = work(self);
                for helper in helpers {
                    let (theirs, helper, missing) =
                        helper.join().unwrap_or_else(|panic| resume_unwind(panic));
                    shaped.extend(theirs);
                    self.absorb(helper);
                    if !missing.is_empty() {
                        note_missing_characters(&String::from_iter(missing));
                    }
                }
                shaped
            });
            shaped.sort_unstable_by_key(|(start, _)| *start);
            shaped
        }

        /// An engine for another thread that shapes as this one does, with
        /// the same fonts.
        fn helper(&mut self, paragraphs: usize, threads: usize) -> Self {
            let fonts = font_context(&mut self.font_context, self.system_fonts).clone();
            let mut helper = Self {
                font_handles: self.font_handles.clone(),
                font_instances: self.font_instances.clone(),
                font_context: Some(fonts),
                generation: self.generation,
                ..Self::with_system_fonts(false)
            };
            helper.set_cache_byte_budget(self.cache_byte_budget / threads);
            helper.reserve_document(paragraphs);
            helper
        }

        /// Keeps what a [`Self::helper`] laid out.
        fn absorb(&mut self, helper: Self) {
            self.cache.absorb(helper.cache);
            self.unwrapped.absorb(helper.unwrapped);
            self.shaped.absorb(helper.shaped);
            self.shaped_bytes += helper.shaped_bytes;
            for (key, handle) in helper.font_handles {
                self.font_handles.entry(key).or_insert(handle);
            }
            self.diagnostics.add_paragraphs(&helper.diagnostics);
        }
    }

    impl TextDiagnostics {
        /// Adds the counters that laying out a paragraph advances.
        const fn add_paragraphs(&mut self, other: &Self) {
            self.cache_hits += other.cache_hits;
            self.cache_misses += other.cache_misses;
            self.width_reuses += other.width_reuses;
            self.paragraphs_reshaped += other.paragraphs_reshaped;
            self.parley_layouts_reused += other.parley_layouts_reused;
            self.shapes_reused += other.shapes_reused;
            self.shaping_runs += other.shaping_runs;
            self.fallback_runs += other.fallback_runs;
            self.fallback_fonts_used += other.fallback_fonts_used;
            self.strut_font_shapes += other.strut_font_shapes;
            self.strut_font_hits += other.strut_font_hits;
        }
    }

    /// Cuts `paragraphs` into runs of about [`BATCH_BYTES`].
    fn batches<'a, 't>(
        paragraphs: &'a [(usize, Cow<'t, str>)],
    ) -> Vec<&'a [(usize, Cow<'t, str>)]> {
        let mut bytes = 0;
        paragraphs
            .chunk_by(|(_, paragraph), _| {
                bytes += paragraph.len();
                let same = bytes < BATCH_BYTES;
                if !same {
                    bytes = 0;
                }
                same
            })
            .collect()
    }
}
