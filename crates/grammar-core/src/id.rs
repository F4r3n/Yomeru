//! [`PointId`], generated from `data/grammar.toml` by `build.rs`.

use std::fmt;

use serde::{Deserialize, Deserializer, Serialize, Serializer};

include!(concat!(env!("OUT_DIR"), "/point_id.rs"));

impl fmt::Display for PointId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl std::str::FromStr for PointId {
    type Err = UnknownPoint;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        PointId::parse(s).ok_or_else(|| UnknownPoint(s.to_owned()))
    }
}

/// An id `data/grammar.toml` doesn't have.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnknownPoint(pub String);

impl fmt::Display for UnknownPoint {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "no grammar point {:?} in grammar.toml", self.0)
    }
}

impl std::error::Error for UnknownPoint {}

// As its string, so grammar.bin, JSON and the extension keep "te-mo-ii".
impl Serialize for PointId {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(self.as_str())
    }
}

impl<'de> Deserialize<'de> for PointId {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let s = <std::borrow::Cow<'de, str>>::deserialize(d)?;
        PointId::parse(&s).ok_or_else(|| serde::de::Error::custom(UnknownPoint(s.into_owned())))
    }
}
