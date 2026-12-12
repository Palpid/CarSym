//! A small streaming tar reader: ustar, GNU long names (`L`) and pax headers (`x`).
//! It never seeks and never stores file data.

use std::io::{self, Read};

#[derive(Debug, thiserror::Error)]
pub enum TarError {
    #[error("I/O error: {0}")]
    Io(#[from] io::Error),
    #[error("truncated archive")]
    Truncated,
    #[error("bad header checksum at offset {0}")]
    Checksum(u64),
    #[error("bad number in header at offset {0}")]
    Number(u64),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TarEntryKind {
    File,
    Directory,
    Other,
}

#[derive(Debug, Clone)]
pub struct TarEntry {
    pub path: String,
    pub size: u64,
    pub kind: TarEntryKind,
}

pub struct TarReader<R> {
    source: R,
    offset: u64,
    /// Bytes of the current entry's data not yet read.
    remaining: u64,
    padding: u64,
}

impl<R: Read> TarReader<R> {
    pub fn new(source: R) -> Self {
        Self {
            source,
            offset: 0,
            remaining: 0,
            padding: 0,
        }
    }

    fn fill(&mut self, buf: &mut [u8]) -> Result<bool, TarError> {
        let mut done = 0;
        while done < buf.len() {
            let n = self.source.read(&mut buf[done..])?;
            if n == 0 {
                return if done == 0 {
                    Ok(false)
                } else {
                    Err(TarError::Truncated)
                };
            }
            done += n;
        }
        self.offset += buf.len() as u64;
        Ok(true)
    }

    /// Reads data of the current entry; returns 0 at its end.
    pub fn read_data(&mut self, buf: &mut [u8]) -> Result<usize, TarError> {
        let want = buf
            .len()
            .min(usize::try_from(self.remaining).unwrap_or(usize::MAX));
        if want == 0 {
            return Ok(0);
        }
        let n = self.source.read(&mut buf[..want])?;
        if n == 0 {
            return Err(TarError::Truncated);
        }
        self.remaining -= n as u64;
        self.offset += n as u64;
        Ok(n)
    }

    pub fn skip_data(&mut self) -> Result<(), TarError> {
        let mut buffer = [0u8; 8192];
        while self.read_data(&mut buffer)? != 0 {}
        Ok(())
    }

    fn finish_entry(&mut self) -> Result<(), TarError> {
        self.skip_data()?;
        let mut padding = vec![0u8; usize::try_from(self.padding).unwrap_or(0)];
        self.padding = 0;
        if !padding.is_empty() {
            self.fill(&mut padding)?;
        }
        Ok(())
    }

    fn read_all(&mut self) -> Result<Vec<u8>, TarError> {
        let mut data = Vec::new();
        let mut buffer = [0u8; 8192];
        loop {
            let n = self.read_data(&mut buffer)?;
            if n == 0 {
                return Ok(data);
            }
            data.extend_from_slice(&buffer[..n]);
        }
    }

    /// The next entry, or `None` at the end-of-archive marker. The data of a
    /// regular file is read with [`read_data`](Self::read_data) before calling
    /// this again.
    pub fn next_entry(&mut self) -> Result<Option<TarEntry>, TarError> {
        let mut long_name: Option<String> = None;
        let mut pax_path: Option<String> = None;
        let mut pax_size: Option<u64> = None;
        loop {
            self.finish_entry()?;
            let mut header = [0u8; 512];
            let start = self.offset;
            if !self.fill(&mut header)? || header.iter().all(|b| *b == 0) {
                return Ok(None);
            }
            let stored = parse_number(&header[148..156]).ok_or(TarError::Number(start))?;
            let sum: u64 = header
                .iter()
                .enumerate()
                .map(|(i, b)| {
                    if (148..156).contains(&i) {
                        32
                    } else {
                        u64::from(*b)
                    }
                })
                .sum();
            if stored != sum {
                return Err(TarError::Checksum(start));
            }
            let mut size = parse_number(&header[124..136]).ok_or(TarError::Number(start))?;
            let flag = header[156];
            let mut name = text(&header[0..100]);
            if &header[257..262] == b"ustar" {
                let prefix = text(&header[345..500]);
                if !prefix.is_empty() {
                    name = format!("{prefix}/{name}");
                }
            }
            self.remaining = size;
            self.padding = (512 - size % 512) % 512;
            match flag {
                b'L' => {
                    long_name = Some(text(&self.read_all()?));
                    continue;
                }
                b'x' => {
                    for (key, value) in pax_records(&self.read_all()?) {
                        match key.as_str() {
                            "path" => pax_path = Some(value),
                            "size" => pax_size = value.parse().ok(),
                            _ => {}
                        }
                    }
                    continue;
                }
                b'g' => continue,
                _ => {}
            }
            if let Some(real) = pax_size.take().filter(|_| matches!(flag, b'0' | 0)) {
                // A pax size overrides the header size for this entry.
                let extra = real.saturating_sub(size);
                self.remaining += extra;
                size = real;
                self.padding = (512 - size % 512) % 512;
            }
            let path = pax_path.take().or(long_name.take()).unwrap_or(name);
            let kind = match flag {
                b'0' | 0 | b'7' => TarEntryKind::File,
                b'5' => TarEntryKind::Directory,
                _ => TarEntryKind::Other,
            };
            return Ok(Some(TarEntry { path, size, kind }));
        }
    }
}

fn text(field: &[u8]) -> String {
    let end = field.iter().position(|b| *b == 0).unwrap_or(field.len());
    String::from_utf8_lossy(&field[..end]).into_owned()
}

/// Octal text, or the GNU base-256 form when the top bit is set.
fn parse_number(field: &[u8]) -> Option<u64> {
    if field.first().is_some_and(|b| b & 0x80 != 0) {
        let mut value = u64::from(field[0] & 0x7f);
        for byte in &field[1..] {
            value = value.checked_mul(256)?.checked_add(u64::from(*byte))?;
        }
        return Some(value);
    }
    let digits: String = field
        .iter()
        .take_while(|b| **b != 0)
        .map(|b| char::from(*b))
        .filter(|c| !c.is_whitespace())
        .collect();
    if digits.is_empty() {
        Some(0)
    } else {
        u64::from_str_radix(&digits, 8).ok()
    }
}

/// `"<len> key=value\n"` records of a pax extended header.
fn pax_records(data: &[u8]) -> Vec<(String, String)> {
    let mut records = Vec::new();
    let mut rest = data;
    while let Some(space) = rest.iter().position(|b| *b == b' ') {
        let Ok(len) = String::from_utf8_lossy(&rest[..space]).parse::<usize>() else {
            break;
        };
        if len <= space + 1 || len > rest.len() {
            break;
        }
        let body = String::from_utf8_lossy(&rest[space + 1..len - 1]).into_owned();
        if let Some((key, value)) = body.split_once('=') {
            records.push((key.to_string(), value.to_string()));
        }
        rest = &rest[len..];
    }
    records
}
