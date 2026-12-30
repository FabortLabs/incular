//! Shared clipboard and external data-transfer model.
//!
//! A transfer item may advertise several representations of the same logical
//! value (for example plain text and HTML). Payloads are reference counted and
//! lazy providers are materialized at most once, so large data is never cloned
//! merely because a transfer crosses the platform/runtime/widget boundaries.

use crate::CapabilitySupport;
use incular_core::Offset;
use std::{
    collections::HashSet,
    fmt,
    path::PathBuf,
    sync::{Arc, OnceLock},
};

/// Stable identifier for an application-defined transfer representation.
///
/// MIME types (`application/json`) and UTI-like identifiers
/// (`com.example.document`) are both accepted. Incular deliberately does not
/// reinterpret or normalize application-defined identifiers.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct MediaType(String);

impl MediaType {
    pub fn new(value: impl Into<String>) -> Result<Self, TransferDataError> {
        let value = value.into();
        if value.is_empty()
            || value.trim() != value
            || value.chars().any(|character| {
                character.is_control() || character.is_whitespace() || character == '\0'
            })
        {
            return Err(TransferDataError::InvalidMediaType(value));
        }
        Ok(Self(value))
    }

    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for MediaType {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.0)
    }
}

/// Portable representation kinds shared by clipboard and external drag/drop.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum TransferFormat {
    PlainText,
    Html,
    UriList,
    Files,
    Rgba8Image,
    Custom(MediaType),
}

impl TransferFormat {
    #[must_use]
    pub fn media_type(&self) -> &str {
        match self {
            Self::PlainText => "text/plain",
            Self::Html => "text/html",
            Self::UriList => "text/uri-list",
            Self::Files => "application/x-incular-file-list",
            Self::Rgba8Image => "application/x-incular-rgba8",
            Self::Custom(media_type) => media_type.as_str(),
        }
    }
}

/// Owned, unpremultiplied RGBA8 image transfer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TransferImage {
    width: u32,
    height: u32,
    rgba: Arc<[u8]>,
}

impl TransferImage {
    pub fn new(
        width: u32,
        height: u32,
        rgba: impl Into<Arc<[u8]>>,
    ) -> Result<Self, TransferDataError> {
        let rgba = rgba.into();
        let expected = u64::from(width)
            .checked_mul(u64::from(height))
            .and_then(|pixels| pixels.checked_mul(4))
            .and_then(|bytes| usize::try_from(bytes).ok())
            .ok_or(TransferDataError::InvalidImageDimensions { width, height })?;
        if rgba.len() != expected {
            return Err(TransferDataError::InvalidImageLength {
                width,
                height,
                actual: rgba.len(),
                expected,
            });
        }
        Ok(Self {
            width,
            height,
            rgba,
        })
    }

    #[must_use]
    pub const fn width(&self) -> u32 {
        self.width
    }

    #[must_use]
    pub const fn height(&self) -> u32 {
        self.height
    }

    #[must_use]
    pub fn rgba(&self) -> &[u8] {
        &self.rgba
    }

    #[must_use]
    pub fn shared_rgba(&self) -> Arc<[u8]> {
        self.rgba.clone()
    }
}

/// Materialized transfer data. Large payload variants retain shared storage.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TransferData {
    Text(Arc<str>),
    UriList(Arc<[String]>),
    Files(Arc<[PathBuf]>),
    Rgba8Image(TransferImage),
    Bytes(Arc<[u8]>),
}

impl TransferData {
    #[must_use]
    pub fn text(value: impl Into<String>) -> Self {
        Self::Text(Arc::<str>::from(value.into()))
    }

    #[must_use]
    pub fn uri_list(values: impl IntoIterator<Item = impl Into<String>>) -> Self {
        Self::UriList(
            values
                .into_iter()
                .map(Into::into)
                .collect::<Vec<_>>()
                .into(),
        )
    }

    #[must_use]
    pub fn files(values: impl IntoIterator<Item = impl Into<PathBuf>>) -> Self {
        Self::Files(
            values
                .into_iter()
                .map(Into::into)
                .collect::<Vec<_>>()
                .into(),
        )
    }

    #[must_use]
    pub fn bytes(value: impl Into<Arc<[u8]>>) -> Self {
        Self::Bytes(value.into())
    }
}

#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum TransferDataError {
    #[error("invalid transfer media type {0:?}")]
    InvalidMediaType(String),
    #[error("RGBA8 image dimensions overflow: {width}x{height}")]
    InvalidImageDimensions { width: u32, height: u32 },
    #[error("RGBA8 image {width}x{height} requires {expected} bytes, got {actual}")]
    InvalidImageLength {
        width: u32,
        height: u32,
        actual: usize,
        expected: usize,
    },
    #[error("duplicate transfer representation {0:?}")]
    DuplicateFormat(TransferFormat),
    #[error("transfer representation {format:?} cannot materialize {data} data")]
    TypeMismatch {
        format: TransferFormat,
        data: &'static str,
    },
    #[error("transfer provider failed: {0}")]
    ProviderFailed(String),
}

struct LazyTransferData {
    provider: Box<dyn Fn() -> Result<TransferData, TransferDataError> + Send + Sync>,
    value: OnceLock<Result<TransferData, TransferDataError>>,
}

impl LazyTransferData {
    fn materialize(&self) -> Result<TransferData, TransferDataError> {
        self.value.get_or_init(|| (self.provider)()).clone()
    }
}

#[derive(Clone)]
enum TransferPayload {
    Immediate(TransferData),
    Lazy(Arc<LazyTransferData>),
}

impl TransferPayload {
    fn materialize(&self) -> Result<TransferData, TransferDataError> {
        match self {
            Self::Immediate(data) => Ok(data.clone()),
            Self::Lazy(data) => data.materialize(),
        }
    }
}

impl fmt::Debug for TransferPayload {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Immediate(data) => formatter.debug_tuple("Immediate").field(data).finish(),
            Self::Lazy(_) => formatter.write_str("Lazy(<provider>)"),
        }
    }
}

impl PartialEq for TransferPayload {
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Immediate(left), Self::Immediate(right)) => left == right,
            (Self::Lazy(left), Self::Lazy(right)) => Arc::ptr_eq(left, right),
            _ => false,
        }
    }
}

impl Eq for TransferPayload {}

/// One advertised representation of a logical transfer item.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TransferRepresentation {
    format: TransferFormat,
    payload: TransferPayload,
}

impl TransferRepresentation {
    fn immediate(format: TransferFormat, data: TransferData) -> Self {
        debug_assert!(data_matches_format(&format, &data));
        Self {
            format,
            payload: TransferPayload::Immediate(data),
        }
    }

    #[must_use]
    pub fn plain_text(value: impl Into<String>) -> Self {
        Self::immediate(TransferFormat::PlainText, TransferData::text(value))
    }

    #[must_use]
    pub fn html(value: impl Into<String>) -> Self {
        Self::immediate(TransferFormat::Html, TransferData::text(value))
    }

    #[must_use]
    pub fn uri_list(values: impl IntoIterator<Item = impl Into<String>>) -> Self {
        Self::immediate(TransferFormat::UriList, TransferData::uri_list(values))
    }

    #[must_use]
    pub fn files(values: impl IntoIterator<Item = impl Into<PathBuf>>) -> Self {
        Self::immediate(TransferFormat::Files, TransferData::files(values))
    }

    #[must_use]
    pub fn rgba8_image(image: TransferImage) -> Self {
        Self::immediate(TransferFormat::Rgba8Image, TransferData::Rgba8Image(image))
    }

    #[must_use]
    pub fn custom(media_type: MediaType, bytes: impl Into<Arc<[u8]>>) -> Self {
        Self::immediate(
            TransferFormat::Custom(media_type),
            TransferData::bytes(bytes),
        )
    }

    /// Creates a delayed representation. The provider is invoked on first
    /// materialization and its result (including failure) is cached and shared
    /// by every clone of this representation.
    #[must_use]
    pub fn lazy(
        format: TransferFormat,
        provider: impl Fn() -> Result<TransferData, TransferDataError> + Send + Sync + 'static,
    ) -> Self {
        Self {
            format,
            payload: TransferPayload::Lazy(Arc::new(LazyTransferData {
                provider: Box::new(provider),
                value: OnceLock::new(),
            })),
        }
    }

    #[must_use]
    pub const fn format(&self) -> &TransferFormat {
        &self.format
    }

    pub fn materialize(&self) -> Result<TransferData, TransferDataError> {
        let data = self.payload.materialize()?;
        if data_matches_format(&self.format, &data) {
            Ok(data)
        } else {
            Err(TransferDataError::TypeMismatch {
                format: self.format.clone(),
                data: transfer_data_name(&data),
            })
        }
    }
}

fn data_matches_format(format: &TransferFormat, data: &TransferData) -> bool {
    matches!(
        (format, data),
        (
            TransferFormat::PlainText | TransferFormat::Html,
            TransferData::Text(_)
        ) | (TransferFormat::UriList, TransferData::UriList(_))
            | (TransferFormat::Files, TransferData::Files(_))
            | (TransferFormat::Rgba8Image, TransferData::Rgba8Image(_))
            | (TransferFormat::Custom(_), TransferData::Bytes(_))
    )
}

fn transfer_data_name(data: &TransferData) -> &'static str {
    match data {
        TransferData::Text(_) => "text",
        TransferData::UriList(_) => "URI list",
        TransferData::Files(_) => "file list",
        TransferData::Rgba8Image(_) => "RGBA8 image",
        TransferData::Bytes(_) => "bytes",
    }
}

/// Multiple representations of one logical clipboard/drag item.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TransferItem {
    representations: Arc<[TransferRepresentation]>,
}

impl TransferItem {
    pub fn new(
        representations: impl IntoIterator<Item = TransferRepresentation>,
    ) -> Result<Self, TransferDataError> {
        let representations = representations.into_iter().collect::<Vec<_>>();
        let mut formats = HashSet::with_capacity(representations.len());
        for representation in &representations {
            if !formats.insert(&representation.format) {
                return Err(TransferDataError::DuplicateFormat(
                    representation.format.clone(),
                ));
            }
        }
        Ok(Self {
            representations: representations.into(),
        })
    }

    #[must_use]
    pub fn single(representation: TransferRepresentation) -> Self {
        Self {
            representations: vec![representation].into(),
        }
    }

    #[must_use]
    pub fn representations(&self) -> &[TransferRepresentation] {
        &self.representations
    }

    #[must_use]
    pub fn representation(&self, format: &TransferFormat) -> Option<&TransferRepresentation> {
        self.representations
            .iter()
            .find(|representation| representation.format() == format)
    }

    fn filtered(&self, request: &TransferReadRequest) -> Option<Self> {
        let representations = self
            .representations
            .iter()
            .filter(|representation| request.includes(representation.format()))
            .cloned()
            .collect::<Vec<_>>();
        (!representations.is_empty()).then(|| Self {
            representations: representations.into(),
        })
    }
}

/// Ordered collection of clipboard or external drag items.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DataTransfer {
    items: Arc<[TransferItem]>,
}

impl DataTransfer {
    #[must_use]
    pub fn new(items: impl IntoIterator<Item = TransferItem>) -> Self {
        Self {
            items: items.into_iter().collect::<Vec<_>>().into(),
        }
    }

    #[must_use]
    pub fn single(item: TransferItem) -> Self {
        Self {
            items: vec![item].into(),
        }
    }

    #[must_use]
    pub fn plain_text(value: impl Into<String>) -> Self {
        Self::single(TransferItem::single(TransferRepresentation::plain_text(
            value,
        )))
    }

    #[must_use]
    pub fn files(paths: impl IntoIterator<Item = impl Into<PathBuf>>) -> Self {
        Self::single(TransferItem::single(TransferRepresentation::files(paths)))
    }

    /// Formatted text, and what programs without formatting get instead.
    #[must_use]
    pub fn html(html: impl Into<String>, plain_text: impl Into<String>) -> Self {
        Self::single(TransferItem {
            representations: Arc::new([
                TransferRepresentation::html(html),
                TransferRepresentation::plain_text(plain_text),
            ]),
        })
    }

    #[must_use]
    pub fn image(image: TransferImage) -> Self {
        Self::single(TransferItem::single(TransferRepresentation::rgba8_image(
            image,
        )))
    }

    #[must_use]
    pub fn items(&self) -> &[TransferItem] {
        &self.items
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    #[must_use]
    pub fn representation(&self, format: &TransferFormat) -> Option<&TransferRepresentation> {
        self.items
            .iter()
            .find_map(|item| item.representation(format))
    }

    pub fn materialize(
        &self,
        format: &TransferFormat,
    ) -> Result<Option<TransferData>, TransferDataError> {
        self.representation(format)
            .map(TransferRepresentation::materialize)
            .transpose()
    }

    pub fn plain_text_value(&self) -> Result<Option<Arc<str>>, TransferDataError> {
        self.value(&TransferFormat::PlainText, |data| match data {
            TransferData::Text(text) => Ok(text),
            data => Err(data),
        })
    }

    pub fn html_value(&self) -> Result<Option<Arc<str>>, TransferDataError> {
        self.value(&TransferFormat::Html, |data| match data {
            TransferData::Text(html) => Ok(html),
            data => Err(data),
        })
    }

    pub fn image_value(&self) -> Result<Option<TransferImage>, TransferDataError> {
        self.value(&TransferFormat::Rgba8Image, |data| match data {
            TransferData::Rgba8Image(image) => Ok(image),
            data => Err(data),
        })
    }

    pub fn files_value(&self) -> Result<Option<Arc<[PathBuf]>>, TransferDataError> {
        self.value(&TransferFormat::Files, |data| match data {
            TransferData::Files(paths) => Ok(paths),
            data => Err(data),
        })
    }

    fn value<T>(
        &self,
        format: &TransferFormat,
        take: impl FnOnce(TransferData) -> Result<T, TransferData>,
    ) -> Result<Option<T>, TransferDataError> {
        let Some(data) = self.materialize(format)? else {
            return Ok(None);
        };
        take(data)
            .map(Some)
            .map_err(|data| TransferDataError::TypeMismatch {
                format: format.clone(),
                data: transfer_data_name(&data),
            })
    }

    #[must_use]
    pub fn formats(&self) -> Vec<TransferFormat> {
        let mut formats = Vec::new();
        for item in self.items.iter() {
            for representation in item.representations.iter() {
                if !formats.contains(&representation.format) {
                    formats.push(representation.format.clone());
                }
            }
        }
        formats
    }

    #[must_use]
    pub fn filtered(&self, request: &TransferReadRequest) -> Self {
        Self::new(self.items.iter().filter_map(|item| item.filtered(request)))
    }
}

/// Requested clipboard representations. Empty means every representation the
/// backend can enumerate without inventing conversions.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TransferReadRequest {
    formats: Arc<[TransferFormat]>,
}

impl TransferReadRequest {
    #[must_use]
    pub fn all() -> Self {
        Self::default()
    }

    #[must_use]
    pub fn format(format: TransferFormat) -> Self {
        Self {
            formats: vec![format].into(),
        }
    }

    #[must_use]
    pub fn formats(formats: impl IntoIterator<Item = TransferFormat>) -> Self {
        let mut unique = Vec::new();
        for format in formats {
            if !unique.contains(&format) {
                unique.push(format);
            }
        }
        Self {
            formats: unique.into(),
        }
    }

    #[must_use]
    pub fn requested_formats(&self) -> &[TransferFormat] {
        &self.formats
    }

    #[must_use]
    pub fn includes(&self, format: &TransferFormat) -> bool {
        self.formats.is_empty() || self.formats.iter().any(|requested| requested == format)
    }
}

/// Per-format support for one direction of clipboard access.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct TransferFormatCapabilities {
    pub plain_text: CapabilitySupport,
    pub html: CapabilitySupport,
    pub uri_list: CapabilitySupport,
    pub files: CapabilitySupport,
    pub rgba8_image: CapabilitySupport,
    pub custom: CapabilitySupport,
}

impl TransferFormatCapabilities {
    #[must_use]
    pub const fn support(self, format: &TransferFormat) -> CapabilitySupport {
        match format {
            TransferFormat::PlainText => self.plain_text,
            TransferFormat::Html => self.html,
            TransferFormat::UriList => self.uri_list,
            TransferFormat::Files => self.files,
            TransferFormat::Rgba8Image => self.rgba8_image,
            TransferFormat::Custom(_) => self.custom,
        }
    }

    #[must_use]
    pub const fn all(support: CapabilitySupport) -> Self {
        Self {
            plain_text: support,
            html: support,
            uri_list: support,
            files: support,
            rgba8_image: support,
            custom: support,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct ClipboardCapabilities {
    pub read: TransferFormatCapabilities,
    pub write: TransferFormatCapabilities,
    /// Whether the backend can retain a provider without materializing its data
    /// during the `write` call.
    pub lazy_write: CapabilitySupport,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ClipboardWriteReport {
    pub written: Vec<TransferFormat>,
    pub skipped: Vec<TransferFormat>,
}

impl ClipboardWriteReport {
    #[must_use]
    pub fn all_written(formats: Vec<TransferFormat>) -> Self {
        Self {
            written: formats,
            skipped: Vec::new(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum ClipboardError {
    #[error("clipboard content is unavailable")]
    Unavailable,
    #[error("clipboard format {0:?} is unsupported")]
    UnsupportedFormat(TransferFormat),
    #[error("clipboard cannot represent this combination atomically")]
    UnsupportedCombination,
    #[error("{0}")]
    Transfer(#[from] TransferDataError),
    #[error("clipboard backend failed: {0}")]
    Backend(String),
    /// A structured clipboard method error returned by a compatible host.
    #[error("clipboard host error {code}: {message:?}")]
    Platform {
        code: String,
        message: Option<String>,
        details: Box<serde_json::Value>,
        stacktrace: Option<String>,
    },
}

/// Completion of an explicitly requested plain-text clipboard read.
pub type ClipboardTextReadCompletion =
    Box<dyn FnOnce(Result<Option<String>, ClipboardError>) + Send>;

/// Clipboard boundary shared by memory, desktop, and custom hosts.
pub trait Clipboard {
    fn capabilities(&self) -> ClipboardCapabilities;

    fn read(&mut self, request: TransferReadRequest) -> Result<DataTransfer, ClipboardError>;

    fn write(&mut self, transfer: DataTransfer) -> Result<ClipboardWriteReport, ClipboardError>;

    /// Writes a plain-text selection with exact UTF-16 boundaries. Hosts
    /// able to transport lone surrogates may override this; UTF-8 hosts
    /// replace only the unpaired units, never expanding the selection.
    fn write_text_utf16(&mut self, text: &[u16]) -> Result<ClipboardWriteReport, ClipboardError> {
        self.write(DataTransfer::plain_text(String::from_utf16_lossy(text)))
    }

    /// Starts a fresh plain-text read for a user-initiated Paste action on
    /// hosts whose system clipboard is asynchronous. Return false to let
    /// the caller use the synchronous read instead. A host taking this
    /// request completes it exactly once, including denial and no data.
    fn start_text_read(&mut self, _complete: ClipboardTextReadCompletion) -> bool {
        false
    }

    /// Whether a current system-clipboard presence check needs to complete
    /// asynchronously instead of using the synchronous transfer buffer.
    fn uses_async_text_presence(&self) -> bool {
        false
    }

    /// Completes with whether the host has nonempty plain text. Unsupported
    /// or denied presence checks may return false without exposing contents.
    fn query_text_presence(&mut self, complete: Box<dyn FnOnce(bool) + Send>) {
        complete(self.has_text());
    }

    /// Whether an accessible editor may advertise Paste without an explicit
    /// clipboard read. Asynchronous hosts must not prompt during a semantics
    /// pass; they can opt in when the platform offers Paste optimistically.
    fn can_offer_semantic_paste(&mut self) -> bool {
        !self.uses_async_text_presence() && self.has_text()
    }

    /// Plain-text convenience layered over [`Self::read`].
    fn get_text(&mut self) -> Option<String> {
        let transfer = self
            .read(TransferReadRequest::format(TransferFormat::PlainText))
            .ok()?;
        transfer
            .plain_text_value()
            .ok()?
            .map(|text| text.to_string())
    }

    /// Plain-text convenience layered over [`Self::write`].
    fn set_text(&mut self, text: String) {
        let _ = self.write(DataTransfer::plain_text(text));
    }

    /// Whether the clipboard holds non-empty text (Flutter's
    /// `Clipboard.hasStrings`), used to offer Paste. Platforms that report
    /// reads to the user, such as Android 12 and later, override it to
    /// check without reading.
    fn has_text(&mut self) -> bool {
        self.get_text().is_some_and(|text| !text.is_empty())
    }
}

#[derive(Default)]
pub struct MemoryClipboard {
    transfer: Option<DataTransfer>,
}

impl Clipboard for MemoryClipboard {
    fn capabilities(&self) -> ClipboardCapabilities {
        ClipboardCapabilities {
            read: TransferFormatCapabilities::all(CapabilitySupport::Supported),
            write: TransferFormatCapabilities::all(CapabilitySupport::Supported),
            lazy_write: CapabilitySupport::Supported,
        }
    }

    fn read(&mut self, request: TransferReadRequest) -> Result<DataTransfer, ClipboardError> {
        let transfer = self.transfer.as_ref().ok_or(ClipboardError::Unavailable)?;
        let filtered = transfer.filtered(&request);
        if filtered.is_empty() {
            Err(ClipboardError::Unavailable)
        } else {
            Ok(filtered)
        }
    }

    fn write(&mut self, transfer: DataTransfer) -> Result<ClipboardWriteReport, ClipboardError> {
        let formats = transfer.formats();
        self.transfer = Some(transfer);
        Ok(ClipboardWriteReport::all_written(formats))
    }
}

/// One operation an external drag source permits a target to request.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum TransferOperation {
    Copy,
    Move,
    Link,
}

/// Compact operation set used for drag/drop negotiation.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct TransferOperations(u8);

impl TransferOperations {
    pub const COPY: Self = Self(1 << 0);
    pub const MOVE: Self = Self(1 << 1);
    pub const LINK: Self = Self(1 << 2);

    #[must_use]
    pub const fn empty() -> Self {
        Self(0)
    }

    #[must_use]
    pub const fn contains(self, operation: TransferOperation) -> bool {
        let bit = match operation {
            TransferOperation::Copy => Self::COPY.0,
            TransferOperation::Move => Self::MOVE.0,
            TransferOperation::Link => Self::LINK.0,
        };
        self.0 & bit != 0
    }

    #[must_use]
    pub const fn union(self, other: Self) -> Self {
        Self(self.0 | other.0)
    }

    #[must_use]
    pub const fn preferred(self) -> Option<TransferOperation> {
        if self.contains(TransferOperation::Copy) {
            Some(TransferOperation::Copy)
        } else if self.contains(TransferOperation::Move) {
            Some(TransferOperation::Move)
        } else if self.contains(TransferOperation::Link) {
            Some(TransferOperation::Link)
        } else {
            None
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ExternalDragPhase {
    Enter,
    Over,
    Leave,
    Cancel,
    Drop,
}

/// Normalized incoming drag sample. `transfer` is the same shared transfer
/// model used by the clipboard; backends never reinterpret a file as text or
/// fabricate unsupported rich representations.
#[derive(Clone, Debug, PartialEq)]
pub struct ExternalDragEvent {
    pub phase: ExternalDragPhase,
    pub transfer: DataTransfer,
    pub position: Offset,
    pub allowed_operations: TransferOperations,
}

impl ExternalDragEvent {
    #[must_use]
    pub fn files(
        phase: ExternalDragPhase,
        paths: impl IntoIterator<Item = impl Into<PathBuf>>,
        position: Offset,
    ) -> Self {
        Self {
            phase,
            transfer: DataTransfer::files(paths),
            position,
            // Winit's file-drop abstraction has no protocol for promising a
            // source-side move/delete. Copy is therefore the only truthful
            // operation until a richer native adapter says otherwise.
            allowed_operations: TransferOperations::COPY,
        }
    }
}

/// Target negotiation result returned to a native adapter when it can honor a
/// requested drag operation.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ExternalDragResponse {
    pub requested_operation: Option<TransferOperation>,
}
