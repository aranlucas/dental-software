//! Bounded reader for a native single-frame DICOM Part 10 subset.
//! Read top-level values by borrowing the file. Defined-length sequences
//! need no allocation or recursive decoding. Encapsulation is unsupported.
use super::*;
use std::collections::BTreeMap;
pub(super) const PIXELS: u32 = 0x7fe00010;
const EXPLICIT: &str = "1.2.840.10008.1.2.1";
const IMPLICIT: &str = "1.2.840.10008.1.2";
const MAX_ELEMENTS: usize = 8192;
struct Element<'a> {
    vr: Option<&'a [u8]>,
    bytes: &'a [u8],
}
pub(super) struct File<'a> {
    values: BTreeMap<u32, Element<'a>>,
    pub(super) explicit: bool,
}
struct Reader<'a> {
    rest: &'a [u8],
    explicit: bool,
}
fn invalid() -> ApiError {
    bad("Invalid or truncated DICOM data. Check the original file.")
}
impl<'a> Reader<'a> {
    fn read(&mut self, n: usize) -> ApiResult<&'a [u8]> {
        let (value, rest) = self.rest.split_at_checked(n).ok_or_else(invalid)?;
        self.rest = rest;
        Ok(value)
    }
    fn short(&mut self) -> ApiResult<u16> {
        Ok(u16::from_le_bytes(
            self.read(2)?.try_into().map_err(|_| invalid())?,
        ))
    }
    fn long(&mut self) -> ApiResult<u32> {
        Ok(u32::from_le_bytes(
            self.read(4)?.try_into().map_err(|_| invalid())?,
        ))
    }
    fn entry(&mut self) -> ApiResult<(u32, Element<'a>)> {
        let group = u32::from(self.short()?);
        if group == 0xfffe {
            return Err(bad("Unexpected DICOM item at top level."));
        }
        let tag = (group << 16) | u32::from(self.short()?);
        let (vr, length) = if self.explicit {
            let code = self.read(2)?;
            let n = match code {
                b"AE" | b"AS" | b"AT" | b"CS" | b"DA" | b"DS" | b"DT" | b"FL" | b"FD" | b"IS"
                | b"LO" | b"LT" | b"PN" | b"SH" | b"SL" | b"SS" | b"ST" | b"TM" | b"UI" | b"UL"
                | b"US" => u32::from(self.short()?),
                b"OB" | b"OD" | b"OF" | b"OL" | b"OV" | b"OW" | b"SQ" | b"SV" | b"UC" | b"UN"
                | b"UR" | b"UT" | b"UV" => {
                    if self.short()? != 0 {
                        return Err(invalid());
                    }
                    self.long()?
                }
                _ => return Err(bad("Unsupported DICOM value representation.")),
            };
            (Some(code), n)
        } else {
            (None, self.long()?)
        };
        if length == u32::MAX {
            return Err(bad(
                "Use a file with defined-length values and uncompressed pixels.",
            ));
        }
        if length % 2 != 0 {
            return Err(invalid());
        }
        Ok((
            tag,
            Element {
                vr,
                bytes: self.read(length as usize)?,
            },
        ))
    }
}
impl<'a> File<'a> {
    pub(super) fn read(bytes: &'a [u8]) -> ApiResult<Self> {
        let mut r = Reader {
            rest: bytes,
            explicit: true,
        };
        r.read(128)?;
        if r.read(4)? != b"DICM" {
            return Err(bad("Choose a Part 10 file with the DICM prefix."));
        }
        let (first, group) = r.entry()?;
        if first != 0x00020000 || group.vr != Some(b"UL") {
            return Err(bad("File meta information group length required."));
        }
        let n = u32::from_le_bytes(group.bytes.try_into().map_err(|_| invalid())?) as usize;
        let mut header = Reader {
            rest: r.read(n)?,
            explicit: true,
        };
        let mut file = Self {
            values: BTreeMap::new(),
            explicit: true,
        };
        let mut last = first;
        while !header.rest.is_empty() {
            let (tag, v) = header.entry()?;
            if tag >> 16 != 2 || tag <= last || file.values.len() >= MAX_ELEMENTS {
                return Err(invalid());
            }
            file.values.insert(tag, v);
            last = tag;
        }
        if !matches!(file.value(0x00020001,b"OB")?,[_,v] if v&1==1) {
            return Err(bad("Use version 1 compatible DICOM file metadata."));
        }
        file.uid(0x00020012)?;
        file.explicit = match file.uid(0x00020010)? {
            EXPLICIT => true,
            IMPLICIT => false,
            _ => {
                return Err(bad(
                    "Only uncompressed little-endian DICOM transfer syntaxes are supported.",
                ));
            }
        };
        r.explicit = file.explicit;
        while !r.rest.is_empty() {
            let (tag, v) = r.entry()?;
            if tag >> 16 <= 2 || tag <= last || file.values.len() >= MAX_ELEMENTS {
                return Err(bad("Too many, unordered or duplicate DICOM elements."));
            }
            file.values.insert(tag, v);
            last = tag;
        }
        if file.uid(0x00020002)? != file.uid(0x00080016)?
            || file.uid(0x00020003)? != file.uid(0x00080018)?
        {
            return Err(bad("File meta information and image identifiers disagree."));
        }
        Ok(file)
    }
    pub(super) fn has(&self, tag: u32) -> bool {
        self.values.contains_key(&tag)
    }
    fn value(&self, tag: u32, expected: &[u8]) -> ApiResult<&'a [u8]> {
        let value = self.values.get(&tag).ok_or_else(|| {
            bad(&format!(
                "Missing DICOM field ({:04X},{:04X}).",
                tag >> 16,
                tag & 65535
            ))
        })?;
        if value.vr.is_some_and(|v| v != expected) {
            return Err(bad("DICOM field has the wrong value representation."));
        }
        Ok(value.bytes)
    }
    pub(super) fn short(&self, tag: u32) -> ApiResult<u16> {
        Ok(u16::from_le_bytes(
            self.value(tag, b"US")?.try_into().map_err(|_| invalid())?,
        ))
    }
    pub(super) fn string(&self, tag: u32, vr: &[u8]) -> ApiResult<&'a str> {
        let bytes = self.value(tag, vr)?;
        if bytes.len() > 1024 {
            return Err(bad("DICOM text field exceeds the supported length."));
        }
        let s = std::str::from_utf8(bytes)
            .map_err(|_| bad("Choose a DICOM file with UTF-8 or ASCII labels."))?;
        if s.chars().any(char::is_control) {
            return Err(invalid());
        }
        Ok(s.trim_matches(' '))
    }
    pub(super) fn optional(&self, tag: u32, vr: &[u8]) -> ApiResult<&'a str> {
        if !self.has(tag) {
            return Ok("");
        }
        self.string(tag, vr)
    }
    pub(super) fn uid(&self, tag: u32) -> ApiResult<&'a str> {
        let bytes = self.value(tag, b"UI")?;
        let id = std::str::from_utf8(bytes.strip_suffix(&[0]).unwrap_or(bytes))
            .map_err(|_| invalid())?;
        if bytes.len() > 64
            || !id.contains('.')
            || id.split('.').any(|s| {
                s.is_empty()
                    || s.len() > 1 && s.starts_with('0')
                    || !s.bytes().all(|c| c.is_ascii_digit())
            })
        {
            return Err(bad(
                "Check DICOM UIDs. Use numeric components and dots only.",
            ));
        }
        Ok(id)
    }
    pub(super) fn pixels(&self, bits: u16) -> ApiResult<&'a [u8]> {
        let vr = if bits == 8
            && self
                .values
                .get(&PIXELS)
                .is_some_and(|e| e.vr == Some(b"OB"))
        {
            b"OB"
        } else {
            b"OW"
        };
        self.value(PIXELS, vr)
    }
}
