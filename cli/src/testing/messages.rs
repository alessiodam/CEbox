use mlua::Value;

use crate::script::calculator::Calculator;

const MAX_DEPTH: usize = 4;
const MAX_ITEMS: usize = 8;
const MAX_TEXT: usize = 200;

pub fn shorten(text: &str) -> String {
    if text.chars().count() <= MAX_TEXT {
        return text.to_string();
    }
    let kept: String = text.chars().take(MAX_TEXT).collect();
    format!("{kept}...")
}

pub fn describe(value: &Value) -> String {
    describe_at(value, 0)
}

fn describe_at(value: &Value, depth: usize) -> String {
    match value {
        Value::Nil => "nil".to_string(),
        Value::Boolean(flag) => flag.to_string(),
        Value::Integer(number) => number.to_string(),
        Value::Number(number) => format!("{number:?}"),
        Value::String(text) => format!("{:?}", shorten(&text.to_string_lossy())),
        Value::Table(table) if depth < MAX_DEPTH => {
            let mut parts = Vec::new();
            let length = table.raw_len();
            for (index, item) in table.clone().sequence_values::<Value>().enumerate() {
                if index == MAX_ITEMS {
                    parts.push("...".to_string());
                    break;
                }
                parts.push(
                    item.map(|item| describe_at(&item, depth + 1))
                        .unwrap_or_default(),
                );
            }
            for pair in table.clone().pairs::<Value, Value>() {
                let Ok((key, item)) = pair else {
                    continue;
                };
                if matches!(key, Value::Integer(index) if index >= 1 && index as usize <= length) {
                    continue;
                }
                if parts.len() > MAX_ITEMS {
                    parts.push("...".to_string());
                    break;
                }
                let key = match &key {
                    Value::String(text) => text.to_string_lossy(),
                    other => format!("[{}]", describe_at(other, depth + 1)),
                };
                parts.push(format!("{key} = {}", describe_at(&item, depth + 1)));
            }
            format!("{{{}}}", parts.join(", "))
        }
        Value::Table(_) => "{...}".to_string(),
        Value::UserData(data) if data.is::<Calculator>() => "calculator".to_string(),
        other => other.type_name().to_string(),
    }
}

fn path_of(path: &str, key: &Value) -> String {
    match key {
        Value::String(text) if path.is_empty() => text.to_string_lossy(),
        Value::String(text) => format!("{path}.{}", text.to_string_lossy()),
        other => format!("{path}[{}]", describe(other)),
    }
}

pub fn difference(expected: &Value, actual: &Value, path: &str, depth: usize) -> Option<String> {
    let at = if path.is_empty() {
        String::new()
    } else {
        format!("at {path}: ")
    };
    match (expected, actual) {
        (Value::Table(expected_table), Value::Table(actual_table)) if depth < MAX_DEPTH * 4 => {
            for (key, item) in expected_table.clone().pairs::<Value, Value>().flatten() {
                let other: Value = actual_table.raw_get(&key).unwrap_or(Value::Nil);
                if let Some(found) = difference(&item, &other, &path_of(path, &key), depth + 1) {
                    return Some(found);
                }
            }
            for (key, item) in actual_table.clone().pairs::<Value, Value>().flatten() {
                if expected_table
                    .raw_get::<Value>(&key)
                    .unwrap_or(Value::Nil)
                    .is_nil()
                {
                    return Some(format!(
                        "at {}: expected nil but got {}",
                        path_of(path, &key),
                        describe(&item)
                    ));
                }
            }
            None
        }
        _ if expected == actual => None,
        _ => Some(format!(
            "{at}expected {} but got {}",
            describe(expected),
            describe(actual)
        )),
    }
}

pub fn number(value: &Value) -> Option<f64> {
    match value {
        Value::Integer(number) => Some(*number as f64),
        Value::Number(number) => Some(*number),
        _ => None,
    }
}

pub fn near_message(expected: f64, actual: f64, epsilon: f64) -> Option<String> {
    let distance = (expected - actual).abs();
    if distance <= epsilon {
        None
    } else {
        Some(format!(
            "expected {actual:?} to be within {epsilon:?} of {expected:?} (difference {distance:?})"
        ))
    }
}

#[cfg(test)]
mod tests {
    use mlua::Lua;

    use super::*;

    #[test]
    fn values_are_described_precisely() {
        let lua = Lua::new();
        let value: Value = lua
            .load("return {1, 'two', x = {y = true}}")
            .eval()
            .unwrap();
        assert_eq!(describe(&value), "{1, \"two\", x = {y = true}}");
        assert_eq!(describe(&Value::Number(0.5)), "0.5");
        assert_eq!(describe(&Value::Integer(4)), "4");
        assert_eq!(describe(&Value::Nil), "nil");
    }
}
