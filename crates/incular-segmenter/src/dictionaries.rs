//! The packed dictionaries `build.rs` writes, served as ICU data.

use std::sync::OnceLock;

use icu_provider::prelude::*;
use icu_segmenter::provider::{
    SegmenterDictionaryAutoV1, SegmenterDictionaryExtendedV1, UCharDictionaryBreakData,
};
use zerovec::{ZeroVec, ule::AsULE};

use crate::Dictionaries;

struct Packed {
    attributes: &'static str,
    dictionary: Dictionaries,
    bytes: &'static [u8],
}

macro_rules! packed {
    ($attributes:literal, $dictionary:ident) => {
        Packed {
            attributes: $attributes,
            dictionary: Dictionaries::$dictionary,
            bytes: include_bytes!(concat!(env!("OUT_DIR"), "/", $attributes, ".deflate")),
        }
    };
}

/// How many dictionaries are linked.
const LINKED: usize = if cfg!(feature = "chinese-japanese-dictionary") {
    5
} else {
    4
};

static PACKED: [Packed; LINKED] = [
    #[cfg(feature = "chinese-japanese-dictionary")]
    packed!("cjdict", CHINESE_JAPANESE),
    packed!("burmesedict", BURMESE),
    packed!("khmerdict", KHMER),
    packed!("laodict", LAO),
    packed!("thaidict", THAI),
];

/// Each dictionary, unpacked on first use and kept for the process.
static UNPACKED: [OnceLock<UCharDictionaryBreakData<'static>>; LINKED] =
    [const { OnceLock::new() }; LINKED];

/// Stands in for the Chinese and Japanese dictionary without the
/// `chinese-japanese-dictionary` feature: a trie whose one word, U+FFFF
/// twice, never matches text. ICU's segmenter then ends a word after every
/// Han character, as UAX #29's rules do on their own, and keeps kana runs
/// together. Without any data for the script it would make a whole run one
/// word instead. The units are a two-unit linear-match node (0x0031), its
/// units, and a final value of 1 (0x8001).
#[cfg(not(feature = "chinese-japanese-dictionary"))]
static PER_CHARACTER: UCharDictionaryBreakData<'static> = UCharDictionaryBreakData {
    trie_data: ZeroVec::new_borrowed(&[
        zerovec::ule::RawBytesULE(0x0031_u16.to_le_bytes()),
        zerovec::ule::RawBytesULE(0xFFFF_u16.to_le_bytes()),
        zerovec::ule::RawBytesULE(0xFFFF_u16.to_le_bytes()),
        zerovec::ule::RawBytesULE(0x8001_u16.to_le_bytes()),
    ]),
};

fn unpack(packed: &Packed) -> UCharDictionaryBreakData<'static> {
    let planes = miniz_oxide::inflate::decompress_to_vec(packed.bytes)
        .expect("build.rs wrote a valid DEFLATE stream");
    let (low, high) = planes.split_at(planes.len() / 2);
    let units: Vec<_> = low
        .iter()
        .zip(high)
        .map(|(&low, &high)| u16::from_le_bytes([low, high]).to_unaligned())
        .collect();
    // The segmenter clones `trie_data` for every run of text it segments.
    // A borrowed `ZeroVec` clones as a pointer copy; an owned one would copy
    // the whole dictionary each time. The data lives for the process anyway.
    UCharDictionaryBreakData {
        trie_data: ZeroVec::new_borrowed(units.leak()),
    }
}

/// An ICU data provider of the packed dictionaries in a set. A dictionary
/// outside the set reads as missing, which the segmenter treats as having
/// no model for that script.
pub(crate) struct Provider(pub(crate) Dictionaries);

impl Provider {
    fn load<M>(&self, request: DataRequest<'_>) -> Result<DataResponse<M>, DataError>
    where
        M: DataMarker<DataStruct = UCharDictionaryBreakData<'static>>,
    {
        let attributes = request.id.marker_attributes.as_str();
        #[cfg(not(feature = "chinese-japanese-dictionary"))]
        if attributes == "cjdict" && self.0.contains(Dictionaries::CHINESE_JAPANESE) {
            return Ok(DataResponse {
                metadata: DataResponseMetadata::default(),
                payload: DataPayload::from_static_ref(&PER_CHARACTER),
            });
        }
        PACKED
            .iter()
            .zip(&UNPACKED)
            .find(|(packed, _)| {
                packed.attributes == attributes && self.0.contains(packed.dictionary)
            })
            .map(|(packed, unpacked)| DataResponse {
                metadata: DataResponseMetadata::default(),
                payload: DataPayload::from_static_ref(unpacked.get_or_init(|| unpack(packed))),
            })
            .ok_or_else(|| DataErrorKind::IdentifierNotFound.with_req(M::INFO, request))
    }
}

impl DataProvider<SegmenterDictionaryAutoV1> for Provider {
    fn load(
        &self,
        request: DataRequest<'_>,
    ) -> Result<DataResponse<SegmenterDictionaryAutoV1>, DataError> {
        Provider::load(self, request)
    }
}

impl DataProvider<SegmenterDictionaryExtendedV1> for Provider {
    fn load(
        &self,
        request: DataRequest<'_>,
    ) -> Result<DataResponse<SegmenterDictionaryExtendedV1>, DataError> {
        Provider::load(self, request)
    }
}
