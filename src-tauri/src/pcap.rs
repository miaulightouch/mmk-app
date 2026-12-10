//! Classic libpcap files (Ethernet link type): recordings of the game's traffic, read for playing them again and
//! written while capturing.

use crate::msg::Msg;
use std::collections::VecDeque;
use std::fs::File;
use std::io::{self, BufReader, BufWriter, Read, Write};
use std::path::PathBuf;

pub const LINKTYPE_ETHERNET: u32 = 1;

pub struct Reader<R: Read> {
    r: R,
    swapped: bool,
    nano: bool,
    pub linktype: u32,
}

impl<R: Read> Reader<R> {
    pub fn new(mut r: R) -> io::Result<Self> {
        let mut h = [0u8; 24];
        r.read_exact(&mut h)?;
        let magic = u32::from_le_bytes(h[0..4].try_into().unwrap());
        let (swapped, nano) = match magic {
            0xa1b2c3d4 => (false, false),
            0xa1b23c4d => (false, true),
            0xd4c3b2a1 => (true, false),
            0x4d3cb2a1 => (true, true),
            _ => {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    "not a pcap file",
                ));
            }
        };
        let rd = |b: &[u8]| {
            let v = u32::from_le_bytes(b.try_into().unwrap());
            if swapped { v.swap_bytes() } else { v }
        };
        let linktype = rd(&h[20..24]);
        Ok(Self {
            r,
            swapped,
            nano,
            linktype,
        })
    }

    /// Next packet: (timestamp seconds, bytes). None at EOF.
    pub fn next_packet(&mut self) -> io::Result<Option<(f64, Vec<u8>)>> {
        let mut h = [0u8; 16];
        match self.r.read_exact(&mut h) {
            Ok(()) => {}
            Err(e) if e.kind() == io::ErrorKind::UnexpectedEof => return Ok(None),
            Err(e) => return Err(e),
        }
        let rd = |o: usize| {
            let v = u32::from_le_bytes(h[o..o + 4].try_into().unwrap());
            if self.swapped { v.swap_bytes() } else { v }
        };
        let (sec, frac, caplen) = (rd(0), rd(4), rd(8) as usize);
        let mut data = vec![0u8; caplen];
        match self.r.read_exact(&mut data) {
            Ok(()) => {}
            // A capture killed mid-write leaves a truncated last record.
            Err(e) if e.kind() == io::ErrorKind::UnexpectedEof => return Ok(None),
            Err(e) => return Err(e),
        }
        let ts = sec as f64 + frac as f64 / if self.nano { 1e9 } else { 1e6 };
        Ok(Some((ts, data)))
    }
}

/// Recordings read one after another as one capture: playing them again (engine.rs) and making a history from
/// them (rebuild.rs) read the same packets.
///
/// Recordings made at the same time hold the same packets, so a file's packets up to where the files before it
/// ended are passed over. Within a file every packet is read: times can repeat, or step back a little.
pub struct Files {
    rest: VecDeque<PathBuf>,
    reader: Reader<BufReader<File>>,
    /// Where the files before this one ended, and the latest time read so far.
    done: f64,
    end: f64,
    /// The next packet is the first taken from its file.
    first: bool,
}

impl Files {
    /// `files` in the order given (which has to be their order in time).
    pub fn new(files: impl IntoIterator<Item = PathBuf>) -> Result<Self, Msg> {
        let mut rest: VecDeque<PathBuf> = files.into_iter().collect();
        let reader = Self::open(&mut rest)?;
        Ok(Self {
            rest,
            reader,
            done: f64::NEG_INFINITY,
            end: f64::NEG_INFINITY,
            first: true,
        })
    }

    /// Open the first of `rest` (taking it out).
    fn open(rest: &mut VecDeque<PathBuf>) -> Result<Reader<BufReader<File>>, Msg> {
        let path = rest.pop_front().ok_or(Msg::key("err.replay.noFile"))?;
        let r = File::open(&path)
            .map(BufReader::new)
            .and_then(Reader::new)
            .map_err(|e| format!("{}: {e}", path.display()))?;
        if r.linktype != LINKTYPE_ETHERNET {
            return Err(Msg::text(format!(
                "{}: unsupported link type {}",
                path.display(),
                r.linktype
            )));
        }
        Ok(r)
    }

    /// The next packet: (time, bytes, whether it is the first taken from its file). None at the end of the last
    /// file (asked again, it looks whether that file has grown).
    pub fn next_packet(&mut self) -> Result<Option<(f64, Vec<u8>, bool)>, Msg> {
        loop {
            match self.reader.next_packet().map_err(Msg::text)? {
                Some((ts, _)) if ts <= self.done => {}
                Some((ts, data)) => {
                    self.end = self.end.max(ts);
                    return Ok(Some((ts, data, std::mem::take(&mut self.first))));
                }
                None if self.rest.is_empty() => return Ok(None),
                None => {
                    self.reader = Self::open(&mut self.rest)?;
                    self.done = self.end;
                    self.first = true;
                }
            }
        }
    }
}

pub struct Writer<W: Write> {
    w: BufWriter<W>,
}

impl<W: Write> Writer<W> {
    pub fn new(w: W, linktype: u32) -> io::Result<Self> {
        let mut w = BufWriter::new(w);
        w.write_all(&0xa1b2c3d4u32.to_le_bytes())?;
        w.write_all(&2u16.to_le_bytes())?;
        w.write_all(&4u16.to_le_bytes())?;
        w.write_all(&[0u8; 8])?;
        w.write_all(&65535u32.to_le_bytes())?;
        w.write_all(&linktype.to_le_bytes())?;
        Ok(Self { w })
    }

    pub fn write(&mut self, ts: f64, data: &[u8]) -> io::Result<()> {
        let sec = ts.trunc() as u32;
        let usec = ((ts - ts.trunc()) * 1e6) as u32;
        self.w.write_all(&sec.to_le_bytes())?;
        self.w.write_all(&usec.to_le_bytes())?;
        self.w.write_all(&(data.len() as u32).to_le_bytes())?;
        self.w.write_all(&(data.len() as u32).to_le_bytes())?;
        self.w.write_all(data)
    }

    pub fn flush(&mut self) -> io::Result<()> {
        self.w.flush()
    }
}

#[cfg(all(test, feature = "dev"))]
mod tests {
    use super::*;

    /// Two recordings made at the same time (one starting later, ending earlier, then a third going on past the
    /// first's end) give every packet once, in order, and say where each file's own packets start.
    #[test]
    fn recordings_made_at_the_same_time_give_each_packet_once() {
        let tmp = tempfile::tempdir().unwrap();
        let write = |name: &str, ts: &[u32]| {
            let mut w = Writer::new(
                File::create(tmp.path().join(name)).unwrap(),
                LINKTYPE_ETHERNET,
            )
            .unwrap();
            for &t in ts {
                // Same time, same packet; a few at one time.
                w.write(1_000.0 + t as f64 / 10.0, &t.to_le_bytes())
                    .unwrap();
            }
            w.flush().unwrap();
        };
        write("1.pcap", &[1, 2, 3, 3, 4, 5, 6, 7, 8]);
        write("2.pcap", &[3, 3, 4, 5, 6]);
        write("3.pcap", &[6, 7, 8, 9, 10, 10, 11]);
        let mut f = Files::new(
            ["1.pcap", "2.pcap", "3.pcap"]
                .iter()
                .map(|n| tmp.path().join(n)),
        )
        .unwrap();
        let mut got = vec![];
        while let Some((_, data, first)) = f.next_packet().unwrap() {
            got.push((u32::from_le_bytes(data.try_into().unwrap()), first));
        }
        assert_eq!(
            got.iter().map(|p| p.0).collect::<Vec<_>>(),
            [1, 2, 3, 3, 4, 5, 6, 7, 8, 9, 10, 10, 11]
        );
        assert_eq!(
            got.iter().filter(|p| p.1).map(|p| p.0).collect::<Vec<_>>(),
            [1, 9]
        );
        assert!(f.next_packet().unwrap().is_none(), "the end stays the end");
    }

    #[test]
    fn no_files_is_an_error() {
        assert!(Files::new([]).is_err());
    }
}
