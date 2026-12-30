//! Which files a picker offers.

/// Which files a picker offers. An array of extensions and MIME types turns
/// into one, so `files::open(["png", "image/webp"])` works.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct FileFilter {
    label: Option<String>,
    extensions: Vec<String>,
    mime_types: Vec<String>,
}

impl FileFilter {
    /// Every file.
    #[must_use]
    pub fn any() -> Self {
        Self::default()
    }

    /// Files of `types`: extensions such as `"pdf"`, and MIME types such as
    /// `"application/pdf"` or `"audio/*"`. No types mean every file.
    pub fn new(types: impl IntoIterator<Item = impl AsRef<str>>) -> Self {
        let mut filter = Self::default();
        for kind in types {
            let kind = kind.as_ref().trim().to_ascii_lowercase();
            let (list, kind) = if kind.contains('/') {
                (&mut filter.mime_types, kind.as_str())
            } else {
                (&mut filter.extensions, kind.trim_start_matches(['*', '.']))
            };
            if kind == "*/*" {
                return Self::default();
            }
            if !kind.is_empty() && !list.iter().any(|known| known == kind) {
                list.push(kind.to_owned());
            }
        }
        filter
    }

    /// Pictures of every format.
    #[must_use]
    pub fn images() -> Self {
        Self::new(["image/*"]).label("Images")
    }

    /// What Linux and Windows call these files in the picker.
    #[must_use]
    pub fn label(mut self, label: impl Into<String>) -> Self {
        self.label = Some(label.into());
        self
    }

    #[must_use]
    pub fn label_text(&self) -> Option<&str> {
        self.label.as_deref()
    }

    /// The extensions, in lower case and without a dot.
    #[must_use]
    pub fn extensions(&self) -> &[String] {
        &self.extensions
    }

    #[must_use]
    pub fn mime_types(&self) -> &[String] {
        &self.mime_types
    }

    /// The MIME types, where each family such as `image/*` is followed by the
    /// known types in it, for systems that may not understand a family.
    #[must_use]
    pub fn exact_mime_types(&self) -> Vec<String> {
        let mut all = Vec::<String>::new();
        for mime_type in &self.mime_types {
            let known = TYPES.iter().map(|(_, kind)| *kind);
            let known = known.filter(|kind| matches(mime_type, kind));
            for kind in std::iter::once(mime_type.as_str()).chain(known) {
                if !all.iter().any(|other| other == kind) {
                    all.push(kind.to_owned());
                }
            }
        }
        all
    }

    #[must_use]
    pub fn is_any(&self) -> bool {
        self.extensions.is_empty() && self.mime_types.is_empty()
    }

    /// The filter in extensions alone, for systems that know nothing else.
    /// Empty when that would hide files that belong to it.
    #[must_use]
    pub fn as_extensions(&self) -> Vec<String> {
        let mut all = self.extensions.clone();
        for mime_type in &self.mime_types {
            let mut known = false;
            for (extension, _) in TYPES.iter().filter(|(_, kind)| matches(mime_type, kind)) {
                known = true;
                if !all.iter().any(|other| other == extension) {
                    all.push((*extension).to_owned());
                }
            }
            if !known {
                return Vec::new();
            }
        }
        all
    }
}

impl<T: AsRef<str>, const N: usize> From<[T; N]> for FileFilter {
    fn from(types: [T; N]) -> Self {
        Self::new(types)
    }
}

fn matches(pattern: &str, mime_type: &str) -> bool {
    pattern == mime_type
        || pattern
            .strip_suffix('*')
            .is_some_and(|family| family.ends_with('/') && mime_type.starts_with(family))
}

const TYPES: &[(&str, &str)] = &[
    ("7z", "application/x-7z-compressed"),
    ("aac", "audio/aac"),
    ("aiff", "audio/aiff"),
    ("avi", "video/x-msvideo"),
    ("avif", "image/avif"),
    ("bmp", "image/bmp"),
    ("css", "text/css"),
    ("csv", "text/csv"),
    ("doc", "application/msword"),
    (
        "docx",
        "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
    ),
    ("epub", "application/epub+zip"),
    ("flac", "audio/flac"),
    ("gif", "image/gif"),
    ("gz", "application/gzip"),
    ("heic", "image/heic"),
    ("heif", "image/heif"),
    ("htm", "text/html"),
    ("html", "text/html"),
    ("ico", "image/x-icon"),
    ("ics", "text/calendar"),
    ("jpeg", "image/jpeg"),
    ("jpg", "image/jpeg"),
    ("js", "text/javascript"),
    ("json", "application/json"),
    ("m4a", "audio/mp4"),
    ("m4v", "video/mp4"),
    ("md", "text/markdown"),
    ("mkv", "video/x-matroska"),
    ("mov", "video/quicktime"),
    ("mp3", "audio/mpeg"),
    ("mp4", "video/mp4"),
    ("mpeg", "video/mpeg"),
    ("mpg", "video/mpeg"),
    ("odt", "application/vnd.oasis.opendocument.text"),
    ("ogg", "audio/ogg"),
    ("ogv", "video/ogg"),
    ("opus", "audio/ogg"),
    ("pdf", "application/pdf"),
    ("png", "image/png"),
    ("ppt", "application/vnd.ms-powerpoint"),
    (
        "pptx",
        "application/vnd.openxmlformats-officedocument.presentationml.presentation",
    ),
    ("rtf", "application/rtf"),
    ("svg", "image/svg+xml"),
    ("tar", "application/x-tar"),
    ("tif", "image/tiff"),
    ("tiff", "image/tiff"),
    ("txt", "text/plain"),
    ("vcf", "text/vcard"),
    ("wav", "audio/wav"),
    ("webm", "video/webm"),
    ("webp", "image/webp"),
    ("xls", "application/vnd.ms-excel"),
    (
        "xlsx",
        "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
    ),
    ("xml", "application/xml"),
    ("zip", "application/zip"),
];
