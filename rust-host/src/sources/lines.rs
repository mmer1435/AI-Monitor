//! Read exactly one file snapshot. Large, opaque JSON strings are replaced
//! by empty strings, never a truncated command, ID, answer or approval.
use super::{Fold, V};
use std::{
    fs::File,
    io::{self, BufRead, BufReader, Read, Seek, SeekFrom},
    sync::atomic::{AtomicBool, Ordering},
};
const CHUNK: usize = 64 * 1024;
const NORMAL: usize = 2 * 1024 * 1024;
pub(super) fn check(stop: &AtomicBool) -> io::Result<()> {
    if stop.load(Ordering::Relaxed) {
        Err(io::Error::other("cancelled"))
    } else {
        Ok(())
    }
}
fn invalid() -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, "incomplete or invalid source")
}
#[derive(Default)]
struct Record {
    buf: Vec<u8>,
    project: bool,
    start: Option<usize>,
    escaped: bool,
    discard: bool,
}
impl Record {
    fn append(&mut self, part: &[u8]) -> io::Result<()> {
        if !self.project && self.buf.len() + part.len() <= NORMAL {
            self.buf.extend_from_slice(part);
            return Ok(());
        }
        if !self.project {
            self.project = true;
            let old = std::mem::take(&mut self.buf);
            self.append(&old)?;
        }
        for &c in part {
            if let Some(start) = self.start {
                if c == b'"' && !self.escaped {
                    self.start = None;
                    self.discard = false;
                    self.buf.push(c);
                    continue;
                }
                self.escaped = c == b'\\' && !self.escaped;
                if !self.discard {
                    if self.buf.len() - start >= CHUNK {
                        self.buf.truncate(start);
                        self.discard = true
                    } else {
                        self.buf.push(c)
                    }
                }
            } else {
                self.buf.push(c);
                if c == b'"' {
                    self.start = Some(self.buf.len());
                    self.escaped = false
                }
            }
        }
        // Cap retained structure, not the number of bytes streamed from disk.
        if self.buf.len() > NORMAL * 8 {
            return Err(invalid());
        }
        Ok(())
    }
    fn finish(&mut self) -> io::Result<Option<V>> {
        if self.buf.iter().all(u8::is_ascii_whitespace) {
            return Ok(None);
        }
        let val = serde_json::from_slice::<V>(&self.buf).map_err(|_| invalid())?;
        if !val.is_object() {
            return Err(invalid());
        }
        Ok(Some(val))
    }
}
fn jsonl<R: BufRead, D: Fold>(
    mut reader: R,
    fold: &mut D,
    mtime: i64,
    stop: &AtomicBool,
    framed: bool,
) -> io::Result<(u64, u64)> {
    let mut bytes = 0;
    let mut committed = 0;
    let mut rec = Record::default();
    loop {
        check(stop)?;
        let data = reader.fill_buf()?;
        if data.is_empty() {
            // A complete JSON object may end without LF. A partial one is retried
            // at its original byte offset unless inside a verified frame.
            if !rec.buf.is_empty() {
                match rec.finish() {
                    Ok(v) => {
                        if let Some(v) = v {
                            fold.apply(&v, mtime)
                        }
                        committed = bytes
                    }
                    Err(e) if framed => return Err(e),
                    _ => {}
                }
            }
            break;
        }
        let end = data.iter().position(|b| *b == b'\n');
        let len = end.map_or(data.len(), |i| i + 1);
        rec.append(&data[..len])?;
        reader.consume(len);
        bytes += len as u64;
        if end.is_some() {
            if let Some(v) = rec.finish()? {
                fold.apply(&v, mtime)
            }
            if rec.project || rec.buf.capacity() > CHUNK {
                rec = Record::default()
            } else {
                rec.buf.clear()
            }
            committed = bytes;
            if fold.excluded() && !framed {
                break;
            }
        }
    }
    Ok((committed, bytes))
}
fn read_arr<const N: usize>(stream: &mut impl Read) -> io::Result<[u8; N]> {
    let mut buf = [0; N];
    stream.read_exact(&mut buf)?;
    Ok(buf)
}
/// Validate block lengths rather than searching for embedded magic. This
/// distinguishes an incomplete append from a corrupt frame before decoding.
fn frame<R: Read + Seek>(
    stream: &mut R,
    start: u64,
    len: u64,
    stop: &AtomicBool,
) -> io::Result<Option<u64>> {
    if len - start < 5 {
        return Ok(None);
    }
    let head = read_arr::<5>(stream)?;
    if head[..4] != [40, 181, 47, 253] || head[4] & 8 != 0 {
        return Err(invalid());
    }
    let f = head[4];
    let single = f & 32 != 0;
    let extra = usize::from(!single)
        + [0, 1, 2, 4][usize::from(f & 3)]
        + [usize::from(single), 2, 4, 8][usize::from(f >> 6)];
    let mut pos = start + 5 + extra as u64;
    if pos > len {
        return Ok(None);
    }
    let mut ext = [0u8; 16];
    stream.read_exact(&mut ext[..extra])?;
    let win = if single {
        let bytes = [1, 2, 4, 8][usize::from(f >> 6)];
        let mut b = [0; 8];
        b[..bytes].copy_from_slice(&ext[extra - bytes..extra]);
        u64::from_le_bytes(b).saturating_add(if bytes == 2 { 256 } else { 0 })
    } else {
        let base = 1u64 << (10 + (ext[0] >> 3));
        base + (base >> 3) * u64::from(ext[0] & 7)
    };
    if win > 100 * 1024 * 1024 {
        return Err(invalid());
    }
    loop {
        check(stop)?;
        if pos + 3 > len {
            return Ok(None);
        }
        let [a, b, c] = read_arr::<3>(stream)?;
        let bl = u32::from_le_bytes([a, b, c, 0]);
        let kind = (bl >> 1) & 3;
        let size = bl >> 3;
        if kind == 3 || size > 131072 {
            return Err(invalid());
        }
        let bytes = if kind == 1 { 1 } else { size as u64 };
        pos += 3 + bytes;
        if pos > len {
            return Ok(None);
        }
        if bl & 1 != 0 {
            if f & 4 != 0 {
                pos += 4
            }
            return Ok((pos <= len).then_some(pos));
        }
        stream.seek_relative(bytes as i64)?;
    }
}
pub(super) fn scan<D: Fold>(
    file: &mut File,
    start: u64,
    size: u64,
    mtime: i64,
    dsh: bool,
    fold: &mut D,
    stop: &AtomicBool,
) -> io::Result<u64> {
    if fold.excluded() {
        return Ok(start);
    }
    file.seek(SeekFrom::Start(start))?;
    let mut src = BufReader::with_capacity(CHUNK, file);
    if !dsh {
        let (offset, total) = jsonl(src.take(size - start), fold, mtime, stop, false)?;
        if total != size - start && !fold.excluded() {
            return Err(invalid());
        }
        return Ok(start + offset);
    }
    let mut pos = start;
    while pos < size && !fold.excluded() {
        let Some(end) = frame(&mut src, pos, size, stop)? else {
            break;
        };
        src.seek(SeekFrom::Start(pos))?;
        let mut stream = ruzstd::decoding::StreamingDecoder::new(src.by_ref().take(end - pos))
            .map_err(|_| invalid())?;
        let (_, total) = jsonl(
            BufReader::with_capacity(CHUNK, &mut stream),
            fold,
            mtime,
            stop,
            true,
        )?;
        let (input, decoder) = stream.into_parts();
        if !decoder.is_finished()
            || input.limit() != 0
            || decoder.content_size() != 0 && decoder.content_size() != total
            || decoder
                .get_checksum_from_data()
                .is_some_and(|sum| Some(sum) != decoder.get_calculated_checksum())
        {
            return Err(invalid());
        }
        pos = end;
    }
    Ok(pos)
}
