//! Data shared by the authenticated dashboard and the Windows shell.
pub mod desktop;
pub mod packaged;
pub mod ssh;
pub mod tabs;
pub mod viewer;
use schemars::{JsonSchema, Schema, SchemaGenerator};
use serde::{Deserialize, Deserializer, Serialize, de::Error};
use std::borrow::Cow;

pub(crate) fn defined<'de, D: Deserializer<'de>, T: Deserialize<'de>>(
    d: D,
) -> Result<Option<T>, D::Error> {
    T::deserialize(d).map(Some)
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
#[serde(transparent)]
pub struct Integer<const MIN: i64, const MAX: i64>(pub i64);
impl<'de, const MIN: i64, const MAX: i64> Deserialize<'de> for Integer<MIN, MAX> {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let n = i64::deserialize(d)?;
        if (MIN..=MAX).contains(&n) {
            Ok(Self(n))
        } else {
            Err(D::Error::custom("Integer outside permitted range"))
        }
    }
}
impl<const MIN: i64, const MAX: i64> JsonSchema for Integer<MIN, MAX> {
    fn schema_name() -> Cow<'static, str> {
        format!("Integer_{MIN}_{MAX}").into()
    }
    fn json_schema(_: &mut SchemaGenerator) -> Schema {
        schemars::json_schema!({"type":"integer","minimum":MIN,"maximum":MAX})
    }
}

#[derive(Serialize)]
#[serde(transparent)]
pub struct Flag<const VALUE: bool>(bool);
impl<const VALUE: bool> Default for Flag<VALUE> {
    fn default() -> Self {
        Self(VALUE)
    }
}
impl<'de, const VALUE: bool> Deserialize<'de> for Flag<VALUE> {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        if bool::deserialize(d)? == VALUE {
            Ok(Self(VALUE))
        } else {
            Err(D::Error::custom("Unexpected boolean"))
        }
    }
}
impl<const VALUE: bool> JsonSchema for Flag<VALUE> {
    fn schema_name() -> Cow<'static, str> {
        if VALUE { "True".into() } else { "False".into() }
    }
    fn json_schema(_: &mut SchemaGenerator) -> Schema {
        schemars::json_schema!({"type":"boolean","const":VALUE})
    }
}
#[derive(Serialize)]
#[serde(transparent)]
pub struct Text<const MIN: usize, const MAX: usize, const NO_NUL: bool>(pub String);
impl<'de, const MIN: usize, const MAX: usize, const NO_NUL: bool> Deserialize<'de>
    for Text<MIN, MAX, NO_NUL>
{
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let value = String::deserialize(d)?;
        if (MIN..=MAX).contains(&value.encode_utf16().count())
            && (!NO_NUL || !value.contains('\0'))
        {
            Ok(Self(value))
        } else {
            Err(D::Error::custom("Invalid text"))
        }
    }
}
impl<const MIN: usize, const MAX: usize, const NO_NUL: bool> JsonSchema
    for Text<MIN, MAX, NO_NUL>
{
    fn schema_name() -> Cow<'static, str> {
        format!("Text_{MIN}_{MAX}_{NO_NUL}").into()
    }
    fn json_schema(_: &mut SchemaGenerator) -> Schema {
        let pattern = if NO_NUL {
            r"^[^\u0000\p{Cs}]*$"
        } else {
            r"^[^\p{Cs}]*$"
        };
        schemars::json_schema!({"type":"string","minLength":MIN,"x-maxUtf16Length":MAX,"pattern":pattern})
    }
}

macro_rules! string_choices {
    ($name:ident { $($variant:ident: $wire:literal),+ $(,)? }) => {
        #[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, schemars::JsonSchema)]
        pub enum $name { $(#[serde(rename=$wire)] $variant),+ }
        impl<'de> serde::Deserialize<'de> for $name {
            fn deserialize<D: serde::Deserializer<'de>>(d:D)->Result<Self,D::Error>{
                match std::borrow::Cow::<'de,str>::deserialize(d)?.as_ref(){
                    $($wire=>Ok(Self::$variant),)+_=>Err(serde::de::Error::custom(concat!("Invalid ", stringify!($name))))
                }
            }
        }
    }
}
pub(crate) use string_choices;
