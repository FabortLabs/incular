//! Packs ICU's word-break dictionaries for `src/dictionaries.rs`.
//!
//! Each dictionary is a UTF-16 trie. Its little-endian bytes are split into
//! the low bytes followed by the high bytes, which DEFLATE compresses about
//! 5% better than the interleaved form, then compressed at level 10.

use std::{env, fs, path::PathBuf};

use icu_provider::prelude::*;
use icu_segmenter::provider::{
    Baked, SegmenterDictionaryAutoV1, SegmenterDictionaryExtendedV1, UCharDictionaryBreakData,
};

fn load<M>(attributes: &str) -> Vec<u8>
where
    M: DataMarker<DataStruct = UCharDictionaryBreakData<'static>>,
    Baked: DataProvider<M>,
{
    let id = DataIdentifierBorrowed::for_marker_attributes(
        DataMarkerAttributes::try_from_str(attributes).expect("valid marker attributes"),
    );
    let response: DataResponse<M> = Baked
        .load(DataRequest {
            id,
            ..Default::default()
        })
        .unwrap_or_else(|error| panic!("ICU has no {attributes} dictionary: {error}"));
    let bytes = response.payload.get().trie_data.as_bytes();
    let mut planes = Vec::with_capacity(bytes.len());
    planes.extend(bytes.iter().step_by(2));
    planes.extend(bytes.iter().skip(1).step_by(2));
    miniz_oxide::deflate::compress_to_vec(&planes, 10)
}

fn main() {
    println!("cargo::rerun-if-changed=build.rs");
    if env::var_os("CARGO_FEATURE_COMPRESSED_DICTIONARIES").is_none() {
        return;
    }
    let out = PathBuf::from(env::var_os("OUT_DIR").expect("cargo sets OUT_DIR"));
    let mut dictionaries = vec![
        (
            "burmesedict",
            load::<SegmenterDictionaryExtendedV1>("burmesedict"),
        ),
        (
            "khmerdict",
            load::<SegmenterDictionaryExtendedV1>("khmerdict"),
        ),
        ("laodict", load::<SegmenterDictionaryExtendedV1>("laodict")),
        (
            "thaidict",
            load::<SegmenterDictionaryExtendedV1>("thaidict"),
        ),
    ];
    if env::var_os("CARGO_FEATURE_CHINESE_JAPANESE_DICTIONARY").is_some() {
        dictionaries.push(("cjdict", load::<SegmenterDictionaryAutoV1>("cjdict")));
    }
    for (name, packed) in dictionaries {
        fs::write(out.join(format!("{name}.deflate")), packed).expect("write a packed dictionary");
    }
}
