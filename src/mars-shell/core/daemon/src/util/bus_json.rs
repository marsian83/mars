use serde_json::{Map, Value};
use zbus::zvariant::Value as ZValue;

pub fn json_of(v: &ZValue) -> Value {
    match v {
        ZValue::U8(x) => (*x).into(),
        ZValue::Bool(x) => (*x).into(),
        ZValue::I16(x) => (*x).into(),
        ZValue::U16(x) => (*x).into(),
        ZValue::I32(x) => (*x).into(),
        ZValue::U32(x) => (*x).into(),
        ZValue::I64(x) => (*x).into(),
        ZValue::U64(x) => (*x).into(),
        ZValue::F64(x) => (*x).into(),
        ZValue::Str(s) => s.as_str().into(),
        ZValue::Signature(s) => s.to_string().into(),
        ZValue::ObjectPath(p) => p.as_str().into(),
        ZValue::Value(inner) => json_of(inner),
        ZValue::Array(a) => Value::Array(a.iter().map(json_of).collect()),
        ZValue::Dict(d) => {
            let mut m = Map::new();
            for (k, v) in d.iter() {
                let key = match json_of(k) {
                    Value::String(s) => s,
                    other => other.to_string(),
                };
                m.insert(key, json_of(v));
            }
            Value::Object(m)
        }
        ZValue::Structure(s) => Value::Array(s.fields().iter().map(json_of).collect()),
        ZValue::Fd(_) => Value::Null,
    }
}
