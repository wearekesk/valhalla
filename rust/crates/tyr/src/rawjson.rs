//! Parse a JSON text and write it back through the rapidjson writer, like the C++ serializers
//! that `Parse` a stored string into a `Document` and embed it (member order kept, numbers
//! re-printed: integers as integers, the rest through `Double`).

use json::Writer;

struct Parser<'a> {
    s: &'a [u8],
    i: usize,
}

impl Parser<'_> {
    fn ws(&mut self) {
        while self.i < self.s.len() && matches!(self.s[self.i], b' ' | b'\t' | b'\n' | b'\r') {
            self.i += 1;
        }
    }

    fn peek(&self) -> Option<u8> {
        self.s.get(self.i).copied()
    }

    fn value(&mut self, w: &mut Writer) -> Option<()> {
        self.ws();
        match self.peek()? {
            b'{' => {
                self.i += 1;
                w.start_object();
                self.ws();
                if self.peek()? == b'}' {
                    self.i += 1;
                    w.end_object();
                    return Some(());
                }
                loop {
                    self.ws();
                    let key = self.string()?;
                    w.string(&key);
                    self.ws();
                    if self.peek()? != b':' {
                        return None;
                    }
                    self.i += 1;
                    self.value(w)?;
                    self.ws();
                    match self.peek()? {
                        b',' => self.i += 1,
                        b'}' => {
                            self.i += 1;
                            w.end_object();
                            return Some(());
                        }
                        _ => return None,
                    }
                }
            }
            b'[' => {
                self.i += 1;
                w.start_array();
                self.ws();
                if self.peek()? == b']' {
                    self.i += 1;
                    w.end_array();
                    return Some(());
                }
                loop {
                    self.value(w)?;
                    self.ws();
                    match self.peek()? {
                        b',' => self.i += 1,
                        b']' => {
                            self.i += 1;
                            w.end_array();
                            return Some(());
                        }
                        _ => return None,
                    }
                }
            }
            b'"' => {
                let s = self.string()?;
                w.string(&s);
                Some(())
            }
            b't' => self.literal(b"true").map(|()| {
                w.bool(true);
            }),
            b'f' => self.literal(b"false").map(|()| {
                w.bool(false);
            }),
            b'n' => self.literal(b"null").map(|()| {
                w.null();
            }),
            _ => self.number(w),
        }
    }

    fn literal(&mut self, lit: &[u8]) -> Option<()> {
        if self.s[self.i..].starts_with(lit) {
            self.i += lit.len();
            Some(())
        } else {
            None
        }
    }

    fn number(&mut self, w: &mut Writer) -> Option<()> {
        let start = self.i;
        let mut is_float = false;
        while let Some(c) = self.peek() {
            match c {
                b'0'..=b'9' | b'-' | b'+' => {}
                b'.' | b'e' | b'E' => is_float = true,
                _ => break,
            }
            self.i += 1;
        }
        let text = std::str::from_utf8(&self.s[start..self.i]).ok()?;
        if !is_float {
            if let Ok(v) = text.parse::<i64>() {
                w.int64(v);
                return Some(());
            }
            if let Ok(v) = text.parse::<u64>() {
                w.uint64(v);
                return Some(());
            }
        }
        w.double(text.parse::<f64>().ok()?);
        Some(())
    }

    fn string(&mut self) -> Option<String> {
        if self.peek()? != b'"' {
            return None;
        }
        self.i += 1;
        let mut out: Vec<u8> = Vec::new();
        loop {
            let c = self.peek()?;
            self.i += 1;
            match c {
                b'"' => return String::from_utf8(out).ok(),
                b'\\' => {
                    let e = self.peek()?;
                    self.i += 1;
                    match e {
                        b'"' => out.push(b'"'),
                        b'\\' => out.push(b'\\'),
                        b'/' => out.push(b'/'),
                        b'b' => out.push(8),
                        b'f' => out.push(12),
                        b'n' => out.push(b'\n'),
                        b'r' => out.push(b'\r'),
                        b't' => out.push(b'\t'),
                        b'u' => {
                            let mut cp = self.hex4()?;
                            if (0xD800..0xDC00).contains(&cp) {
                                if !self.s[self.i..].starts_with(b"\\u") {
                                    return None;
                                }
                                self.i += 2;
                                let lo = self.hex4()?;
                                cp = 0x10000 + ((cp - 0xD800) << 10) + (lo - 0xDC00);
                            }
                            let ch = char::from_u32(cp)?;
                            let mut buf = [0u8; 4];
                            out.extend_from_slice(ch.encode_utf8(&mut buf).as_bytes());
                        }
                        _ => return None,
                    }
                }
                _ => out.push(c),
            }
        }
    }

    fn hex4(&mut self) -> Option<u32> {
        let text = std::str::from_utf8(self.s.get(self.i..self.i + 4)?).ok()?;
        self.i += 4;
        u32::from_str_radix(text, 16).ok()
    }
}

/// Writes `text` as a JSON value; text that does not parse is written as `null`, like an
/// errored rapidjson `Document`.
pub fn reemit(text: &str, w: &mut Writer) {
    let mut scratch = Writer::new();
    let mut parser = Parser {
        s: text.as_bytes(),
        i: 0,
    };
    let ok = parser.value(&mut scratch).is_some() && {
        parser.ws();
        parser.i == text.len()
    };
    if ok {
        w.raw_value(scratch.as_str());
    } else {
        w.null();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip_keeps_order_and_numbers() {
        let mut w = Writer::new();
        reemit(
            r#" {"type":"Polygon","b":[1, -2, 3.50, 1e2, "a\/b"], "z": {}} "#,
            &mut w,
        );
        assert_eq!(
            w.as_str(),
            r#"{"type":"Polygon","b":[1,-2,3.5,100.0,"a/b"],"z":{}}"#
        );
    }
}
