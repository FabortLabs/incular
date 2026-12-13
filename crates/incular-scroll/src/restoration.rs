use incular_core::{RestorationKey, RestorationScope};

#[derive(Clone)]
pub(crate) struct ScrollRestoration {
    pub(crate) scope: RestorationScope,
    pub(crate) key: RestorationKey,
    pub(crate) viewport: bool,
    pub(crate) dirty: bool,
    pub(crate) page_fraction: Option<f32>,
    pub(crate) viewport_extent: f32,
}

pub(crate) fn restored_scroll_offset(value: serde_json::Value, signed: bool) -> Option<f32> {
    let offset = value.get("offset")?.as_f64()? as f32;
    (offset.is_finite() && (signed || offset >= 0.)).then_some(offset)
}

pub(crate) fn persist_scroll_offset(restoration: Option<ScrollRestoration>, offset: f32) {
    if let Some(restoration) = restoration
        && offset.is_finite()
        && (restoration.viewport || offset >= 0.)
    {
        let value = if let Some(fraction) = restoration.page_fraction {
            if restoration.viewport_extent <= 0. {
                return;
            }
            crate::page_for_pixels(offset, restoration.viewport_extent, fraction)
        } else {
            offset
        };
        restoration
            .scope
            .set_json(&restoration.key, serde_json::json!({ "offset": value }));
    }
}
