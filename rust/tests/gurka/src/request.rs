//! A minimal rapidjson-like document for `build_valhalla_request`: objects keep insertion order
//! and allow duplicate keys (`AddMember` never checks), and JSON pointers create missing values
//! exactly like `rapidjson::Pointer::Set`.

use json::Writer;

#[derive(Debug, Clone, PartialEq)]
pub enum Doc {
    Null,
    Bool(bool),
    Double(f64),
    Str(String),
    Array(Vec<Doc>),
    Object(Vec<(String, Doc)>),
}

/// A parsed pointer token: its name and, when it is all digits, its array index.
struct Token {
    name: String,
    index: Option<usize>,
}

/// `GenericPointer::Parse`: `/`-separated tokens with `~0` / `~1` escapes. Invalid pointers parse
/// to `None`, as rapidjson's `IsValid()` would be false.
fn parse_pointer(source: &str) -> Option<Vec<Token>> {
    if source.is_empty() {
        return Some(Vec::new());
    }
    let rest = source.strip_prefix('/')?;
    let mut tokens = Vec::new();
    for raw in rest.split('/') {
        let mut name = String::with_capacity(raw.len());
        let mut chars = raw.chars();
        while let Some(c) = chars.next() {
            if c == '~' {
                match chars.next() {
                    Some('0') => name.push('~'),
                    Some('1') => name.push('/'),
                    _ => return None,
                }
            } else {
                name.push(c);
            }
        }
        let is_number = !name.is_empty()
            && name.bytes().all(|b| b.is_ascii_digit())
            && !(name.len() > 1 && name.starts_with('0'));
        let index = if is_number {
            name.parse::<usize>().ok()
        } else {
            None
        };
        tokens.push(Token { name, index });
    }
    Some(tokens)
}

impl Doc {
    /// `AddMember(name, value)` on an object.
    pub fn add_member(&mut self, name: &str, value: Doc) {
        if let Doc::Object(m) = self {
            m.push((name.to_owned(), value));
        }
    }

    /// `Pointer(p).Get(doc)`.
    #[must_use]
    pub fn pointer_get(&self, pointer: &str) -> Option<&Doc> {
        let tokens = parse_pointer(pointer)?;
        let mut v = self;
        for t in &tokens {
            v = match v {
                Doc::Object(m) => &m.iter().find(|(k, _)| *k == t.name)?.1,
                Doc::Array(a) => a.get(t.index?)?,
                _ => return None,
            };
        }
        Some(v)
    }

    /// `Pointer(p).Set(doc, value)`: `Create` then assign.
    pub fn pointer_set(&mut self, pointer: &str, value: Doc) {
        let Some(tokens) = parse_pointer(pointer) else {
            return;
        };
        let mut v = self;
        for t in &tokens {
            if matches!(v, Doc::Array(_)) && t.name == "-" {
                let Doc::Array(a) = v else { unreachable!() };
                a.push(Doc::Null);
                v = a.last_mut().expect("just pushed");
                continue;
            }
            if t.index.is_none() {
                if !matches!(v, Doc::Object(_)) {
                    *v = Doc::Object(Vec::new());
                }
            } else if !matches!(v, Doc::Array(_) | Doc::Object(_)) {
                *v = Doc::Array(Vec::new());
            }
            v = match v {
                Doc::Array(a) => {
                    let i = t.index.expect("arrays are only kept for index tokens");
                    while i >= a.len() {
                        a.push(Doc::Null);
                    }
                    &mut a[i]
                }
                Doc::Object(m) => {
                    let pos = if let Some(p) = m.iter().position(|(k, _)| *k == t.name) {
                        p
                    } else {
                        m.push((t.name.clone(), Doc::Null));
                        m.len() - 1
                    };
                    &mut m[pos].1
                }
                _ => unreachable!("made an object or array above"),
            };
        }
        *v = value;
    }

    fn write(&self, w: &mut Writer) {
        match self {
            Doc::Null => {
                w.null();
            }
            Doc::Bool(b) => {
                w.bool(*b);
            }
            Doc::Double(d) => {
                w.double(*d);
            }
            Doc::Str(s) => {
                w.string(s);
            }
            Doc::Array(a) => {
                w.start_array();
                for v in a {
                    v.write(w);
                }
                w.end_array();
            }
            Doc::Object(m) => {
                w.start_object();
                for (k, v) in m {
                    w.key(k);
                    v.write(w);
                }
                w.end_object();
            }
        }
    }

    /// Compact serialization with rapidjson's `Writer`.
    #[must_use]
    pub fn to_json(&self) -> String {
        let mut w = Writer::new();
        self.write(&mut w);
        w.into_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pointer_set_creates_like_rapidjson() {
        let mut d = Doc::Object(Vec::new());
        d.pointer_set("/a/b", Doc::Str("x".into()));
        d.pointer_set("/arr/2", Doc::Str("y".into()));
        d.pointer_set("/a/b", Doc::Str("z".into()));
        d.pointer_set("/a~1b/c~0", Doc::Str("w".into()));
        assert_eq!(
            d.to_json(),
            r#"{"a":{"b":"z"},"arr":[null,null,"y"],"a/b":{"c~":"w"}}"#
        );
        d.pointer_set("/list", Doc::Array(Vec::new()));
        d.pointer_set("/list/-", Doc::Str("1".into()));
        d.pointer_set("/list/-", Doc::Str("2".into()));
        assert_eq!(d.pointer_get("/list/1"), Some(&Doc::Str("2".into())));
        assert!(d.pointer_get("/nope").is_none());
    }
}
