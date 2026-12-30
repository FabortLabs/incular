//! A settings struct as named JSON values, one per field, so that a field
//! which cannot be written or read costs no other field.

use std::{
    borrow::Cow,
    collections::{BTreeMap, BTreeSet},
    fmt,
};

use serde::{
    Deserializer, Serialize, Serializer,
    de::{DeserializeOwned, DeserializeSeed, IntoDeserializer, MapAccess, Visitor},
    ser::{Error as _, Impossible, SerializeMap, SerializeStruct},
};
use serde_json::{Map, Value};

use crate::StoreState;

pub(super) type Fields = Map<String, Value>;

/// What serializing a struct gave for each of its fields.
#[derive(Default)]
pub(super) struct Serialized {
    pub(super) values: Fields,
    /// Why the other fields have no value.
    failed: BTreeMap<String, String>,
}

impl Serialized {
    pub(super) fn of(state: &impl Serialize) -> Result<Self, String> {
        state
            .serialize(FieldSerializer)
            .map_err(|error| error.to_string())
    }

    fn has(&self, name: &str) -> bool {
        self.values.contains_key(name) || self.failed.contains_key(name)
    }

    /// Names the fields that have no value, and says why.
    pub(super) fn problem(&self) -> Option<String> {
        let problems = self
            .failed
            .iter()
            .map(|(name, error)| format!("`{name}`: {error}"))
            .collect::<Vec<_>>();
        (!problems.is_empty()).then(|| problems.join(", "))
    }

    fn insert(&mut self, name: String, value: Result<Value, serde_json::Error>) {
        match value {
            Ok(value) => {
                self.values.insert(name, value);
            }
            Err(error) => {
                self.failed.insert(name, error.to_string());
            }
        }
    }
}

/// Brings `saved` up to date with `current`, and returns the fields to write.
/// `None` removes one that is no longer serialized.
///
/// If such a field is one of the `defaults`, it is written as `null` instead:
/// a missing field would have its default again on the next start.
pub(super) fn take_changes(
    saved: &mut Fields,
    current: Serialized,
    defaults: &Fields,
) -> BTreeMap<String, Option<Value>> {
    let mut changes = BTreeMap::new();
    saved.retain(|name, _| {
        let kept = current.has(name);
        if !kept {
            let cleared = defaults.contains_key(name).then_some(Value::Null);
            changes.insert(name.clone(), cleared);
        }
        kept
    });
    for (name, value) in current.values {
        if saved.get(&name) != Some(&value) {
            changes.insert(name.clone(), Some(value.clone()));
            saved.insert(name, value);
        }
    }
    changes
}

/// The saved fields over the defaults, so a field added in this version has
/// its default. A field whose saved value no longer fits keeps its default
/// too, and the message names it.
pub(super) fn restore<T>(saved: &Fields) -> (T, Option<String>)
where
    T: StoreState + Default + Serialize + DeserializeOwned,
{
    let defaults = match Serialized::of(&T::default()) {
        Ok(defaults) => defaults,
        Err(error) => return (T::default(), Some(error)),
    };
    let nothing = Fields::new();
    if let Err(problem) = StandIns::BOTH
        .into_iter()
        .try_for_each(|stand_ins| read::<T>(&defaults, &nothing, stand_ins).map(drop))
    {
        return (T::default(), Some(problem));
    }

    // Serde cannot tell which field of a `#[serde(flatten)]` struct is wrong,
    // so the saved fields are then tried one after another.
    let mut usable = Cow::Borrowed(saved);
    let mut rejected = BTreeSet::new();
    if read::<T>(&defaults, saved, StandIns::Low).is_err() {
        let mut accepted = Fields::new();
        for (name, value) in saved {
            accepted.insert(name.clone(), value.clone());
            if read::<T>(&defaults, &accepted, StandIns::Low).is_err() {
                accepted.remove(name);
                rejected.insert(name.clone());
            }
        }
        usable = Cow::Owned(accepted);
    }

    // Fields that the saved values make no difference to are taken from
    // `T::default()` itself: JSON may be unable to hold their default, and
    // does not mention those with `#[serde(skip)]`. A saved value can equal
    // one stand-in, but not both.
    let mut state = T::default();
    for stand_ins in StandIns::BOTH {
        let before = read::<T>(&defaults, &nothing, stand_ins);
        let after = read::<T>(&defaults, &usable, stand_ins);
        if let (Ok((before, _)), Ok((after, unfit))) = (before, after) {
            state = state.with_changes(&before, after);
            rejected.extend(unfit);
        }
    }
    let problem = (!rejected.is_empty()).then(|| {
        let names = rejected.iter().map(|name| format!("`{name}`"));
        format!(
            "no valid value for {}",
            names.collect::<Vec<_>>().join(", ")
        )
    });
    (state, problem)
}

/// What takes the place of a default that JSON cannot hold, such as an
/// infinite number, while the other fields are read.
#[derive(Clone, Copy, PartialEq, Eq)]
enum StandIns {
    Low,
    High,
}

impl StandIns {
    const BOTH: [Self; 2] = [Self::Low, Self::High];

    /// The values to try in turn. First the default with a number for each
    /// `null`, which is what JSON makes of infinity and NaN.
    fn get(self, default: Option<&Value>, attempt: u8) -> Option<Value> {
        let high = self == Self::High;
        Some(match attempt {
            0 => {
                let mut value = default.cloned().unwrap_or_default();
                fill_nulls(&mut value, &Value::from(u8::from(high)));
                value
            }
            1 => Value::from(if high { "-" } else { "" }),
            2 => Value::from(high),
            3 => Value::Array(Vec::new()),
            4 => Value::Object(Map::new()),
            _ => return None,
        })
    }
}

fn fill_nulls(value: &mut Value, with: &Value) {
    match value {
        Value::Null => *value = with.clone(),
        Value::Array(values) => values.iter_mut().for_each(|value| fill_nulls(value, with)),
        Value::Object(fields) => fields
            .values_mut()
            .for_each(|value| fill_nulls(value, with)),
        Value::Bool(_) | Value::Number(_) | Value::String(_) => {}
    }
}

struct Entry<'a> {
    name: &'a str,
    value: Cow<'a, Value>,
    origin: Origin,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Origin {
    Saved,
    Default,
    /// With the number of stand-ins tried before.
    StandIn(u8),
}

impl<'a> Entry<'a> {
    fn unsaved(name: &'a str, defaults: &'a Serialized, stand_ins: StandIns) -> Option<Self> {
        match defaults.values.get(name) {
            Some(value) => Some(Self {
                name,
                value: Cow::Borrowed(value),
                origin: Origin::Default,
            }),
            None => Self::stand_in(name, defaults, stand_ins, 0),
        }
    }

    fn stand_in(
        name: &'a str,
        defaults: &Serialized,
        stand_ins: StandIns,
        attempt: u8,
    ) -> Option<Self> {
        let value = stand_ins.get(defaults.values.get(name), attempt)?;
        Some(Self {
            name,
            value: Cow::Owned(value),
            origin: Origin::StandIn(attempt),
        })
    }
}

/// Reads a `T` from the saved fields and the defaults of the others, and
/// names the saved fields that do not fit. Fails with a message if serde does
/// not say which field is wrong, or if a default has no stand-in.
fn read<T: DeserializeOwned>(
    defaults: &Serialized,
    saved: &Fields,
    stand_ins: StandIns,
) -> Result<(T, BTreeSet<String>), String> {
    let mut entries = defaults
        .values
        .keys()
        .chain(defaults.failed.keys())
        .filter(|name| !saved.contains_key(*name))
        .filter_map(|name| Entry::unsaved(name, defaults, stand_ins))
        .chain(saved.iter().map(|(name, value)| Entry {
            name,
            value: Cow::Borrowed(value),
            origin: Origin::Saved,
        }))
        .collect::<Vec<_>>();
    let mut unfit = BTreeSet::new();
    // Every round removes or replaces the entry that is wrong, or adds a
    // missing one, and none comes back to where it was.
    loop {
        let mut current = None;
        let problem = match T::deserialize(FieldDeserializer {
            entries: &entries,
            next: 0,
            current: &mut current,
        }) {
            Ok(state) => return Ok((state, unfit)),
            Err(problem) => problem,
        };
        let unnamed = || format!("the settings cannot be read: {problem}");
        match problem {
            Problem::Missing(name) => {
                if entries.iter().any(|entry| entry.name == name) {
                    return Err(unnamed());
                }
                if saved.contains_key(name) {
                    unfit.insert(name.to_owned());
                }
                entries.push(
                    Entry::unsaved(name, defaults, stand_ins)
                        .ok_or_else(|| unusable_default(name))?,
                );
            }
            // An old name of the field (`#[serde(alias)]`) is there as well.
            // Its value comes before the default, and after a saved value
            // under the present name.
            Problem::Duplicate(name) => {
                let default = entries
                    .iter()
                    .position(|entry| entry.name == name && entry.origin != Origin::Saved);
                let index = default.or(current).ok_or_else(unnamed)?;
                let entry = entries.remove(index);
                if default.is_none() && entry.name == name {
                    entries.insert(0, entry);
                }
            }
            // From another version of the app, in a struct with
            // `#[serde(deny_unknown_fields)]`.
            Problem::Unknown => {
                entries.remove(current.ok_or_else(unnamed)?);
            }
            Problem::Other(_) => {
                let index = current.ok_or_else(unnamed)?;
                let Entry { name, origin, .. } = entries[index];
                let next = match origin {
                    Origin::Saved if entries[index].value.is_null() => {
                        match defaults.values.get(name) {
                            // An infinite number, which is the default.
                            Some(Value::Null) => Entry::unsaved(name, defaults, stand_ins),
                            // Written for a field that is not serialized any
                            // more: its `#[serde(default)]` applies.
                            _ => None,
                        }
                    }
                    Origin::Saved => {
                        unfit.insert(name.to_owned());
                        if defaults.has(name) {
                            Entry::unsaved(name, defaults, stand_ins)
                        } else {
                            None
                        }
                    }
                    Origin::Default => Entry::stand_in(name, defaults, stand_ins, 0),
                    Origin::StandIn(tried) => Some(
                        Entry::stand_in(name, defaults, stand_ins, tried + 1)
                            .ok_or_else(|| unusable_default(name))?,
                    ),
                };
                match next {
                    Some(entry) => entries[index] = entry,
                    None => {
                        entries.remove(index);
                    }
                }
            }
        }
    }
}

fn unusable_default(name: &str) -> String {
    format!("the default of `{name}` cannot be saved as JSON and read back")
}

/// Why a struct cannot be read from its fields.
#[derive(Debug)]
enum Problem {
    Missing(&'static str),
    Duplicate(&'static str),
    Unknown,
    Other(String),
}

impl fmt::Display for Problem {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Missing(name) => write!(formatter, "missing field `{name}`"),
            Self::Duplicate(name) => write!(formatter, "duplicate field `{name}`"),
            Self::Unknown => formatter.write_str("unknown field"),
            Self::Other(message) => formatter.write_str(message),
        }
    }
}

impl std::error::Error for Problem {}

impl serde::de::Error for Problem {
    fn custom<M: fmt::Display>(message: M) -> Self {
        Self::Other(message.to_string())
    }

    fn missing_field(field: &'static str) -> Self {
        Self::Missing(field)
    }

    fn duplicate_field(field: &'static str) -> Self {
        Self::Duplicate(field)
    }

    fn unknown_field(_field: &str, _expected: &'static [&'static str]) -> Self {
        Self::Unknown
    }
}

/// Reads a struct from entries, and leaves the index of the one it was
/// reading when it failed in `current`.
struct FieldDeserializer<'de, 'a> {
    entries: &'de [Entry<'de>],
    next: usize,
    current: &'a mut Option<usize>,
}

impl<'de> Deserializer<'de> for FieldDeserializer<'de, '_> {
    type Error = Problem;

    fn deserialize_any<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Problem> {
        visitor.visit_map(self)
    }

    serde::forward_to_deserialize_any! {
        bool i8 i16 i32 i64 i128 u8 u16 u32 u64 u128 f32 f64 char str string
        bytes byte_buf option unit unit_struct newtype_struct seq tuple
        tuple_struct map struct enum identifier ignored_any
    }
}

impl<'de> MapAccess<'de> for FieldDeserializer<'de, '_> {
    type Error = Problem;

    fn next_key_seed<K: DeserializeSeed<'de>>(
        &mut self,
        seed: K,
    ) -> Result<Option<K::Value>, Problem> {
        // What fails after the last entry is not the fault of any.
        *self.current = (self.next < self.entries.len()).then_some(self.next);
        let Some(entry) = self.entries.get(self.next) else {
            return Ok(None);
        };
        self.next += 1;
        seed.deserialize(entry.name.into_deserializer()).map(Some)
    }

    fn next_value_seed<S: DeserializeSeed<'de>>(&mut self, seed: S) -> Result<S::Value, Problem> {
        let index = self.current.expect("serde reads a key before its value");
        let value: &'de Value = &self.entries[index].value;
        seed.deserialize(value)
            .map_err(|error| Problem::Other(error.to_string()))
    }
}

/// Serializes a struct field by field. `serde_json::to_value` gives up with
/// the first field that fails.
struct FieldSerializer;

fn not_a_struct() -> serde_json::Error {
    serde_json::Error::custom("the settings type must serialize as a struct with named fields")
}

macro_rules! reject {
    ($($method:ident($($argument:ty),*) -> $result:ty;)*) => {
        $(fn $method(self, $(_: $argument),*) -> Result<$result, Self::Error> {
            Err(not_a_struct())
        })*
    };
}

impl Serializer for FieldSerializer {
    type Ok = Serialized;
    type Error = serde_json::Error;
    type SerializeSeq = Impossible<Serialized, Self::Error>;
    type SerializeTuple = Impossible<Serialized, Self::Error>;
    type SerializeTupleStruct = Impossible<Serialized, Self::Error>;
    type SerializeTupleVariant = Impossible<Serialized, Self::Error>;
    type SerializeMap = MapSerializer;
    type SerializeStruct = Serialized;
    type SerializeStructVariant = Impossible<Serialized, Self::Error>;

    fn serialize_struct(
        self,
        _name: &'static str,
        _length: usize,
    ) -> Result<Self::SerializeStruct, Self::Error> {
        Ok(Serialized::default())
    }

    /// Structs with a `#[serde(flatten)]` field serialize as a map.
    fn serialize_map(self, _length: Option<usize>) -> Result<Self::SerializeMap, Self::Error> {
        Ok(MapSerializer::default())
    }

    fn serialize_newtype_struct<V: Serialize + ?Sized>(
        self,
        _name: &'static str,
        value: &V,
    ) -> Result<Serialized, Self::Error> {
        value.serialize(self)
    }

    fn serialize_some<V: Serialize + ?Sized>(self, _value: &V) -> Result<Serialized, Self::Error> {
        Err(not_a_struct())
    }

    fn serialize_newtype_variant<V: Serialize + ?Sized>(
        self,
        _name: &'static str,
        _index: u32,
        _variant: &'static str,
        _value: &V,
    ) -> Result<Serialized, Self::Error> {
        Err(not_a_struct())
    }

    reject! {
        serialize_bool(bool) -> Serialized;
        serialize_i8(i8) -> Serialized;
        serialize_i16(i16) -> Serialized;
        serialize_i32(i32) -> Serialized;
        serialize_i64(i64) -> Serialized;
        serialize_u8(u8) -> Serialized;
        serialize_u16(u16) -> Serialized;
        serialize_u32(u32) -> Serialized;
        serialize_u64(u64) -> Serialized;
        serialize_f32(f32) -> Serialized;
        serialize_f64(f64) -> Serialized;
        serialize_char(char) -> Serialized;
        serialize_str(&str) -> Serialized;
        serialize_bytes(&[u8]) -> Serialized;
        serialize_none() -> Serialized;
        serialize_unit() -> Serialized;
        serialize_unit_struct(&'static str) -> Serialized;
        serialize_unit_variant(&'static str, u32, &'static str) -> Serialized;
        serialize_seq(Option<usize>) -> Self::SerializeSeq;
        serialize_tuple(usize) -> Self::SerializeTuple;
        serialize_tuple_struct(&'static str, usize) -> Self::SerializeTupleStruct;
        serialize_tuple_variant(&'static str, u32, &'static str, usize)
            -> Self::SerializeTupleVariant;
        serialize_struct_variant(&'static str, u32, &'static str, usize)
            -> Self::SerializeStructVariant;
    }
}

impl SerializeStruct for Serialized {
    type Ok = Self;
    type Error = serde_json::Error;

    fn serialize_field<V: Serialize + ?Sized>(
        &mut self,
        name: &'static str,
        value: &V,
    ) -> Result<(), Self::Error> {
        self.insert(name.to_owned(), serde_json::to_value(value));
        Ok(())
    }

    fn end(self) -> Result<Self, Self::Error> {
        Ok(self)
    }
}

#[derive(Default)]
struct MapSerializer {
    fields: Serialized,
    name: Option<String>,
}

impl SerializeMap for MapSerializer {
    type Ok = Serialized;
    type Error = serde_json::Error;

    fn serialize_key<K: Serialize + ?Sized>(&mut self, key: &K) -> Result<(), Self::Error> {
        self.name = Some(match serde_json::to_value(key)? {
            Value::String(name) => name,
            Value::Number(number) => number.to_string(),
            _ => return Err(not_a_struct()),
        });
        Ok(())
    }

    fn serialize_value<V: Serialize + ?Sized>(&mut self, value: &V) -> Result<(), Self::Error> {
        let name = self
            .name
            .take()
            .expect("serde writes a key before its value");
        self.fields.insert(name, serde_json::to_value(value));
        Ok(())
    }

    fn end(self) -> Result<Serialized, Self::Error> {
        Ok(self.fields)
    }
}
