//! Bytes Kotlin's `Packet` reads back: little-endian numbers, and strings as
//! their length in UTF-16 units (-1 for none) and the units.

#[derive(Default)]
pub(super) struct Packet(Vec<u8>);

impl Packet {
    pub(super) fn int(&mut self, value: i32) {
        self.0.extend_from_slice(&value.to_le_bytes());
    }

    pub(super) fn long(&mut self, value: i64) {
        self.0.extend_from_slice(&value.to_le_bytes());
    }

    pub(super) fn float(&mut self, value: f32) {
        self.0.extend_from_slice(&value.to_le_bytes());
    }

    pub(super) fn count(&mut self, count: usize) {
        self.int(i32::try_from(count).unwrap_or(i32::MAX));
    }

    pub(super) fn text(&mut self, text: Option<&str>) {
        let Some(text) = text else {
            self.int(-1);
            return;
        };
        self.count(text.encode_utf16().count());
        for unit in text.encode_utf16() {
            self.0.extend_from_slice(&unit.to_le_bytes());
        }
    }

    pub(super) fn into_bytes(self) -> Vec<u8> {
        self.0
    }
}
