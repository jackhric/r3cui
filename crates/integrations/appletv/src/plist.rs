//! Binary property lists, read: the form in which the TV sends an archived object inside a Companion message. Only
//! what such an archive holds is understood (no dates as dates, no sets).

use crate::error::{Error, Result};

const MAGIC: &[u8] = b"bplist00";
const TRAILER_LEN: usize = 32;
const MAX_DEPTH: usize = 32;
/// Objects may be shared, so a small file can describe a huge tree: this bounds what one is allowed to unfold to.
const MAX_NODES: usize = 100_000;
const EXTENDED_COUNT: usize = 0xF;

#[derive(Clone, Debug, PartialEq)]
pub enum Plist {
    Null,
    Bool(bool),
    Int(i64),
    Real(f64),
    Data(Vec<u8>),
    Str(String),
    /// A reference to another object of a keyed archive, by its index.
    Uid(u64),
    Array(Vec<Plist>),
    Dict(Vec<(String, Plist)>),
}

impl Plist {
    pub fn get(&self, key: &str) -> Option<&Plist> {
        match self {
            Plist::Dict(pairs) => pairs.iter().find(|(k, _)| k == key).map(|(_, v)| v),
            _ => None,
        }
    }

    pub fn as_str(&self) -> Option<&str> {
        match self {
            Plist::Str(s) => Some(s),
            _ => None,
        }
    }

    pub fn as_data(&self) -> Option<&[u8]> {
        match self {
            Plist::Data(d) => Some(d),
            _ => None,
        }
    }

    pub fn as_array(&self) -> Option<&[Plist]> {
        match self {
            Plist::Array(items) => Some(items),
            _ => None,
        }
    }

    pub fn as_f64(&self) -> Option<f64> {
        match *self {
            Plist::Real(f) => Some(f),
            Plist::Int(i) => Some(i as f64),
            _ => None,
        }
    }

    pub fn as_i64(&self) -> Option<i64> {
        match *self {
            Plist::Int(i) => Some(i),
            _ => None,
        }
    }
}

const BAD: Error = Error::Malformed("property list");

struct Reader<'a> {
    data: &'a [u8],
    offsets: Vec<usize>,
    ref_size: usize,
    nodes: usize,
}

fn uint(bytes: &[u8]) -> Result<u64> {
    if bytes.is_empty() || bytes.len() > 8 {
        return Err(BAD);
    }
    Ok(bytes.iter().fold(0, |n, b| (n << 8) | u64::from(*b)))
}

pub fn decode(data: &[u8]) -> Result<Plist> {
    if !data.starts_with(MAGIC) || data.len() < MAGIC.len() + TRAILER_LEN {
        return Err(BAD);
    }
    let trailer = &data[data.len() - TRAILER_LEN..];
    let (offset_size, ref_size) = (usize::from(trailer[6]), usize::from(trailer[7]));
    let field = |at: usize| uint(&trailer[at..at + 8]).and_then(|n| usize::try_from(n).map_err(|_| BAD));
    let (count, top, table) = (field(8)?, field(16)?, field(24)?);
    if !(1..=8).contains(&offset_size) || !(1..=8).contains(&ref_size) {
        return Err(BAD);
    }
    let table_end = count.checked_mul(offset_size).and_then(|len| table.checked_add(len)).filter(|end| *end <= data.len() - TRAILER_LEN).ok_or(BAD)?;
    let offsets = data[table..table_end].chunks(offset_size).map(|o| uint(o).map(|n| n as usize)).collect::<Result<Vec<_>>>()?;
    Reader { data, offsets, ref_size, nodes: 0 }.object(top, 0)
}

impl Reader<'_> {
    fn bytes(&self, at: usize, len: usize) -> Result<&[u8]> {
        at.checked_add(len).and_then(|end| self.data.get(at..end)).ok_or(BAD)
    }

    /// The count in a marker's low half, or in the integer that follows when it does not fit; and where the
    /// object's content starts.
    fn count(&self, at: usize, low: usize) -> Result<(usize, usize)> {
        if low != EXTENDED_COUNT {
            return Ok((low, at + 1));
        }
        let width = 1usize << (self.bytes(at + 1, 1)?[0] & 0xF);
        let count = uint(self.bytes(at + 2, width)?)?;
        Ok((usize::try_from(count).map_err(|_| BAD)?, at + 2 + width))
    }

    fn refs(&mut self, at: usize, count: usize, depth: usize) -> Result<Vec<Plist>> {
        let raw = self.bytes(at, count.checked_mul(self.ref_size).ok_or(BAD)?)?.to_vec();
        raw.chunks(self.ref_size).map(|r| self.object(uint(r)? as usize, depth + 1)).collect()
    }

    fn object(&mut self, index: usize, depth: usize) -> Result<Plist> {
        self.nodes += 1;
        if depth > MAX_DEPTH || self.nodes > MAX_NODES {
            return Err(BAD);
        }
        let at = *self.offsets.get(index).ok_or(BAD)?;
        let marker = self.bytes(at, 1)?[0];
        let low = usize::from(marker & 0xF);
        Ok(match marker >> 4 {
            0x0 => match marker {
                0x08 => Plist::Bool(false),
                0x09 => Plist::Bool(true),
                _ => Plist::Null,
            },
            0x1 => {
                let raw = self.bytes(at + 1, 1 << low)?;
                // Eight bytes are signed; anything shorter is not.
                Plist::Int(uint(&raw[raw.len().saturating_sub(8)..])? as i64)
            }
            0x2 | 0x3 => match self.bytes(at + 1, 1 << low)? {
                [a, b, c, d] => Plist::Real(f64::from(f32::from_be_bytes([*a, *b, *c, *d]))),
                eight => Plist::Real(f64::from_be_bytes(eight.try_into().map_err(|_| BAD)?)),
            },
            0x4 => {
                let (len, start) = self.count(at, low)?;
                Plist::Data(self.bytes(start, len)?.to_vec())
            }
            0x5 | 0x7 => {
                let (len, start) = self.count(at, low)?;
                Plist::Str(String::from_utf8(self.bytes(start, len)?.to_vec()).map_err(|_| BAD)?)
            }
            0x6 => {
                let (len, start) = self.count(at, low)?;
                let units: Vec<u16> = self.bytes(start, len.checked_mul(2).ok_or(BAD)?)?.chunks(2).map(|u| u16::from_be_bytes([u[0], u[1]])).collect();
                Plist::Str(String::from_utf16(&units).map_err(|_| BAD)?)
            }
            0x8 => Plist::Uid(uint(self.bytes(at + 1, low + 1)?)?),
            0xA | 0xC => {
                let (len, start) = self.count(at, low)?;
                Plist::Array(self.refs(start, len, depth)?)
            }
            0xD => {
                let (len, start) = self.count(at, low)?;
                let keys = self.refs(start, len, depth)?;
                let values = self.refs(start + len * self.ref_size, len, depth)?;
                let named = keys.into_iter().map(|k| match k {
                    Plist::Str(name) => Ok(name),
                    _ => Err(BAD),
                });
                Plist::Dict(named.zip(values).map(|(k, v)| Ok((k?, v))).collect::<Result<_>>()?)
            }
            _ => return Err(BAD),
        })
    }
}

/// Written the simplest way that is valid, for the fake TV and the tests: every object once, in the order met.
#[cfg(any(test, feature = "testing"))]
pub fn encode(root: &Plist) -> Vec<u8> {
    const REF_SIZE: usize = 2;
    const OFFSET_SIZE: usize = 4;

    fn marker(out: &mut Vec<u8>, kind: u8, count: usize) {
        if count < EXTENDED_COUNT {
            out.push(kind << 4 | count as u8);
        } else {
            out.extend([kind << 4 | 0xF, 0x12]);
            out.extend((count as u32).to_be_bytes());
        }
    }

    /// Reserves the object's place in the table, then writes it once its children have theirs.
    fn write(value: &Plist, objects: &mut Vec<Vec<u8>>) -> u16 {
        let index = objects.len();
        objects.push(Vec::new());
        let mut out = Vec::new();
        match value {
            Plist::Null => out.push(0x00),
            Plist::Bool(b) => out.push(0x08 + u8::from(*b)),
            Plist::Int(i) => {
                out.push(0x13);
                out.extend(i.to_be_bytes());
            }
            Plist::Real(f) => {
                out.push(0x23);
                out.extend(f.to_be_bytes());
            }
            Plist::Data(d) => {
                marker(&mut out, 0x4, d.len());
                out.extend(d);
            }
            Plist::Str(s) if s.is_ascii() => {
                marker(&mut out, 0x5, s.len());
                out.extend(s.as_bytes());
            }
            Plist::Str(s) => {
                let units: Vec<u16> = s.encode_utf16().collect();
                marker(&mut out, 0x6, units.len());
                units.iter().for_each(|u| out.extend(u.to_be_bytes()));
            }
            Plist::Uid(n) => {
                out.push(0x81);
                out.extend((*n as u16).to_be_bytes());
            }
            Plist::Array(items) => {
                marker(&mut out, 0xA, items.len());
                let refs: Vec<u16> = items.iter().map(|item| write(item, objects)).collect();
                refs.iter().for_each(|r| out.extend(r.to_be_bytes()));
            }
            Plist::Dict(pairs) => {
                marker(&mut out, 0xD, pairs.len());
                let keys: Vec<u16> = pairs.iter().map(|(k, _)| write(&Plist::Str(k.clone()), objects)).collect();
                let values: Vec<u16> = pairs.iter().map(|(_, v)| write(v, objects)).collect();
                keys.iter().chain(&values).for_each(|r| out.extend(r.to_be_bytes()));
            }
        }
        objects[index] = out;
        index as u16
    }

    let mut objects = Vec::new();
    write(root, &mut objects);
    let mut out = MAGIC.to_vec();
    let mut offsets = Vec::new();
    for object in &objects {
        offsets.push(out.len() as u32);
        out.extend(object);
    }
    let table = out.len() as u64;
    offsets.iter().for_each(|o| out.extend(o.to_be_bytes()));
    out.extend([0, 0, 0, 0, 0, 0, OFFSET_SIZE as u8, REF_SIZE as u8]);
    out.extend((objects.len() as u64).to_be_bytes());
    out.extend(0u64.to_be_bytes());
    out.extend(table.to_be_bytes());
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Plist {
        Plist::Dict(vec![
            ("name".into(), Plist::Str("Severance".into())),
            ("wide".into(), Plist::Str("Amélie – 2001".into())),
            ("count".into(), Plist::Int(-3)),
            ("rate".into(), Plist::Real(1.5)),
            ("on".into(), Plist::Bool(true)),
            ("ref".into(), Plist::Uid(7)),
            ("image".into(), Plist::Data((0..=255).collect())),
            ("list".into(), Plist::Array((0..20).map(Plist::Int).collect())),
        ])
    }

    #[test]
    fn what_is_written_reads_back() {
        assert_eq!(decode(&encode(&sample())).unwrap(), sample());
    }

    /// `tests/vectors/archive.bplist` is the same values written by Python's plistlib, with its own choice of
    /// integer widths, string forms and shared objects.
    #[test]
    fn a_file_written_by_plistlib_reads_the_same() {
        let read = decode(include_bytes!("../tests/vectors/archive.bplist")).unwrap();
        for (key, value) in match sample() {
            Plist::Dict(pairs) => pairs,
            _ => unreachable!(),
        } {
            assert_eq!(read.get(&key), Some(&value), "{key}");
        }
        assert_eq!(read.get("big").and_then(Plist::as_i64), Some(1 << 40));
        assert_eq!(read.get("small").and_then(Plist::as_f64), Some(200.0));
    }

    #[test]
    fn broken_files_are_errors_not_panics() {
        let good = encode(&sample());
        assert!(decode(b"").is_err());
        assert!(decode(b"bplist00").is_err());
        assert!(decode(&good[..good.len() - 1]).is_err());
        for cut in [9, 40, good.len() / 2] {
            let mut bad = good.clone();
            bad[cut..good.len() - TRAILER_LEN].fill(0xFF);
            let _ = decode(&bad);
        }
        let mut looped = MAGIC.to_vec();
        looped.extend([0xA1, 0x00, 0x08]);
        looped.extend([0, 0, 0, 0, 0, 0, 1, 1]);
        looped.extend(1u64.to_be_bytes());
        looped.extend(0u64.to_be_bytes());
        looped.extend(10u64.to_be_bytes());
        assert!(decode(&looped).is_err(), "an array holding itself ends");
    }
}
