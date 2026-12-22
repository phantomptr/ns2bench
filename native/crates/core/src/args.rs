//! Reading the values of a request: a value of the wrong kind is an error, never "nothing".
//! (`"buttons": "A"` used to press nothing and answer ok; on a release it let go of everything.)

use anyhow::{bail, Result};
use serde_json::Value;

/// A list of names. One name may be given as plain text ("A" is ["A"]); left out: none.
pub fn names(v: &Value, key: &str) -> Result<Vec<String>> {
    match &v[key] {
        Value::Null => Ok(vec![]),
        Value::String(s) => Ok(vec![s.clone()]),
        Value::Array(a) if a.iter().all(Value::is_string) => Ok(a.iter().filter_map(|x| x.as_str().map(str::to_string)).collect()),
        other => bail!("{key} must be a list of names like [\"A\"], not {other}"),
    }
}

/// The same, for where at least one is needed.
pub fn some_names(v: &Value, key: &str) -> Result<Vec<String>> {
    let n = names(v, key)?;
    if n.is_empty() { bail!("{key} needs at least one button, like [\"A\"]"); }
    Ok(n)
}

/// A number, also one sent as text ("300"); left out: None.
pub fn num(v: &Value, key: &str) -> Result<Option<f64>> {
    let n = match &v[key] {
        Value::Null => return Ok(None),
        Value::Number(n) => n.as_f64(),
        Value::String(s) => s.trim().parse::<f64>().ok(),
        _ => None,
    };
    match n.filter(|n| n.is_finite()) {
        Some(n) => Ok(Some(n)),
        None => bail!("{key} must be a number, not {}", v[key]),
    }
}

/// A whole number of 0 or more (milliseconds, counts).
pub fn whole(v: &Value, key: &str) -> Result<Option<u64>> {
    match num(v, key)? {
        Some(n) if n < 0.0 => bail!("{key} can't be negative"),
        n => Ok(n.map(|n| n.round() as u64)),
    }
}

/// A whole number of either sign, 0 when left out (mouse movement).
pub fn signed(v: &Value, key: &str) -> Result<i32> {
    Ok(num(v, key)?.unwrap_or(0.0).round() as i32)
}

/// A bit mask of mouse buttons; left out: None.
pub fn bits(v: &Value, key: &str) -> Result<Option<u8>> {
    match whole(v, key)? {
        Some(n) if n > 31 => bail!("{key} is 1 left, 2 right, 4 middle, or their sum"),
        n => Ok(n.map(|n| n as u8)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn wrong_kinds_are_errors_and_plain_text_is_understood() {
        let v = json!({"one": "A", "list": ["A", "B"], "bad": ["A", 1], "obj": {}, "ms": "300", "f": 100.0, "neg": -1, "word": "soon", "nan": "NaN"});
        assert_eq!(names(&v, "one").unwrap(), ["A"]);
        assert_eq!(names(&v, "list").unwrap(), ["A", "B"]);
        assert!(names(&v, "none").unwrap().is_empty() && some_names(&v, "none").is_err());
        assert!(names(&v, "bad").is_err() && names(&v, "obj").is_err());
        assert_eq!(whole(&v, "ms").unwrap(), Some(300));
        assert_eq!(whole(&v, "f").unwrap(), Some(100));
        assert_eq!(whole(&v, "none").unwrap(), None);
        assert!(whole(&v, "neg").is_err() && num(&v, "word").is_err() && num(&v, "nan").is_err() && num(&v, "list").is_err());
        assert_eq!(signed(&v, "neg").unwrap(), -1);
    }
}
