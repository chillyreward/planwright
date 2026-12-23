//! Reading command parameters with messages a person (or an agent) can act on.

use pw_geom::{Mm, PointMm};
use serde_json::Value;

use crate::CmdError;

pub fn refuse<T>(msg: impl Into<String>) -> Result<T, CmdError> {
    Err(CmdError::Refused(msg.into()))
}

pub fn str<'a>(p: &'a Value, key: &str) -> Result<&'a str, CmdError> {
    p.get(key)
        .and_then(Value::as_str)
        .ok_or_else(|| CmdError::Refused(format!("`{key}` is required (text)")))
}

pub fn opt_str<'a>(p: &'a Value, key: &str) -> Option<&'a str> {
    p.get(key).and_then(Value::as_str)
}

/// A whole number of millimetres. Fractions are refused rather than silently rounded.
pub fn mm(p: &Value, key: &str) -> Result<Mm, CmdError> {
    opt_mm(p, key)?.ok_or_else(|| CmdError::Refused(format!("`{key}` is required, in whole millimetres")))
}

pub fn opt_mm(p: &Value, key: &str) -> Result<Option<Mm>, CmdError> {
    match p.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(v) => v.as_i64().map(Some).ok_or_else(|| {
            CmdError::Refused(format!("`{key}` must be a whole number of millimetres, not {v}"))
        }),
    }
}

/// A point given as `[x, y]` or `{ "x": .., "y": .. }`, in whole millimetres.
pub fn point(p: &Value, key: &str) -> Result<PointMm, CmdError> {
    let v = p
        .get(key)
        .ok_or_else(|| CmdError::Refused(format!("`{key}` is required, as [x, y] in mm")))?;
    point_value(v)
        .ok_or_else(|| CmdError::Refused(format!("`{key}` must be [x, y] in whole millimetres, not {v}")))
}

pub fn point_value(v: &Value) -> Option<PointMm> {
    match v {
        Value::Array(a) if a.len() == 2 => Some(PointMm::new(a[0].as_i64()?, a[1].as_i64()?)),
        Value::Object(o) => Some(PointMm::new(o.get("x")?.as_i64()?, o.get("y")?.as_i64()?)),
        _ => None,
    }
}

/// `wall: "w1"` or `walls: ["w1", "w2"]`.
pub fn ids(p: &Value, one: &str, many: &str) -> Result<Vec<String>, CmdError> {
    if let Some(s) = p.get(one).and_then(Value::as_str) {
        return Ok(vec![s.to_owned()]);
    }
    if let Some(a) = p.get(many).and_then(Value::as_array) {
        let v: Vec<String> = a.iter().filter_map(Value::as_str).map(str::to_owned).collect();
        if !v.is_empty() && v.len() == a.len() {
            return Ok(v);
        }
    }
    refuse(format!("`{one}` (an id) or `{many}` (a list of ids) is required"))
}
