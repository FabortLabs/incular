//! PipeWire's "plain old data": the values that both sides of a stream
//! negotiate with. Its C headers build and read them inline, so the library
//! has no functions for it.
//!
//! A value is its length in bytes, its type and its body, padded to 8 bytes.

const ID: u32 = 3;
const INT: u32 = 4;
const LONG: u32 = 5;
const RECTANGLE: u32 = 10;
const FRACTION: u32 = 11;
const OBJECT: u32 = 15;
const CHOICE: u32 = 19;

/// `enum spa_choice_type`.
#[derive(Clone, Copy)]
pub(super) enum Choice {
    /// The default, the least and the most.
    Range = 1,
    /// The default, and then all there are.
    Enum = 3,
    /// Bits, of which one is picked.
    Flags = 4,
}

#[derive(Clone, Copy)]
pub(super) enum Value {
    Id(u32),
    Int(i32),
    Long(i64),
    /// Width and height.
    Rectangle(u32, u32),
    /// A number divided by another.
    Fraction(u32, u32),
}

impl Value {
    const fn kind(self) -> u32 {
        match self {
            Self::Id(_) => ID,
            Self::Int(_) => INT,
            Self::Long(_) => LONG,
            Self::Rectangle(..) => RECTANGLE,
            Self::Fraction(..) => FRACTION,
        }
    }

    fn body(self, to: &mut Vec<u8>) {
        match self {
            Self::Id(value) => to.extend(value.to_ne_bytes()),
            Self::Int(value) => to.extend(value.to_ne_bytes()),
            Self::Long(value) => to.extend(value.to_ne_bytes()),
            Self::Rectangle(first, second) | Self::Fraction(first, second) => {
                to.extend(first.to_ne_bytes());
                to.extend(second.to_ne_bytes());
            }
        }
    }
}

/// The value that PipeWire refuses to drop when the other side lacks it.
pub(super) const MANDATORY: u32 = 1 << 3;

/// Builds an object of properties.
pub(super) struct Object(Vec<u8>);

impl Object {
    pub(super) fn new(kind: u32, id: u32) -> Self {
        let mut bytes = Vec::with_capacity(256);
        for word in [0, OBJECT, kind, id] {
            bytes.extend(word.to_ne_bytes());
        }
        Self(bytes)
    }

    pub(super) fn with(self, key: u32, value: Value) -> Self {
        self.with_flags(key, 0, value)
    }

    pub(super) fn with_flags(mut self, key: u32, flags: u32, value: Value) -> Self {
        let mut body = Vec::with_capacity(8);
        value.body(&mut body);
        self.property(key, flags, value.kind(), &body);
        self
    }

    /// Leaves the other side a choice. All values are of the same kind.
    pub(super) fn choice(mut self, key: u32, choice: Choice, values: &[Value]) -> Self {
        let mut body = Vec::with_capacity(64);
        let mut length = 0;
        let kind = values.first().map_or(0, |value| value.kind());
        for word in [choice as u32, 0, 0, kind] {
            body.extend(word.to_ne_bytes());
        }
        for value in values {
            let start = body.len();
            value.body(&mut body);
            length = body.len() - start;
        }
        body[8..12].copy_from_slice(&(length as u32).to_ne_bytes());
        self.property(key, 0, CHOICE, &body);
        self
    }

    fn property(&mut self, key: u32, flags: u32, kind: u32, body: &[u8]) {
        for word in [key, flags, body.len() as u32, kind] {
            self.0.extend(word.to_ne_bytes());
        }
        self.0.extend(body);
        self.0.resize(self.0.len().next_multiple_of(8), 0);
    }

    /// The finished object, aligned as PipeWire wants it.
    pub(super) fn finish(mut self) -> Vec<u64> {
        let length = (self.0.len() - 8) as u32;
        self.0[..4].copy_from_slice(&length.to_ne_bytes());
        let (words, _) = self.0.as_chunks::<8>();
        words.iter().map(|word| u64::from_ne_bytes(*word)).collect()
    }
}

/// The bytes of a value, whose length comes first.
///
/// # Safety
///
/// `pod` is null or a value of PipeWire that lives as long as the result.
pub(super) unsafe fn bytes<'a>(pod: *const u32) -> Option<&'a [u8]> {
    if pod.is_null() {
        return None;
    }
    // SAFETY: every value starts with its length, and has that many bytes
    // behind the first two words.
    unsafe {
        let length = pod.read() as usize;
        Some(std::slice::from_raw_parts(pod.cast(), length + 8))
    }
}

fn word(bytes: &[u8], index: usize) -> Option<u32> {
    let bytes = bytes.get(index * 4..index * 4 + 4)?;
    Some(u32::from_ne_bytes(bytes.try_into().ok()?))
}

/// The value of `key` in an object, or the first of a choice.
pub(super) fn property(object: &[u8], key: u32) -> Option<Value> {
    if word(object, 1)? != OBJECT {
        return None;
    }
    let mut rest = object.get(16..)?;
    loop {
        // Key, flags, length and type.
        let found = word(rest, 0)?;
        let length = word(rest, 2)? as usize;
        if found == key {
            let body = rest.get(16..16 + length)?;
            return match word(rest, 3)? {
                CHOICE => value(word(body, 3)?, body.get(16..)?),
                kind => value(kind, body),
            };
        }
        rest = rest.get(16 + length.next_multiple_of(8)..)?;
    }
}

fn value(kind: u32, body: &[u8]) -> Option<Value> {
    let first = word(body, 0)?;
    Some(match kind {
        ID => Value::Id(first),
        INT => Value::Int(first.cast_signed()),
        LONG => Value::Long(i64::from_ne_bytes(body.get(..8)?.try_into().ok()?)),
        RECTANGLE => Value::Rectangle(first, word(body, 1)?),
        FRACTION => Value::Fraction(first, word(body, 1)?),
        _ => return None,
    })
}
