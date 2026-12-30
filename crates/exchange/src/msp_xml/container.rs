//! The container of an.mpp file (an OLE compound file), read tolerantly and written anew. Windows, and so Microsoft Project, opens a
//! file whose unused directory entries hold leftovers or whose names are out of order; the reader's container library refuses it. When it
//! does, SAM takes the streams out by the few fields that count and gives the reader a tidy container with the same streams.
use std::{collections::BTreeSet, io::{Cursor, Write}};

const END: u32 = 0xFFFF_FFFA; // this and above: end of a chain, free, or the container's own sectors
const NONE: u32 = u32::MAX;

struct Old<'a> {
    bytes: &'a [u8],
    shift: u32,
    fat: Vec<u32>,
}
fn word(bytes: &[u8], at: usize) -> Option<u32> {
    bytes.get(at..at + 4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
}
fn half(bytes: &[u8], at: usize) -> Option<usize> {
    bytes.get(at..at + 2).map(|b| usize::from(u16::from_le_bytes([b[0], b[1]])))
}
impl Old<'_> {
    fn sector(&self, n: u32) -> Option<&[u8]> {
        let size = 1usize << self.shift;
        let from = (n as usize).checked_add(1)?.checked_mul(size)?;
        self.bytes.get(from..self.bytes.len().min(from.checked_add(size)?)).filter(|s| !s.is_empty())
    }
    /// The sectors from `first` on, one after another; None when the chain runs in a circle or out of the file.
    fn chain(&self, first: u32) -> Option<Vec<u8>> {
        let (mut out, mut at, mut steps) = (Vec::new(), first, 0);
        while at < END {
            out.extend_from_slice(self.sector(at)?);
            at = *self.fat.get(at as usize)?;
            steps += 1;
            if steps > self.fat.len() { return None; }
        }
        Some(out)
    }
}

pub(super) fn rebuilt(bytes: &[u8]) -> Option<Vec<u8>> {
    let shift = half(bytes, 30).filter(|s| matches!(s, 9 | 12))? as u32;
    let mut old = Old { bytes, shift, fat: Vec::new() };
    let mut of_fat: Vec<u32> = (0..109).filter_map(|n| word(bytes, 76 + n * 4)).collect();
    let (mut next, mut seen) = (word(bytes, 68)?, BTreeSet::new());
    while next < END && seen.insert(next) {
        let more = old.sector(next)?;
        let last = (1usize << shift) - 4;
        of_fat.extend((0..last / 4).filter_map(|n| word(more, n * 4)));
        next = word(more, last)?;
    }
    for n in of_fat.into_iter().filter(|n| *n < END) {
        let part: Vec<u32> = old.sector(n)?.chunks_exact(4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]])).collect();
        old.fat.extend(part);
    }
    let directory = old.chain(word(bytes, 48)?)?;
    let entry = |n: u32| directory.get((n as usize).checked_mul(128)?..(n as usize + 1).checked_mul(128)?);
    let small_fat: Vec<u32> = old.chain(word(bytes, 60)?)?.chunks_exact(4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]])).collect();
    let small = old.chain(word(entry(0)?, 116)?)?;
    let limit = word(bytes, 56)?;
    let read = |e: &[u8]| -> Option<Vec<u8>> {
        let (first, size) = (word(e, 116)?, word(e, 120)?);
        let mut out = if size == 0 { Vec::new() } else if size >= limit { old.chain(first)? } else {
            let (mut out, mut at) = (Vec::new(), first);
            while at < END && out.len() < size as usize {
                let from = at as usize * 64;
                out.extend_from_slice(small.get(from..small.len().min(from + 64))?);
                at = *small_fat.get(at as usize)?;
            }
            out
        };
        out.truncate(size as usize);
        Some(out)
    };
    let mut new = cfb::CompoundFile::create(Cursor::new(Vec::new())).ok()?;
    let (mut open, mut done, mut total) = (vec![(word(entry(0)?, 76)?, String::from("/"))], BTreeSet::new(), 0usize);
    while let Some((n, folder)) = open.pop() {
        if n == NONE || !done.insert(n) { continue; }
        let e = entry(n)?;
        open.push((word(e, 68)?, folder.clone()));
        open.push((word(e, 72)?, folder.clone()));
        let units: Vec<u16> = e[..64].chunks_exact(2).map(|b| u16::from_le_bytes([b[0], b[1]])).take_while(|u| *u != 0).take(31).collect();
        // The library stops at a name with one of these; no real file has one.
        let name = String::from_utf16(&units).ok().filter(|n| e[66] == 0 || !n.is_empty() && !n.contains(['/', '\\', ':', '!']))?;
        let path = format!("{folder}{name}");
        match e[66] {
            1 => {
                new.create_storage(&path).ok()?;
                open.push((word(e, 76)?, format!("{path}/")));
            }
            2 => {
                let data = read(e)?;
                total += data.len();
                // The same sectors under many names: no real file does that.
                if total > bytes.len().saturating_mul(2) { return None; }
                new.create_stream(&path).ok()?.write_all(&data).ok()?;
            }
            _ => {}
        }
    }
    new.flush().ok()?;
    Some(new.into_inner().into_inner())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Read;

    fn file() -> Vec<u8> {
        let mut f = cfb::CompoundFile::create(Cursor::new(Vec::new())).unwrap();
        f.create_storage("/Project").unwrap();
        f.create_stream("/Project/Small").unwrap().write_all(b"hello").unwrap();
        f.create_stream("/Project/Large").unwrap().write_all(&[7; 9000]).unwrap();
        f.flush().unwrap();
        f.into_inner().into_inner()
    }
    fn streams(bytes: Vec<u8>) -> (Vec<u8>, Vec<u8>) {
        let mut f = cfb::CompoundFile::open(Cursor::new(bytes)).unwrap();
        let mut read = |path: &str| { let mut out = Vec::new(); f.open_stream(path).unwrap().read_to_end(&mut out).unwrap(); out };
        (read("/Project/Small"), read("/Project/Large"))
    }

    #[test]
    fn a_container_with_leftovers_in_its_directory_gives_the_same_streams() {
        let mut bytes = file();
        // The first unused directory entry, filled as an old program leaves it.
        let start = (word(&bytes, 48).unwrap() as usize + 1) << half(&bytes, 30).unwrap();
        let at = (0..).map(|n| start + n * 128).find(|at| bytes[at + 66] == 0).unwrap();
        bytes[at..at + 66].fill(0xFF);
        assert!(cfb::CompoundFile::open(Cursor::new(bytes.clone())).is_err());
        assert_eq!(streams(rebuilt(&bytes).unwrap()), (b"hello".to_vec(), vec![7; 9000]));
    }

    #[test]
    fn a_damaged_container_is_refused_without_a_stop() {
        let good = file();
        for cut in (0..good.len()).step_by(97) { let _ = rebuilt(&good[..cut]); }
        for at in 0..good.len().min(6000) {
            let mut bad = good.clone();
            bad[at] ^= 0xFF;
            let _ = rebuilt(&bad);
        }
    }
}
