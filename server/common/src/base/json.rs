//! Safe accessors for JSON coming from outside (claude's stream, WebSocket clients), and `JSON.parse` / `JSON.stringify`.

use std::io;
use std::sync::LazyLock;

use serde::Serialize;
pub use serde_json::Value;
use serde_json::ser::{CompactFormatter, Formatter, PrettyFormatter, Serializer};

use super::text;

pub type Json = serde_json::Map<String, Value>;

/// The object `value` is, else an empty one.
pub fn as_json(value: &Value) -> &Json {
    static EMPTY: LazyLock<Json> = LazyLock::new(Json::new);
    value.as_object().unwrap_or(&EMPTY)
}

/// `if (value)` of JavaScript.
pub fn truthy(value: &Value) -> bool {
    match value {
        Value::Null => false,
        Value::Bool(value) => *value,
        Value::Number(number) => number.as_f64() != Some(0.0),
        Value::String(text) => !text.is_empty(),
        Value::Array(_) | Value::Object(_) => true,
    }
}

/// The array `value` is, else an empty one.
pub fn as_array(value: &Value) -> &[Value] {
    value.as_array().map_or(&[], Vec::as_slice)
}

pub fn as_string<'a>(value: &'a Value, fallback: &'a str) -> &'a str {
    value.as_str().unwrap_or(fallback)
}

/// A boolean, or the word for one.
pub fn as_boolean(value: &Value) -> Option<bool> {
    value.as_bool().or_else(|| match text::trim(value.as_str()?).to_lowercase().as_str() {
        "true" => Some(true),
        "false" => Some(false),
        _ => None,
    })
}

pub fn as_number(value: &Value, fallback: f64) -> f64 {
    value.as_f64().unwrap_or(fallback)
}

/// `JSON.parse`, None where it throws. A lone half of an emoji (`\ud83d`, which JSON.stringify writes for a text cut inside
/// one) is read as U+FFFD: serde_json refuses it, and a saved file holding one would be set aside as unreadable.
// ponytail: serde_json also stops at 128 levels of nesting and at numbers past f64, which no file of Snowkite holds
pub fn parse(text: &str) -> Option<Value> {
    serde_json::from_str(text).ok().or_else(|| serde_json::from_str(&without_lone_surrogates(text)).ok())
}

fn without_lone_surrogates(text: &str) -> String {
    let unit = |at: usize| text.get(at..at + 6).and_then(|escape| escape.strip_prefix("\\u")).and_then(|hex| u16::from_str_radix(hex, 16).ok());
    let mut out = String::with_capacity(text.len());
    let mut rest = 0;
    while let Some(found) = text[rest..].find('\\') {
        let at = rest + found;
        out.push_str(&text[rest..at]);
        rest = match unit(at) {
            Some(0xD800..=0xDBFF) if matches!(unit(at + 6), Some(0xDC00..=0xDFFF)) => {
                out.push_str(&text[at..at + 12]);
                at + 12
            }
            Some(0xD800..=0xDFFF) => {
                out.push_str("\\ufffd");
                at + 6
            }
            // another escape: kept, with the character it escapes so that `\\ud83d` stays a written backslash
            _ => {
                let end = at + 1 + text[at + 1..].chars().next().map_or(0, char::len_utf8);
                out.push_str(&text[at..end]);
                end
            }
        };
    }
    out.push_str(&text[rest..]);
    out
}

/// `JSON.stringify(value)`: a number is written as JavaScript writes it (1.0 is `1`).
pub fn stringify(value: &impl Serialize) -> String {
    write(value, CompactFormatter)
}

/// `JSON.stringify(value, null, 2)`.
pub fn stringify_pretty(value: &impl Serialize) -> String {
    write(value, PrettyFormatter::new())
}

fn write(value: &impl Serialize, layout: impl Formatter) -> String {
    let mut out = Vec::new();
    value.serialize(&mut Serializer::with_formatter(&mut out, JsNumbers(layout))).expect("a value of Snowkite is writable as JSON");
    String::from_utf8(out).expect("serde_json writes UTF-8")
}

/// A layout of serde_json, with JavaScript's numbers.
struct JsNumbers<F>(F);

macro_rules! as_the_layout_does {
    ($($method:ident($($argument:ident: $type:ty),*);)*) => {$(
        fn $method<W: ?Sized + io::Write>(&mut self, writer: &mut W $(, $argument: $type)*) -> io::Result<()> {
            self.0.$method(writer $(, $argument)*)
        }
    )*};
}

impl<F: Formatter> Formatter for JsNumbers<F> {
    fn write_f64<W: ?Sized + io::Write>(&mut self, writer: &mut W, value: f64) -> io::Result<()> {
        writer.write_all(text::number(value).as_bytes())
    }

    as_the_layout_does! {
        begin_array(); end_array(); begin_array_value(first: bool); end_array_value();
        begin_object(); end_object(); begin_object_key(first: bool); begin_object_value(); end_object_value();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn reads_only_the_type_asked() {
        let object = json!({ "a": 1 });
        assert_eq!(as_json(&object).len(), 1);
        assert!(as_json(&json!([1])).is_empty() && as_json(&json!(null)).is_empty() && as_json(&json!("x")).is_empty());
        assert_eq!(as_array(&json!([1, 2])).len(), 2);
        assert!(as_array(&object).is_empty());
        assert_eq!((as_string(&json!("x"), "y"), as_string(&json!(1), "y")), ("x", "y"));
        assert_eq!((as_number(&json!(2.5), 7.0), as_number(&json!("2"), 7.0), as_number(&json!(null), 7.0)), (2.5, 7.0, 7.0));
    }

    #[test]
    fn takes_a_boolean_or_its_word() {
        for (value, said) in [
            (json!(true), Some(true)),
            (json!(false), Some(false)),
            (json!(" TRUE\u{feff}"), Some(true)),
            (json!("False"), Some(false)),
            (json!("yes"), None),
            (json!(1), None),
            (json!(null), None),
        ] {
            assert_eq!(as_boolean(&value), said, "{value}");
        }
    }

    #[test]
    fn reads_half_an_emoji_that_javascript_wrote() {
        // JSON.stringify writes a text cut inside an emoji as \ud83d: a saved file may hold one
        let read = parse(r#"{"a":"x\ud83d","b":"\udc00y","c":"\ud83d\ude00","d":"\\ud83d","e\udfff":1}"#).unwrap();
        assert_eq!(read, json!({ "a": "x\u{fffd}", "b": "\u{fffd}y", "c": "😀", "d": "\\ud83d", "e\u{fffd}": 1 }));
    }

    #[test]
    fn refuses_what_json_parse_refuses() {
        for text in ["", "{", "{\"a\":1,}", "\u{feff}{}", "undefined", "\\ud800", "{} {}"] {
            assert_eq!(parse(text), None, "{text:?}");
        }
        assert_eq!(parse(" null "), Some(Value::Null));
    }

    #[test]
    fn writes_a_whole_number_without_a_point() {
        #[derive(Serialize)]
        struct Saved {
            a: f64,
            b: f64,
            c: f64,
            d: (f64, f64, [u8; 0]),
            e: Json,
            f: &'static str,
            g: f64,
        }
        let saved = Saved { a: 1.0, b: 1.5, c: -0.0, d: (1e21, 1e-7, []), e: Json::new(), f: "é\u{2028}\u{1}\n\"\\/", g: f64::NAN };
        // node's own output for the same object
        assert_eq!(stringify(&saved), "{\"a\":1,\"b\":1.5,\"c\":0,\"d\":[1e+21,1e-7,[]],\"e\":{},\"f\":\"é\u{2028}\\u0001\\n\\\"\\\\/\",\"g\":null}");
        assert_eq!(
            stringify_pretty(&saved),
            "{\n  \"a\": 1,\n  \"b\": 1.5,\n  \"c\": 0,\n  \"d\": [\n    1e+21,\n    1e-7,\n    []\n  ],\n  \"e\": {},\n  \"f\": \"é\u{2028}\\u0001\\n\\\"\\\\/\",\n  \"g\": null\n}"
        );
    }

    #[test]
    fn keeps_the_keys_where_they_were_and_the_numbers_as_written() {
        let text = r#"{"z":1,"a":{"unknown":0.1,"big":9007199254740991},"m":[-3]}"#;
        assert_eq!(stringify(&parse(text).unwrap()), text);
    }
}
