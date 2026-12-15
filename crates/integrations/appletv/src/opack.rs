//! OPACK, Apple's compact serialisation: every Companion message is one OPACK dictionary. The tags follow pyatv's
//! `support/opack.py`.
//!
//! Packing never emits back-references: they are an optional compression, and leaving them out means our idea of
//! the reference table never has to match the TV's. Unpacking resolves them, since the TV does use them.

use crate::error::{Error, Result};

const MAX_DEPTH: usize = 32;
const SMALL_INT_LIMIT: u64 = 0x28;
const INLINE_LEN: usize = 0x20;
const INLINE_COUNT: usize = 0xF;
const TERMINATOR: u8 = 0x03;

#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    Null,
    Bool(bool),
    Int(u64),
    Float(f64),
    Str(String),
    Data(Vec<u8>),
    Array(Vec<Value>),
    Dict(Vec<(Value, Value)>),
}

impl Value {
    pub fn dict<K: Into<Value>, const N: usize>(pairs: [(K, Value); N]) -> Self {
        Value::Dict(pairs.into_iter().map(|(k, v)| (k.into(), v)).collect())
    }

    pub fn get(&self, key: &str) -> Option<&Value> {
        match self {
            Value::Dict(pairs) => pairs.iter().find(|(k, _)| k.as_str() == Some(key)).map(|(_, v)| v),
            _ => None,
        }
    }

    pub fn as_str(&self) -> Option<&str> {
        match self {
            Value::Str(s) => Some(s),
            _ => None,
        }
    }

    pub fn as_u64(&self) -> Option<u64> {
        match self {
            Value::Int(n) => Some(*n),
            _ => None,
        }
    }

    pub fn as_data(&self) -> Option<&[u8]> {
        match self {
            Value::Data(d) => Some(d),
            _ => None,
        }
    }

    pub fn entries(&self) -> &[(Value, Value)] {
        match self {
            Value::Dict(pairs) => pairs,
            _ => &[],
        }
    }
}

impl From<&str> for Value {
    fn from(s: &str) -> Self {
        Value::Str(s.into())
    }
}

impl From<String> for Value {
    fn from(s: String) -> Self {
        Value::Str(s)
    }
}

impl From<u64> for Value {
    fn from(n: u64) -> Self {
        Value::Int(n)
    }
}

impl From<Vec<u8>> for Value {
    fn from(d: Vec<u8>) -> Self {
        Value::Data(d)
    }
}

pub fn pack(value: &Value) -> Vec<u8> {
    let mut out = Vec::new();
    pack_into(value, &mut out);
    out
}

fn pack_into(value: &Value, out: &mut Vec<u8>) {
    match value {
        Value::Null => out.push(0x04),
        Value::Bool(true) => out.push(0x01),
        Value::Bool(false) => out.push(0x02),
        Value::Int(n) => match *n {
            n if n < SMALL_INT_LIMIT => out.push(n as u8 + 8),
            n if n <= 0xFF => sized(out, 0x30, &n.to_le_bytes()[..1]),
            n if n <= 0xFFFF => sized(out, 0x31, &n.to_le_bytes()[..2]),
            n if n <= 0xFFFF_FFFF => sized(out, 0x32, &n.to_le_bytes()[..4]),
            n => sized(out, 0x33, &n.to_le_bytes()),
        },
        Value::Float(f) => sized(out, 0x36, &f.to_le_bytes()),
        Value::Str(s) => {
            let len = s.len();
            match len {
                0..=INLINE_LEN => out.push(0x40 + len as u8),
                0x21..=0xFF => sized(out, 0x61, &len.to_le_bytes()[..1]),
                0x100..=0xFFFF => sized(out, 0x62, &len.to_le_bytes()[..2]),
                0x1_0000..=0xFF_FFFF => sized(out, 0x63, &len.to_le_bytes()[..3]),
                _ => sized(out, 0x64, &len.to_le_bytes()[..4]),
            }
            out.extend_from_slice(s.as_bytes());
        }
        Value::Data(d) => {
            let len = d.len();
            match len {
                0..=INLINE_LEN => out.push(0x70 + len as u8),
                0x21..=0xFF => sized(out, 0x91, &len.to_le_bytes()[..1]),
                0x100..=0xFFFF => sized(out, 0x92, &len.to_le_bytes()[..2]),
                _ => sized(out, 0x93, &len.to_le_bytes()[..4]),
            }
            out.extend_from_slice(d);
        }
        Value::Array(items) => {
            out.push(0xD0 + items.len().min(INLINE_COUNT) as u8);
            items.iter().for_each(|item| pack_into(item, out));
            if items.len() >= INLINE_COUNT {
                out.push(TERMINATOR);
            }
        }
        Value::Dict(pairs) => {
            out.push(0xE0 + pairs.len().min(INLINE_COUNT) as u8);
            for (k, v) in pairs {
                pack_into(k, out);
                pack_into(v, out);
            }
            if pairs.len() >= INLINE_COUNT {
                out.push(TERMINATOR);
            }
        }
    }
}

fn sized(out: &mut Vec<u8>, tag: u8, bytes: &[u8]) {
    out.push(tag);
    out.extend_from_slice(bytes);
}

pub fn unpack(data: &[u8]) -> Result<Value> {
    let mut reader = Reader { data, seen: Vec::new() };
    reader.value(0)
}

struct Reader<'a> {
    data: &'a [u8],
    /// What a back-reference points into: every scalar wider than one byte, once each, in the order it arrived.
    seen: Vec<Value>,
}

impl Reader<'_> {
    fn take(&mut self, n: usize) -> Result<&[u8]> {
        if self.data.len() < n {
            return Err(Error::Malformed("OPACK ends early"));
        }
        let (head, rest) = self.data.split_at(n);
        self.data = rest;
        Ok(head)
    }

    fn uint(&mut self, bytes: usize) -> Result<u64> {
        let mut le = [0u8; 8];
        le[..bytes].copy_from_slice(self.take(bytes)?);
        Ok(u64::from_le_bytes(le))
    }

    fn len(&mut self, bytes: usize) -> Result<usize> {
        usize::try_from(self.uint(bytes)?).map_err(|_| Error::Malformed("OPACK length"))
    }

    fn string(&mut self, len: usize) -> Result<Value> {
        String::from_utf8(self.take(len)?.to_vec()).map(Value::Str).map_err(|_| Error::Malformed("OPACK string is not UTF-8"))
    }

    fn data(&mut self, len: usize) -> Result<Value> {
        Ok(Value::Data(self.take(len)?.to_vec()))
    }

    fn pointer(&self, index: usize) -> Result<Value> {
        self.seen.get(index).cloned().ok_or(Error::Malformed("OPACK reference to nothing"))
    }

    fn remember(&mut self, value: Value) -> Value {
        if !self.seen.contains(&value) {
            self.seen.push(value.clone());
        }
        value
    }

    fn at_terminator(&mut self) -> Result<bool> {
        match self.data.first() {
            Some(&TERMINATOR) => {
                self.data = &self.data[1..];
                Ok(true)
            }
            Some(_) => Ok(false),
            None => Err(Error::Malformed("OPACK ends early")),
        }
    }

    fn items<T>(&mut self, count: usize, depth: usize, mut one: impl FnMut(&mut Self, usize) -> Result<T>) -> Result<Vec<T>> {
        let mut out = Vec::new();
        if count == INLINE_COUNT {
            while !self.at_terminator()? {
                out.push(one(self, depth)?);
            }
        } else {
            for _ in 0..count {
                out.push(one(self, depth)?);
            }
        }
        Ok(out)
    }

    fn value(&mut self, depth: usize) -> Result<Value> {
        if depth > MAX_DEPTH {
            return Err(Error::Malformed("OPACK nested too deep"));
        }
        let tag = self.take(1)?[0];
        Ok(match tag {
            0x01 => Value::Bool(true),
            0x02 => Value::Bool(false),
            0x04 => Value::Null,
            0x05 => {
                let uuid = self.data(16)?;
                self.remember(uuid)
            }
            0x06 => {
                let time = Value::Int(self.uint(8)?);
                self.remember(time)
            }
            0x08..=0x2F => Value::Int(u64::from(tag - 8)),
            0x30..=0x33 => {
                let n = Value::Int(self.uint(1 << (tag & 0xF))?);
                self.remember(n)
            }
            0x35 => {
                let f = Value::Float(f64::from(f32::from_le_bytes(self.take(4)?.try_into().unwrap())));
                self.remember(f)
            }
            0x36 => {
                let f = Value::Float(f64::from_le_bytes(self.take(8)?.try_into().unwrap()));
                self.remember(f)
            }
            0x40..=0x60 => {
                let s = self.string(usize::from(tag - 0x40))?;
                self.remember(s)
            }
            0x61..=0x64 => {
                let len = self.len(usize::from(tag & 0xF))?;
                let s = self.string(len)?;
                self.remember(s)
            }
            0x70..=0x90 => {
                let d = self.data(usize::from(tag - 0x70))?;
                self.remember(d)
            }
            0x91..=0x94 => {
                let len = self.len(1 << ((tag & 0xF) - 1))?;
                let d = self.data(len)?;
                self.remember(d)
            }
            0xA0..=0xC0 => self.pointer(usize::from(tag - 0xA0))?,
            0xC1..=0xC4 => {
                let index = self.len(usize::from(tag - 0xC0))?;
                self.pointer(index)?
            }
            0xD0..=0xDF => Value::Array(self.items(usize::from(tag & 0xF), depth, |r, d| r.value(d + 1))?),
            0xE0..=0xEF => Value::Dict(self.items(usize::from(tag & 0xF), depth, |r, d| Ok((r.value(d + 1)?, r.value(d + 1)?)))?),
            _ => return Err(Error::Malformed("unknown OPACK tag")),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(text: &str) -> Value {
        Value::from(text)
    }

    /// The byte strings are the expectations of pyatv's `tests/support/test_opack.py`.
    #[test]
    fn scalars_pack_as_pyatv_packs_them() {
        assert_eq!(pack(&Value::Bool(true)), [0x01]);
        assert_eq!(pack(&Value::Bool(false)), [0x02]);
        assert_eq!(pack(&Value::Null), [0x04]);
        assert_eq!(pack(&Value::Int(0)), [0x08]);
        assert_eq!(pack(&Value::Int(0x27)), [0x2F]);
        assert_eq!(pack(&Value::Int(0x28)), [0x30, 0x28]);
        assert_eq!(pack(&Value::Int(0x1FF)), [0x31, 0xFF, 0x01]);
        assert_eq!(pack(&Value::Int(0x1FF_FFFF)), [0x32, 0xFF, 0xFF, 0xFF, 0x01]);
        assert_eq!(pack(&Value::Int(0x1FF_FFFF_FFFF_FFFF)), [0x33, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0x01]);
        assert_eq!(pack(&Value::Float(1.0)), [0x36, 0, 0, 0, 0, 0, 0, 0xF0, 0x3F]);
        assert_eq!(pack(&s("abc")), [0x43, 0x61, 0x62, 0x63]);
        assert_eq!(pack(&s(&"a".repeat(0x20)))[0], 0x60);
        assert_eq!(pack(&s(&"a".repeat(33)))[..2], [0x61, 0x21]);
        assert_eq!(pack(&s(&"a".repeat(256)))[..3], [0x62, 0x00, 0x01]);
        assert_eq!(pack(&Value::Data(vec![0x12, 0x34, 0x56])), [0x73, 0x12, 0x34, 0x56]);
        assert_eq!(pack(&Value::Data(vec![0; 33]))[..2], [0x91, 0x21]);
        assert_eq!(pack(&Value::Data(vec![0; 256]))[..3], [0x92, 0x00, 0x01]);
    }

    #[test]
    fn containers_pack_with_a_count_or_a_terminator() {
        assert_eq!(pack(&Value::Array(vec![])), [0xD0]);
        assert_eq!(pack(&Value::Array(vec![Value::Int(1), s("test"), Value::Bool(false)])), [0xD3, 0x09, 0x44, 0x74, 0x65, 0x73, 0x74, 0x02]);
        assert_eq!(pack(&Value::dict([("a", Value::Int(12)), ("b", Value::Null)])), [0xE2, 0x41, 0x61, 0x14, 0x41, 0x62, 0x04]);
        let long = pack(&Value::Array(vec![Value::Int(1); 15]));
        assert_eq!((long[0], long.len(), long[16]), (0xDF, 17, TERMINATOR));
    }

    #[test]
    fn what_is_packed_unpacks_to_itself() {
        let message = Value::dict([
            ("_i", s("_hidC")),
            ("_t", Value::Int(2)),
            ("_c", Value::dict([("_hBtS", Value::Int(1)), ("_hidC", Value::Int(6))])),
            ("_x", Value::Int(0x1234_5678_9ABC)),
            ("list", Value::Array((0..20).map(Value::Int).collect())),
            ("data", Value::Data(vec![7; 300])),
            ("f", Value::Float(0.5)),
        ]);
        assert_eq!(unpack(&pack(&message)).unwrap(), message);
    }

    #[test]
    fn back_references_resolve_to_what_was_seen() {
        // pyatv packs {"a": "abc", "b": "abc"} with the repeated string as a pointer.
        assert_eq!(unpack(&[0xE2, 0x41, 0x61, 0x43, 0x61, 0x62, 0x63, 0x41, 0x62, 0xA1]).unwrap(), Value::dict([("a", s("abc")), ("b", s("abc"))]));
        let wide = [0xE2, 0x41, 0x61, 0x43, 0x61, 0x62, 0x63, 0x41, 0x62, 0xC1, 0x01];
        assert_eq!(unpack(&wide).unwrap().get("b"), Some(&s("abc")));
        assert!(unpack(&[0xA5]).is_err());
    }

    #[test]
    fn broken_input_is_an_error_not_a_panic() {
        for bad in [&[][..], &[0x43, 0x61], &[0xE1, 0x41], &[0xDF, 0x08], &[0x91], &[0xFF], &[0x42, 0xFF, 0xFE]] {
            assert!(unpack(bad).is_err(), "{bad:02X?}");
        }
        assert!(unpack(&[0xD1; 64]).is_err(), "nesting has a limit");
    }
}
