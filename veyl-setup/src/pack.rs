//! The files inside Veyl Setup, as one deflate stream of entries: the name's
//! length (u16, little-endian), the name (UTF-8, folders split by `/`), the
//! data's length (u64, little-endian), then the data.
//!
//! build.rs packs with this file too, so both sides always agree.

use std::io::{self, Read, Write};

/// Whether a name from the payload may be written below the install folder:
/// plain parts split by `/`, nothing that climbs out or names a drive.
pub fn safe_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 260
        && name.split('/').all(|part| {
            !part.is_empty()
                && part != "."
                && part != ".."
                && !part.ends_with(['.', ' '])
                && !part.chars().any(|c| c.is_control() || "\\:*?\"<>|".contains(c))
        })
}

#[cfg_attr(not(test), allow(dead_code))]
pub fn pack(files: &[(String, Vec<u8>)]) -> io::Result<Vec<u8>> {
    let mut out = flate2::write::DeflateEncoder::new(Vec::new(), flate2::Compression::best());
    for (name, data) in files {
        if !safe_name(name) {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, format!("bad name {name}")));
        }
        out.write_all(&(name.len() as u16).to_le_bytes())?;
        out.write_all(name.as_bytes())?;
        out.write_all(&(data.len() as u64).to_le_bytes())?;
        out.write_all(data)?;
    }
    out.finish()
}

/// Reads the entries one at a time, so that a large file never has to fit in
/// memory twice.
pub struct Unpack<'a> {
    from: flate2::read::DeflateDecoder<&'a [u8]>,
    /// Bytes left in the entry being read.
    left: u64,
}

fn damaged() -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, "damaged")
}

impl<'a> Unpack<'a> {
    pub fn new(packed: &'a [u8]) -> Self {
        Self { from: flate2::read::DeflateDecoder::new(packed), left: 0 }
    }

    /// The next entry's name and size, or `None` at the end. What is left of
    /// the entry before is skipped.
    pub fn next_entry(&mut self) -> io::Result<Option<(String, u64)>> {
        if self.left > 0 {
            io::copy(&mut self.by_ref(), &mut io::sink())?;
        }
        let mut len = [0; 2];
        match self.from.read_exact(&mut len) {
            Ok(()) => {}
            Err(e) if e.kind() == io::ErrorKind::UnexpectedEof => return Ok(None),
            Err(e) => return Err(e),
        }
        let mut name = vec![0; u16::from_le_bytes(len) as usize];
        self.from.read_exact(&mut name).map_err(|_| damaged())?;
        let name = String::from_utf8(name).map_err(|_| damaged())?;
        if !safe_name(&name) {
            return Err(damaged());
        }
        let mut size = [0; 8];
        self.from.read_exact(&mut size).map_err(|_| damaged())?;
        self.left = u64::from_le_bytes(size);
        Ok(Some((name, self.left)))
    }
}

/// Reads the data of the current entry.
impl Read for Unpack<'_> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if self.left == 0 {
            return Ok(0);
        }
        let want = buf.len().min(self.left.min(usize::MAX as u64) as usize);
        let n = self.from.read(&mut buf[..want])?;
        if n == 0 {
            return Err(damaged());
        }
        self.left -= n as u64;
        Ok(n)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn files_come_back_as_they_went_in() {
        let files = vec![
            ("veyl.exe".to_string(), vec![1, 2, 3]),
            ("extension/manifest.json".to_string(), b"{}".to_vec()),
            ("empty.txt".to_string(), Vec::new()),
        ];
        let packed = pack(&files).unwrap();
        let mut unpack = Unpack::new(&packed);
        let mut got = Vec::new();
        while let Some((name, size)) = unpack.next_entry().unwrap() {
            let mut data = Vec::new();
            unpack.read_to_end(&mut data).unwrap();
            assert_eq!(data.len() as u64, size);
            got.push((name, data));
        }
        assert_eq!(got, files);
    }

    #[test]
    fn skipped_data_is_passed_over() {
        let files = vec![("a".into(), vec![9; 5000]), ("b".into(), vec![7])];
        let packed = pack(&files).unwrap();
        let mut unpack = Unpack::new(&packed);
        assert_eq!(unpack.next_entry().unwrap(), Some(("a".into(), 5000)));
        assert_eq!(unpack.next_entry().unwrap(), Some(("b".into(), 1)));
        assert_eq!(unpack.next_entry().unwrap(), None);
    }

    #[test]
    fn names_cannot_leave_the_folder() {
        for bad in
            ["", "..", "../x", "a/../b", "/x", "a//b", "C:x", "a\\b", "x.", "con ", "a/\u{0}"]
        {
            assert!(!safe_name(bad), "{bad:?}");
        }
        for good in ["veyl.exe", "extension/fonts/Sora.ttf", "START-HERE.txt", "a.b/c"] {
            assert!(safe_name(good), "{good:?}");
        }
    }

    #[test]
    fn a_cut_payload_is_damaged() {
        let packed = pack(&[("veyl.exe".into(), vec![5; 100_000])]).unwrap();
        let mut unpack = Unpack::new(&packed[..packed.len() / 2]);
        unpack.next_entry().unwrap();
        assert!(io::copy(&mut unpack, &mut io::sink()).is_err());
    }
}
