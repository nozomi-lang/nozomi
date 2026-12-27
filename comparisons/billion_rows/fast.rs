//! The same as `simple.rs`, but on every core, and eight bytes at a time. It has no
//! `unsafe`, and checks each row.
use std::collections::BTreeMap;
use std::error::Error;
use std::fs::File;
use std::io;
use std::os::unix::fs::FileExt;
use std::sync::atomic::{AtomicU64, Ordering};
use std::thread;

/// How much of the file a thread takes at a time.
const PIECE: usize = 1 << 20;
/// The memory for a row: at most 107 bytes, and what is read beyond it.
const ROW: usize = 128;
const MIX: u64 = 0x9e37_79b9_7f4a_7c15;

/// In tenths of a degree.
#[derive(Default)]
struct Station {
    name: Vec<u8>,
    /// The name and zeros up to 16 bytes, or a hash of a longer one.
    key: (u64, u64),
    lowest: i32,
    highest: i32,
    sum: i64,
    count: u32,
}

fn main() -> Result<(), Box<dyn Error>> {
    let path = std::env::args().nth(1).ok_or("which file?")?;
    let file = File::open(path)?;
    let next = AtomicU64::new(0);
    let cores = thread::available_parallelism()?.get();
    let tables: Result<Vec<Table>, String> = thread::scope(|s| {
        let threads: Vec<_> = (0..cores).map(|_| s.spawn(|| read_pieces(&file, &next))).collect();
        threads.into_iter().map(|thread| thread.join().unwrap()).collect()
    });
    let mut all: BTreeMap<String, Station> = BTreeMap::new();

    for station in tables?.into_iter().flat_map(|table| table.slots).filter(|station| station.count > 0) {
        let name = String::from_utf8(station.name.clone())?;

        match all.get_mut(&name) {
            Some(same) => same.add(station.lowest, station.highest, station.sum, station.count),
            None => drop(all.insert(name, station)),
        }
    }

    let shown: Vec<String> = all.iter().map(|(name, station)| show(name, station)).collect();
    println!("{{{}}}", shown.join(", "));
    Ok(())
}

fn show(name: &str, station: &Station) -> String {
    // The contest rounds a half up.
    let mean = (station.sum as f64 / station.count as f64 + 0.5).floor();
    format!("{name}={:.1}/{:.1}/{:.1}", station.lowest as f64 / 10.0, mean / 10.0, station.highest as f64 / 10.0)
}

fn read_pieces(file: &File, next: &AtomicU64) -> Result<Table, String> {
    let mut table = Table::new(4096);
    let mut bytes = vec![0; 1 + PIECE + 2 * ROW];

    loop {
        // The byte before a piece says whether a row starts with it.
        let start = next.fetch_add(PIECE as u64, Ordering::Relaxed);
        let before = usize::from(start > 0);
        let read =
            read_at(file, &mut bytes[..before + PIECE + ROW], start - before as u64).map_err(|e| e.to_string())?;

        if read <= before {
            return Ok(table);
        }

        // The last row may have no line break.
        bytes[read] = b'\n';
        let end = read.min(before + PIECE);
        let mut at = if before == 0 { 0 } else { line_end(&bytes) };

        while at < end {
            let row = bytes[at..at + ROW].try_into().unwrap();
            at += table.add_row(row).ok_or_else(|| format!("a wrong row: {}", shown(&bytes[at..])))?;
        }
    }
}

fn read_at(file: &File, bytes: &mut [u8], start: u64) -> io::Result<usize> {
    let mut read = 0;

    while read < bytes.len() {
        match file.read_at(&mut bytes[read..], start + read as u64)? {
            0 => break,
            more => read += more,
        }
    }

    Ok(read)
}

/// Where the line after this one starts.
fn line_end(bytes: &[u8]) -> usize {
    bytes.iter().position(|b| *b == b'\n').map_or(bytes.len(), |at| at + 1)
}

fn shown(bytes: &[u8]) -> String {
    String::from_utf8_lossy(&bytes[..line_end(&bytes[..ROW])]).into_owned()
}

impl Station {
    #[inline]
    fn add(&mut self, lowest: i32, highest: i32, sum: i64, count: u32) {
        self.lowest = self.lowest.min(lowest);
        self.highest = self.highest.max(highest);
        self.sum += sum;
        self.count += count;
    }
}

/// Each station is where its hash says, or in the next free place. A free one has no name,
/// and at least half of them are free.
struct Table {
    slots: Vec<Station>,
    used: usize,
}

impl Table {
    fn new(size: usize) -> Table {
        Table { slots: (0..size).map(|_| Station::default()).collect(), used: 0 }
    }

    /// Adds the row at the start of these bytes, and says how long it is.
    #[inline]
    fn add_row(&mut self, row: &[u8; ROW]) -> Option<usize> {
        let (a, b) = (word(row), word(&row[8..]));
        let (in_a, in_b) = (semicolons(a), semicolons(b));

        let (length, key) = if in_a | in_b == 0 {
            let length = row.iter().position(|b| *b == b';')?;
            (length, (a, hash(&row[8..length])))
        } else {
            // Without an `if`, since the processor would often guess wrong.
            let is_long = u64::from(in_a == 0);
            let length = (in_a.trailing_zeros() + is_long as u32 * in_b.trailing_zeros()) as usize / 8;
            (length, (a & before(in_a), b & before(in_b) & is_long.wrapping_neg()))
        };

        let (tenths, width) = number(word(row.get(length + 1..length + 9)?))?;

        if length == 0 {
            return None;
        }

        let name = &row[..length];
        let mut place = self.find(name, key);

        if self.slots[place].count == 0 {
            place = self.insert(name, key, place);
        }

        self.slots[place].add(tenths, tenths, tenths.into(), 1);
        Some(length + 1 + width)
    }

    /// The place of a station, or a free one for it.
    #[inline]
    fn find(&self, name: &[u8], key: (u64, u64)) -> usize {
        let last = self.slots.len() - 1;
        let mut place = ((key.0 ^ key.1.rotate_left(29)).wrapping_mul(MIX) >> 32) as usize & last;

        loop {
            let slot = &self.slots[place];
            let is_it = slot.key == key && slot.name.len() == name.len() && (name.len() <= 16 || slot.name == name);

            if is_it || slot.name.is_empty() {
                return place;
            }

            place = (place + 1) & last;
        }
    }

    #[cold]
    fn insert(&mut self, name: &[u8], key: (u64, u64), mut place: usize) -> usize {
        if self.used * 2 == self.slots.len() {
            let mut bigger = Table::new(self.slots.len() * 2);

            for station in self.slots.drain(..).filter(|station| station.count > 0) {
                let place = bigger.find(&station.name, station.key);
                bigger.slots[place] = station;
            }

            self.slots = bigger.slots;
            place = self.find(name, key);
        }

        self.used += 1;
        self.slots[place] = Station { name: name.to_vec(), key, lowest: i32::MAX, highest: i32::MIN, sum: 0, count: 0 };
        place
    }
}

fn hash(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0, |hash, b| (hash ^ u64::from(*b)).wrapping_mul(MIX))
}

/// The next eight bytes, the first one in the lowest bits.
#[inline]
fn word(bytes: &[u8]) -> u64 {
    u64::from_le_bytes(bytes[..8].try_into().unwrap())
}

/// The top bit of the first byte that is a `;`. Bytes after it may have theirs too.
#[inline]
fn semicolons(word: u64) -> u64 {
    let zeros = word ^ 0x3b3b_3b3b_3b3b_3b3b;
    zeros.wrapping_sub(0x0101_0101_0101_0101) & !zeros & 0x8080_8080_8080_8080
}

/// All bits of the bytes before the first one that is marked, or of all if none is.
#[inline]
fn before(marks: u64) -> u64 {
    ((marks & marks.wrapping_neg()) >> 7).wrapping_sub(1)
}

/// The number of a row in tenths, and its width with the line break.
#[inline]
fn number(word: u64) -> Option<(i32, usize)> {
    let minus = u64::from(word & 0xff == u64::from(b'-'));
    let word = word >> (8 * minus);
    let is_short = word >> 8 & 0xff == u64::from(b'.');
    // `5.3` is `05.3`, so the digits always have the same places.
    let word = if is_short { word << 8 | u64::from(b'0') } else { word };
    let digits = word & 0xff_ffff_ffff ^ u64::from_le_bytes(*b"00.0\n\0\0\0");

    // Each digit is less than 10, and the other bytes are what they have to be.
    if (digits | digits + 0x0600_0606) & 0xff_f0ff_f0f0 != 0 {
        return None;
    }

    let tenths = (digits & 15) * 100 + (digits >> 8 & 15) * 10 + (digits >> 24 & 15);
    let tenths = if minus == 1 { -(tenths as i32) } else { tenths as i32 };
    Some((tenths, 5 + minus as usize - usize::from(is_short)))
}
