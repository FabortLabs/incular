//! The large parts of Incular that an app can do without.

use super::report::{File, Removable};

/// A part of Incular behind a Cargo feature of the `incular` crate.
#[derive(Debug)]
pub struct Part {
    pub name: &'static str,
    /// The feature that brings it in.
    pub feature: &'static str,
    /// Starts of the paths of its functions, such as `gif::`.
    paths: &'static [&'static str],
    /// Files that it embeds.
    files: &'static [&'static str],
}

/// A part below this is not worth a feature list in `Cargo.toml`.
const SMALLEST: u64 = 10 * 1000;

/// Every part the report knows.
pub const PARTS: &[Part] = &[
    Part {
        name: "Chinese and Japanese word dictionary",
        feature: "chinese-japanese-dictionary",
        paths: &[],
        files: &["cjdict.deflate"],
    },
    Part {
        name: "JPEG pictures",
        feature: "jpeg",
        paths: &["zune_jpeg::", "zune_core::"],
        files: &[],
    },
    Part {
        name: "WebP pictures",
        feature: "webp",
        paths: &["image_webp::"],
        files: &[],
    },
    Part {
        name: "GIF pictures",
        feature: "gif",
        paths: &["gif::", "weezl::", "color_quant::"],
        files: &[],
    },
    Part {
        name: "Linux tray icons",
        feature: "linux-tray",
        paths: &["ksni::"],
        files: &[],
    },
    Part {
        name: "Window frames for GNOME",
        feature: "linux-adwaita-decorations",
        paths: &[
            "sctk_adwaita::",
            "tiny_skia::",
            "tiny_skia_path::",
            "ab_glyph::",
            "ab_glyph_rasterizer::",
            "owned_ttf_parser::",
            "ttf_parser::",
        ],
        files: &["Cantarell-Regular.ttf"],
    },
    Part {
        name: "Material widgets",
        feature: "material",
        paths: &["incular_material::", "incular_material_icons::"],
        files: &[],
    },
    Part {
        name: "DevTools",
        feature: "devtools",
        paths: &["incular_devtools::", "incular_devtools_protocol::"],
        files: &[],
    },
];

/// Adds up what each part takes.
#[derive(Debug, Default)]
pub(super) struct Counter {
    sizes: [u64; PARTS.len()],
}

impl Counter {
    pub fn symbol(&mut self, readable: &str, size: u64) {
        let Some(path) = super::program::path(readable) else {
            return;
        };
        for (total, part) in self.sizes.iter_mut().zip(PARTS) {
            if part.paths.iter().any(|start| path.starts_with(start)) {
                *total += size;
            }
        }
    }

    pub fn file(&mut self, file: &File) {
        for (total, part) in self.sizes.iter_mut().zip(PARTS) {
            if part.files.contains(&file.name.as_str()) {
                *total += file.size;
            }
        }
    }

    /// The parts worth naming, largest first.
    pub fn finish(self) -> Vec<Removable> {
        let parts = self.sizes.into_iter().zip(PARTS);
        let mut found: Vec<_> = parts
            .filter(|(size, _)| *size >= SMALLEST)
            .map(|(size, part)| Removable {
                name: part.name.to_owned(),
                feature: part.feature.to_owned(),
                size,
            })
            .collect();
        found.sort_by_key(|part| std::cmp::Reverse(part.size));
        found
    }
}
