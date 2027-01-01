//! Reads workbook containers in memory; never extracts files.

use std::collections::BTreeMap;

const BAD: &str = "Couldn’t read this workbook. The file may be damaged.";
const LARGE: &str = "This workbook is too large to open safely.";
const UNSUPPORTED: &str = "This workbook uses a compression format that isn’t supported.";
pub(super) const MAX_BYTES: usize = 64 * 1024 * 1024;
pub(super) const MAX_PART: usize = 16 * 1024 * 1024;
type Read<T> = Result<T, &'static str>;

fn data(bytes: &[u8], at: usize, len: usize) -> Read<&[u8]> {
    bytes.get(at..at.checked_add(len).ok_or(BAD)?).ok_or(BAD)
}
fn word(bytes: &[u8], at: usize) -> Read<u32> {
    Ok(u32::from_le_bytes(data(bytes, at, 4)?.try_into().unwrap()))
}
fn small(bytes: &[u8], at: usize) -> Read<u16> {
    Ok(u16::from_le_bytes(data(bytes, at, 2)?.try_into().unwrap()))
}
fn crc(bytes: &[u8]) -> u32 {
    let mut crc = !0u32;
    for b in bytes {
        crc ^= u32::from(*b);
        for _ in 0..8 {
            crc = (crc >> 1) ^ (0xedb88320 & 0u32.wrapping_sub(crc & 1));
        }
    }
    !crc
}
struct Entry {
    name: String,
    flags: u16,
    method: u16,
    crc: u32,
    packed: usize,
    size: usize,
    at: usize,
}
fn extra(bytes: &[u8]) -> Read<()> {
    let mut at = 0;
    while at < bytes.len() {
        if small(bytes, at)? == 1 {
            return Err(UNSUPPORTED);
        }
        let len = small(bytes, at + 2)? as usize;
        data(bytes, at + 4, len)?;
        at += 4 + len;
    }
    Ok(())
}
pub(super) fn read(bytes: &[u8]) -> Read<BTreeMap<String, Vec<u8>>> {
    if bytes.len() > MAX_BYTES {
        return Err(LARGE);
    }
    let last = bytes.len().checked_sub(22).ok_or(BAD)?;
    let end = (last.saturating_sub(65_535)..=last)
        .rev()
        .find(|&at| {
            word(bytes, at) == Ok(0x06054b50)
                && small(bytes, at + 20).is_ok_and(|n| at + 22 + n as usize == bytes.len())
        })
        .ok_or(BAD)?;
    let count = small(bytes, end + 10)? as usize;
    if count > 4096 {
        return Err(LARGE);
    }
    if small(bytes, end + 4)? != 0
        || small(bytes, end + 6)? != 0
        || small(bytes, end + 8)? as usize != count
    {
        return Err(UNSUPPORTED);
    }
    let directory = word(bytes, end + 16)? as usize;
    if directory.checked_add(word(bytes, end + 12)? as usize) != Some(end) {
        return Err(BAD);
    }
    let (mut at, mut total, mut entries) = (directory, 0usize, vec![]);
    for _ in 0..count {
        if word(bytes, at)? != 0x02014b50 {
            return Err(BAD);
        }
        data(bytes, at, 46)?;
        let (flags, method) = (small(bytes, at + 8)?, small(bytes, at + 10)?);
        if flags & !0x080e != 0 || !matches!(method, 0 | 8) || small(bytes, at + 34)? != 0 {
            return Err(UNSUPPORTED);
        }
        let (packed, size) = (
            word(bytes, at + 20)? as usize,
            word(bytes, at + 24)? as usize,
        );
        total = total.checked_add(size).ok_or(LARGE)?;
        if size > MAX_PART || total > MAX_BYTES || size > packed.saturating_mul(1000) {
            return Err(LARGE);
        }
        let (names, extras, comment) = (
            small(bytes, at + 28)? as usize,
            small(bytes, at + 30)? as usize,
            small(bytes, at + 32)? as usize,
        );
        let name = std::str::from_utf8(data(bytes, at + 46, names)?).map_err(|_| BAD)?;
        if name.is_empty()
            || name.contains(['\\', ':', '\0'])
            || name
                .trim_end_matches('/')
                .split('/')
                .any(|p| p.is_empty() || matches!(p, "." | ".."))
        {
            return Err(BAD);
        }
        extra(data(bytes, at + 46 + names, extras)?)?;
        entries.push(Entry {
            name: name.into(),
            flags,
            method,
            crc: word(bytes, at + 16)?,
            packed,
            size,
            at: word(bytes, at + 42)? as usize,
        });
        at = at.checked_add(46 + names + extras + comment).ok_or(BAD)?;
        if at > end {
            return Err(BAD);
        }
    }
    if at != end {
        return Err(BAD);
    }
    let (mut out, mut occupied) = (BTreeMap::new(), vec![]);
    for e in entries {
        super::opening::check()?;
        if word(bytes, e.at)? != 0x04034b50 {
            return Err(BAD);
        }
        data(bytes, e.at, 30)?;
        if small(bytes, e.at + 6)? != e.flags || small(bytes, e.at + 8)? != e.method {
            return Err(BAD);
        }
        let (names, extras) = (
            small(bytes, e.at + 26)? as usize,
            small(bytes, e.at + 28)? as usize,
        );
        if data(bytes, e.at + 30, names)? != e.name.as_bytes() {
            return Err(BAD);
        }
        extra(data(bytes, e.at + 30 + names, extras)?)?;
        let start = e.at.checked_add(30 + names + extras).ok_or(BAD)?;
        let packed = data(bytes, start, e.packed)?;
        let mut stop = start.checked_add(e.packed).ok_or(BAD)?;
        if e.flags & 8 != 0 {
            let descriptor = stop + usize::from(word(bytes, stop)? == 0x08074b50) * 4;
            if word(bytes, descriptor)? != e.crc
                || word(bytes, descriptor + 4)? as usize != e.packed
                || word(bytes, descriptor + 8)? as usize != e.size
            {
                return Err(BAD);
            }
            stop = descriptor + 12;
        } else if word(bytes, e.at + 14)? != e.crc
            || word(bytes, e.at + 18)? as usize != e.packed
            || word(bytes, e.at + 22)? as usize != e.size
        {
            return Err(BAD);
        }
        if stop > directory {
            return Err(BAD);
        }
        occupied.push((e.at, stop));
        let value = if e.method == 0 {
            if e.packed != e.size {
                return Err(BAD);
            }
            packed.to_vec()
        } else {
            inflate(packed, e.size)?
        };
        if crc(&value) != e.crc || out.insert(e.name, value).is_some() {
            return Err(BAD);
        }
    }
    occupied.sort_unstable();
    if occupied.windows(2).any(|p| p[0].1 > p[1].0) {
        return Err(BAD);
    }
    Ok(out)
}

struct Bits<'a> {
    bytes: &'a [u8],
    at: usize,
}
impl Bits<'_> {
    fn take(&mut self, n: usize) -> Read<u32> {
        let mut out = 0;
        for i in 0..n {
            let byte = *self.bytes.get(self.at / 8).ok_or(BAD)?;
            out |= u32::from((byte >> (self.at % 8)) & 1) << i;
            self.at += 1;
        }
        Ok(out)
    }
}
struct Huffman {
    counts: [u32; 16],
    symbols: Vec<usize>,
}
impl Huffman {
    fn new(lengths: &[u8]) -> Read<Self> {
        let mut counts = [0; 16];
        for &n in lengths {
            *counts.get_mut(n as usize).ok_or(BAD)? += 1;
        }
        let mut left = 1i32;
        for &n in &counts[1..] {
            left = (left << 1) - n as i32;
            if left < 0 {
                return Err(BAD);
            }
        }
        let symbols = (1..16)
            .flat_map(|n| {
                lengths
                    .iter()
                    .enumerate()
                    .filter_map(move |(i, &len)| (len == n).then_some(i))
            })
            .collect();
        Ok(Self { counts, symbols })
    }
    fn symbol(&self, bits: &mut Bits<'_>) -> Read<usize> {
        let (mut code, mut first, mut index) = (0, 0, 0usize);
        for n in 1..16 {
            code = (code << 1) | bits.take(1)?;
            let count = self.counts[n];
            if code >= first && code - first < count {
                return self
                    .symbols
                    .get(index + (code - first) as usize)
                    .copied()
                    .ok_or(BAD);
            }
            index += count as usize;
            first = (first + count) << 1;
        }
        Err(BAD)
    }
}
fn trees(bits: &mut Bits<'_>, fixed: bool) -> Read<(Huffman, Huffman)> {
    if fixed {
        let lengths: Vec<_> = (0..288)
            .map(|n| match n {
                0..=143 => 8,
                144..=255 => 9,
                256..=279 => 7,
                _ => 8,
            })
            .collect();
        return Ok((Huffman::new(&lengths)?, Huffman::new(&[5; 32])?));
    }
    let (literal, distance, codes) = (
        bits.take(5)? as usize + 257,
        bits.take(5)? as usize + 1,
        bits.take(4)? as usize + 4,
    );
    if literal > 286 {
        return Err(BAD);
    }
    let order = [
        16, 17, 18, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15,
    ];
    let mut lengths = [0; 19];
    for &i in &order[..codes] {
        lengths[i] = bits.take(3)? as u8;
    }
    let code = Huffman::new(&lengths)?;
    let mut lengths = Vec::with_capacity(literal + distance);
    while lengths.len() < literal + distance {
        let symbol = code.symbol(bits)?;
        let (value, count) = match symbol {
            0..=15 => (symbol as u8, 1),
            16 => (*lengths.last().ok_or(BAD)?, bits.take(2)? as usize + 3),
            17 => (0, bits.take(3)? as usize + 3),
            18 => (0, bits.take(7)? as usize + 11),
            _ => return Err(BAD),
        };
        if lengths.len() + count > literal + distance {
            return Err(BAD);
        }
        lengths.resize(lengths.len() + count, value);
    }
    if lengths[256] == 0 {
        return Err(BAD);
    }
    Ok((
        Huffman::new(&lengths[..literal])?,
        Huffman::new(&lengths[literal..])?,
    ))
}
fn inflate(bytes: &[u8], size: usize) -> Read<Vec<u8>> {
    let lengths = [
        3, 4, 5, 6, 7, 8, 9, 10, 11, 13, 15, 17, 19, 23, 27, 31, 35, 43, 51, 59, 67, 83, 99, 115,
        131, 163, 195, 227, 258,
    ];
    let extra = [
        0, 0, 0, 0, 0, 0, 0, 0, 1, 1, 1, 1, 2, 2, 2, 2, 3, 3, 3, 3, 4, 4, 4, 4, 5, 5, 5, 5, 0,
    ];
    let distances = [
        1, 2, 3, 4, 5, 7, 9, 13, 17, 25, 33, 49, 65, 97, 129, 193, 257, 385, 513, 769, 1025, 1537,
        2049, 3073, 4097, 6145, 8193, 12289, 16385, 24577,
    ];
    let shifts = [
        0, 0, 0, 0, 1, 1, 2, 2, 3, 3, 4, 4, 5, 5, 6, 6, 7, 7, 8, 8, 9, 9, 10, 10, 11, 11, 12, 12,
        13, 13,
    ];
    let (mut bits, mut out) = (Bits { bytes, at: 0 }, Vec::with_capacity(size));
    for _ in 0..65_536 {
        super::opening::check()?;
        let last = bits.take(1)? != 0;
        let kind = bits.take(2)?;
        if kind == 0 {
            bits.at = (bits.at + 7) & !7;
            let (n, complement) = (bits.take(16)?, bits.take(16)?);
            if n ^ complement != 0xffff || out.len() + n as usize > size {
                return Err(BAD);
            }
            for _ in 0..n {
                out.push(bits.take(8)? as u8);
            }
        } else {
            if kind == 3 {
                return Err(BAD);
            }
            let (literal, distance) = trees(&mut bits, kind == 1)?;
            loop {
                let symbol = literal.symbol(&mut bits)?;
                match symbol {
                    0..=255 => {
                        if out.len() == size {
                            return Err(BAD);
                        }
                        out.push(symbol as u8);
                    }
                    256 => break,
                    257..=285 => {
                        let i = symbol - 257;
                        let n = lengths[i] + bits.take(extra[i])? as usize;
                        let d = distance.symbol(&mut bits)?;
                        if d >= distances.len() {
                            return Err(BAD);
                        }
                        let d = distances[d] + bits.take(shifts[d])? as usize;
                        if d > out.len() || out.len() + n > size {
                            return Err(BAD);
                        }
                        for _ in 0..n {
                            out.push(out[out.len() - d]);
                        }
                    }
                    _ => return Err(BAD),
                }
            }
        }
        if last {
            return (out.len() == size && (bits.at + 7) / 8 == bytes.len())
                .then_some(out)
                .ok_or(BAD);
        }
    }
    Err(LARGE)
}

#[cfg(test)]
mod tests {
    use super::*;
    const FILE: &[u8] = include_bytes!("../../tests/fixtures/files-stored-deflated.zip");
    const TEXT: &[u8] = b"<workbook>Revenue</workbook>";
    fn rows() -> Vec<u8> {
        (0..1000)
            .map(|i| {
                format!(
                    "<row r=\"{i}\"><c>item {}, amount {}</c></row>",
                    i % 17,
                    i % 101
                )
            })
            .collect::<String>()
            .into_bytes()
    }
    fn directory(bytes: &[u8]) -> usize {
        word(bytes, bytes.len() - 6).unwrap() as usize
    }
    fn put(bytes: &mut [u8], at: usize, value: u32) {
        bytes[at..at + 4].copy_from_slice(&value.to_le_bytes());
    }

    #[test]
    fn real_stored_fixed_dynamic_and_descriptor_archives_are_checked() {
        let archive = read(FILE).unwrap();
        assert_eq!(archive["xl/a.xml"], TEXT);
        assert_eq!(archive["xl/b.xml"], TEXT.repeat(3));
        assert_eq!(archive["xl/c.xml"], rows());
        assert_eq!(archive["xl/d.xml"], TEXT);
        let archive = read(include_bytes!("../../tests/fixtures/files-descriptor.zip")).unwrap();
        assert_eq!(archive["xl/a.xml"], TEXT);
        assert_eq!(archive["xl/b.xml"], rows());
        assert_eq!(
            inflate(
                include_bytes!("../../tests/fixtures/files-fixed.deflate"),
                TEXT.len() * 3
            )
            .unwrap(),
            TEXT.repeat(3)
        );
        assert_eq!(
            inflate(
                include_bytes!("../../tests/fixtures/files-dynamic.deflate"),
                rows().len()
            )
            .unwrap(),
            rows()
        );
        assert_eq!(
            inflate(&[1, 3, 0, 252, 255, b'a', b'b', b'c'], 3).unwrap(),
            b"abc"
        );
    }

    #[test]
    fn damaged_headers_checksums_names_and_deflate_return_errors() {
        for end in [0, 3, 30, FILE.len() - 22, FILE.len() - 1] {
            assert!(read(&FILE[..end]).is_err());
        }
        let dir = directory(FILE);
        for (at, value, error) in [
            (dir + 16, 0, BAD),
            (dir + 10, 99, UNSUPPORTED),
            (dir + 8, 1, UNSUPPORTED),
        ] {
            let mut bytes = FILE.to_vec();
            put(&mut bytes, at, value);
            if at == dir + 16 {
                put(&mut bytes, 14, value);
            }
            assert_eq!(read(&bytes).err(), Some(error));
        }
        let mut bytes = FILE.to_vec();
        bytes[dir + 46..dir + 54].copy_from_slice(b"../a.xml");
        assert_eq!(read(&bytes).err(), Some(BAD));
        let mut bytes = FILE.to_vec();
        let second = dir + 54;
        let local = word(&bytes, second + 42).unwrap() as usize;
        bytes[second + 46..second + 54].copy_from_slice(b"xl/a.xml");
        bytes[local + 30..local + 38].copy_from_slice(b"xl/a.xml");
        assert_eq!(read(&bytes).err(), Some(BAD));
        for bytes in [&[7][..], &[3, 2], &[1, 3, 0, 0, 0], &[5, 0, 0, 0]] {
            assert_eq!(inflate(bytes, 3).err(), Some(BAD));
        }
        assert!(
            inflate(
                include_bytes!("../../tests/fixtures/files-fixed.deflate"),
                1
            )
            .is_err()
        );
    }

    fn declared(entries: usize, size: usize, packed: usize) -> Vec<u8> {
        let dir = directory(FILE);
        let mut bytes = FILE[..dir].to_vec();
        let mut entry = FILE[dir..dir + 54].to_vec();
        put(&mut entry, 20, packed as u32);
        put(&mut entry, 24, size as u32);
        for _ in 0..entries {
            bytes.extend_from_slice(&entry);
        }
        let mut end = FILE[FILE.len() - 22..].to_vec();
        end[8..10].copy_from_slice(&(entries as u16).to_le_bytes());
        end[10..12].copy_from_slice(&(entries as u16).to_le_bytes());
        put(&mut end, 12, (54 * entries) as u32);
        bytes.extend(end);
        bytes
    }
    #[test]
    fn expansion_part_total_and_entry_limits_precede_decompression() {
        assert_eq!(read(&declared(1, 1001, 1)).err(), Some(LARGE));
        assert_eq!(read(&declared(1, MAX_PART + 1, 20_000)).err(), Some(LARGE));
        assert_eq!(read(&declared(5, MAX_PART, 20_000)).err(), Some(LARGE));
        let mut bytes = FILE.to_vec();
        let end = bytes.len() - 22;
        bytes[end + 8..end + 10].copy_from_slice(&4097u16.to_le_bytes());
        bytes[end + 10..end + 12].copy_from_slice(&4097u16.to_le_bytes());
        assert_eq!(read(&bytes).err(), Some(LARGE));
    }
}
