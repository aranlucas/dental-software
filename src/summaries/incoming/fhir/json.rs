//! Parse the submitted text exactly once. Reject repeated properties rather
//! than letting the last copy replace a patient identifier or status.
use super::*;
use serde::de::{Deserialize, Deserializer, Error, MapAccess, SeqAccess, Visitor};
struct Safe(Value);
struct Reader;
impl<'de> Deserialize<'de> for Safe {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        d.deserialize_any(Reader)
    }
}
impl<'de> Visitor<'de> for Reader {
    type Value = Safe;
    fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str("a plain R4 property")
    }
    fn visit_str<E: Error>(self, v: &str) -> Result<Safe, E> {
        if v.trim().is_empty() {
            return Err(E::custom("empty string"));
        }
        Ok(Safe(json!(v)))
    }
    fn visit_i64<E: Error>(self, v: i64) -> Result<Safe, E> {
        Ok(Safe(json!(v)))
    }
    fn visit_u64<E: Error>(self, v: u64) -> Result<Safe, E> {
        Ok(Safe(json!(v)))
    }
    fn visit_f64<E: Error>(self, v: f64) -> Result<Safe, E> {
        Ok(Safe(json!(v)))
    }
    fn visit_bool<E: Error>(self, v: bool) -> Result<Safe, E> {
        Ok(Safe(json!(v)))
    }
    fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Safe, A::Error> {
        let mut fields = serde_json::Map::new();
        while let Some(k) = map.next_key::<String>()? {
            if fields.contains_key(&k)
                || k.starts_with('_')
                || matches!(
                    k.as_str(),
                    "modifierExtension" | "implicitRules" | "contained" | "extension"
                )
            {
                return Err(A::Error::custom("repeated or unsupported field"));
            }
            fields.insert(k, map.next_value::<Safe>()?.0);
        }
        if fields.is_empty() {
            return Err(A::Error::custom("empty object"));
        }
        Ok(Safe(Value::Object(fields)))
    }
    fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Safe, A::Error> {
        let mut values = vec![];
        while let Some(v) = seq.next_element::<Safe>()? {
            values.push(v.0)
        }
        if values.is_empty() {
            return Err(A::Error::custom("empty list"));
        }
        Ok(Safe(Value::Array(values)))
    }
}
pub(super) fn read(input: &str) -> ApiResult<Value> {
    serde_json::from_str::<Safe>(input).map(|s|s.0).map_err(|_|bad("Use a plain FHIR R4 JSON document without duplicate, empty, extended or contained fields."))
}
