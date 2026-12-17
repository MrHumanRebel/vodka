//! Translation manifest framework adapted from ka1qux / Clancy.
//! Shared by the build script, offline checker and runtime. All admission
//! checks are independent of the files present in any previous release.
use std::{fs, path::Path};

pub const MANIFEST_FORMAT: u32 = 1;
pub const BODY_FORMAT: u32 = 5;
pub const PROFILES: [&str; 5] = ["nvidia", "amd", "amd-rdna2", "amd-rdna4", "amd-wine"];
pub const INPUTS: [&str; 6] = [
    "Cargo.toml",
    "build.rs",
    "translation_format.rs",
    "../../Cargo.toml",
    "../../Cargo.lock",
    "../../rust-toolchain.toml",
];

pub fn sources_digest(root: &Path) -> Result<[u8; 32], String> {
    fn walk(root: &Path, dir: &Path, names: &mut Vec<String>) -> Result<(), String> {
        for entry in fs::read_dir(dir).map_err(|e| e.to_string())? {
            let entry = entry.map_err(|e| e.to_string())?;
            let path = entry.path();
            let kind = entry.file_type().map_err(|e| e.to_string())?;
            if kind.is_dir() {
                walk(root, &path, names)?
            } else if kind.is_file() {
                let rel = path.strip_prefix(root).map_err(|e| e.to_string())?;
                names.push(rel.to_str().ok_or("non-UTF8 source path")?.replace('\\', "/"));
            } else {
                return Err(format!("ambiguous source {}", path.display()));
            }
        }
        Ok(())
    }
    let mut names = INPUTS.map(String::from).to_vec();
    walk(root, &root.join("src"), &mut names)?;
    names.sort_unstable();
    if names.windows(2).any(|p| p[0] == p[1]) {
        return Err("duplicate source path".into());
    }
    let mut h = blake3::Hasher::new();
    h.update(b"vodka translator sources\0");
    for name in names {
        let raw = fs::read(root.join(&name)).map_err(|e| format!("{name}: {e}"))?;
        let content: Vec<_> = raw
            .iter()
            .enumerate()
            .filter_map(|(i, &b)| (!(b == b'\r' && raw.get(i + 1) == Some(&b'\n'))).then_some(b))
            .collect();
        for bytes in [name.as_bytes(), &content] {
            h.update(&(bytes.len() as u64).to_le_bytes());
            h.update(bytes);
        }
    }
    Ok(*h.finalize().as_bytes())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Covered {
    Base,
    Quad,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Expected {
    Digest(u64),
    TranslationError,
}
impl Expected {
    fn parse(word: &str) -> Result<Self, String> {
        if word == "E" {
            return Ok(Self::TranslationError);
        }
        match u64::from_be_bytes(unhex(word)?) {
            0 | 1 => Err("reserved digest".into()),
            d => Ok(Self::Digest(d)),
        }
    }
    fn word(self) -> u64 {
        match self {
            Self::Digest(d) => d,
            Self::TranslationError => 1,
        }
    }
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Profile {
    pub name: String,
    pub signature: [u8; 16],
    pub settings: String,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    pub container: [u8; 32],
    pub base: Expected,
    pub quad: Option<Expected>,
}
#[derive(Debug, PartialEq, Eq)]
pub struct Manifest {
    pub sources: String,
    pub profiles: Vec<Profile>,
    pub programs: usize,
    packed: Vec<u8>,
    ids: Vec<[u8; 32]>,
}
pub fn hex(bytes: &[u8]) -> String {
    use std::fmt::Write;
    let mut text = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        write!(text, "{b:02x}").unwrap()
    }
    text
}
fn lower_hex(s: &str) -> bool {
    s.bytes().all(|b| b.is_ascii_digit() || matches!(b, b'a'..=b'f'))
}
pub fn unhex<const N: usize>(s: &str) -> Result<[u8; N], String> {
    if s.len() != 2 * N || !lower_hex(s) {
        return Err("invalid hex".into());
    }
    Ok(std::array::from_fn(|i| {
        u8::from_str_radix(&s[2 * i..2 * i + 2], 16).unwrap()
    }))
}
pub fn hash_text(text: &str) -> [u8; 32] {
    let mut hash = blake3::Hasher::new();
    hash.update(b"vodka translator settings\0");
    hash.update(text.as_bytes());
    *hash.finalize().as_bytes()
}
pub fn short(full: &[u8; 32]) -> u64 {
    u64::from_be_bytes(full[..8].try_into().unwrap())
}

pub fn parse_rows(text: &str) -> Result<Vec<Row>, String> {
    let mut rows = Vec::new();
    let mut last = None;
    if !text.ends_with('\n') {
        return Err("missing final LF".into());
    }
    for line in text.lines() {
        let (fields, full) = line.split_once(" # ").ok_or("missing full ID")?;
        let container = unhex(full)?;
        let mut fields = fields.split(' ');
        let id = u64::from_be_bytes(unhex(fields.next().unwrap())?);
        if short(&container) != id || last.is_some_and(|prev| id <= prev) {
            return Err("mismatched, duplicate or unsorted ID".into());
        }
        last = Some(id);
        let base = Expected::parse(fields.next().ok_or("missing digest")?)?;
        let quad = fields.next().map(Expected::parse).transpose()?;
        if fields.next().is_some() {
            return Err("trailing data".into());
        }
        rows.push(Row { container, base, quad });
    }
    if rows.is_empty() {
        return Err("empty table".into());
    }
    Ok(rows)
}

fn checksum(header: &str, packed: &[u8], ids: &[u8]) -> String {
    let mut h = blake3::Hasher::new();
    h.update(b"vodka translation table\0");
    h.update(header.as_bytes());
    h.update(packed);
    h.update(ids);
    h.finalize().to_hex().to_string()
}

/// Build the canonical text and packed columns together, without a prior manifest.
pub fn assemble(header: &str, files: &[String]) -> Result<(String, Vec<u8>, Vec<u8>), String> {
    if files.len() != PROFILES.len() {
        return Err("missing profile".into());
    }
    let columns = files.iter().map(|f| parse_rows(f)).collect::<Result<Vec<_>, _>>()?;
    let first = &columns[0];
    let count = u32::try_from(first.len()).map_err(|e| e.to_string())?;
    let mut packed = b"VTD1".to_vec();
    packed.extend((PROFILES.len() as u32).to_le_bytes());
    packed.extend(count.to_le_bytes());
    let mut ids = Vec::new();
    for r in first {
        packed.extend(short(&r.container).to_le_bytes());
        ids.extend(r.container);
    }
    for col in &columns {
        if col.len() != first.len() {
            return Err("unequal populations".into());
        }
        for (row, orig) in col.iter().zip(first) {
            if row.container != orig.container || row.quad.is_some() != orig.quad.is_some() {
                return Err("inconsistent program or quad".into());
            }
            packed.extend(row.base.word().to_le_bytes());
        }
    }
    packed.extend((first.iter().filter(|r| r.quad.is_some()).count() as u32).to_le_bytes());
    for (i, r) in first.iter().enumerate() {
        if r.quad.is_some() {
            packed.extend((i as u32).to_le_bytes());
            for col in &columns {
                packed.extend(col[i].quad.unwrap().word().to_le_bytes())
            }
        }
    }
    let text = format!("{header}table {}\n", checksum(header, &packed, &ids));
    Manifest::parse(&text, &packed, &ids)?;
    Ok((text, packed, ids))
}
pub fn pack(text: &str, files: &[String]) -> Result<(Vec<u8>, Vec<u8>), String> {
    let text = text.replace("\r\n", "\n");
    let (header, _) = text.rsplit_once("table ").ok_or("missing checksum")?;
    let (canonical, packed, ids) = assemble(header, files)?;
    if text != canonical {
        return Err("table checksum mismatch".into());
    }
    Ok((packed, ids))
}
pub fn read_directory(dir: &Path) -> Result<(String, Vec<u8>, Vec<u8>), String> {
    let read = |file: &str| fs::read_to_string(dir.join(file)).map_err(|e| format!("{file}: {e}"));
    let text = read("manifest.txt")?.replace("\r\n", "\n");
    let files = PROFILES
        .iter()
        .map(|p| read(&format!("{p}.digests")))
        .collect::<Result<Vec<_>, _>>()?;
    let (packed, ids) = pack(&text, &files)?;
    Ok((text, packed, ids))
}

const P: usize = PROFILES.len();
const QUAD_SIZE: usize = 4 + 8 * P;
fn word(bytes: &[u8]) -> u64 {
    u64::from_le_bytes(bytes[..8].try_into().unwrap())
}
fn index(bytes: &[u8]) -> usize {
    u32::from_le_bytes(bytes[..4].try_into().unwrap()) as usize
}
impl Manifest {
    pub fn parse(text: &str, packed: &[u8], ids: &[u8]) -> Result<Self, String> {
        let text = text.replace("\r\n", "\n");
        let (header, tail) = text.rsplit_once("table ").ok_or("missing table")?;
        if !header.ends_with('\n') || tail != format!("{}\n", checksum(header, packed, ids)) {
            return Err("table checksum mismatch".into());
        }
        let mut lines = header.lines();
        if lines.next() != Some(format!("format {MANIFEST_FORMAT}").as_str()) {
            return Err("unknown format".into());
        }
        let sources = lines
            .next()
            .and_then(|s| s.strip_prefix("sources "))
            .ok_or("missing sources")?;
        unhex::<32>(sources)?;
        let mut profiles = Vec::<Profile>::new();
        for name in PROFILES {
            let (sig, settings) = lines
                .next()
                .and_then(|line| line.strip_prefix(&format!("profile {name} ")))
                .and_then(|s| s.split_once(' '))
                .ok_or("missing or reordered profile")?;
            let data = settings.strip_prefix("settings=1 data=").ok_or("unknown settings")?;
            let signature = unhex::<16>(sig)?;
            if !data.starts_with("01000000")
                || data.len() % 2 != 0
                || !lower_hex(data)
                || hash_text(settings)[..16] != signature
                || profiles.iter().any(|p| p.signature == signature)
            {
                return Err("invalid or duplicate settings signature".into());
            }
            profiles.push(Profile {
                name: name.into(),
                signature,
                settings: settings.into(),
            });
        }
        let count = lines
            .next()
            .and_then(|s| s.strip_prefix("programs "))
            .ok_or("missing count")?;
        let n = count.parse::<u32>().map_err(|e| e.to_string())? as usize;
        if n == 0 || n.to_string() != count || lines.next().is_some() {
            return Err("invalid programs".into());
        }
        let qstart = n
            .checked_mul(8 * (1 + P))
            .and_then(|v| v.checked_add(16))
            .ok_or("size overflow")?;
        if n.checked_mul(32) != Some(ids.len())
            || packed.len() < qstart
            || &packed[..4] != b"VTD1"
            || index(&packed[4..]) != P
            || index(&packed[8..]) != n
        {
            return Err("bad table header".into());
        }
        let q = index(&packed[qstart - 4..]);
        if q > n || q.checked_mul(QUAD_SIZE).and_then(|size| qstart.checked_add(size)) != Some(packed.len()) {
            return Err("bad quad length".into());
        }
        let mut previous = None;
        let ids = ids
            .chunks_exact(32)
            .enumerate()
            .map(|(i, bytes)| {
                let full: [u8; 32] = bytes.try_into().unwrap();
                let id = short(&full);
                if previous.is_some_and(|last| id <= last) || word(&packed[12 + i * 8..]) != id {
                    return Err("bad packed ID");
                }
                previous = Some(id);
                Ok(full)
            })
            .collect::<Result<Vec<_>, _>>()?;
        let mut successes = [false; P];
        for (i, cell) in packed[12 + 8 * n..qstart - 4].chunks_exact(8).enumerate() {
            if word(cell) == 0 {
                return Err("empty base cell".into());
            }
            successes[i / n] |= word(cell) > 1;
        }
        let mut last = None;
        for record in packed[qstart..].chunks_exact(QUAD_SIZE) {
            let i = index(record);
            if i >= n || last.is_some_and(|prev| i <= prev) {
                return Err("invalid quad index".into());
            }
            last = Some(i);
            for (p, cell) in record[4..].chunks_exact(8).enumerate() {
                if word(cell) == 0 {
                    return Err("empty quad cell".into());
                }
                successes[p] |= word(cell) > 1;
            }
        }
        if successes.contains(&false) {
            return Err("profile has no successful translations".into());
        }
        Ok(Self {
            sources: sources.into(),
            profiles,
            programs: n,
            packed: packed.to_vec(),
            ids,
        })
    }
    pub fn profile_for(&self, sources: &str, s: &[u8; 16], text: &str) -> Option<u16> {
        if self.sources != sources {
            return None;
        }
        self.profiles
            .iter()
            .position(|p| p.signature == *s && p.settings == text)
            .map(|n| n as u16)
    }
    pub fn ids(&self) -> &[[u8; 32]] {
        &self.ids
    }
    pub fn expected(&self, profile: u16, container: &[u8; 32], v: Covered) -> Option<Expected> {
        let p = usize::from(profile);
        if p >= P {
            return None;
        }
        let i = self.ids.binary_search(container).ok()?;
        let n = self.ids.len();
        let value = match v {
            Covered::Base => word(&self.packed[12 + 8 * (n * (1 + p) + i)..]),
            Covered::Quad => {
                let rows = &self.packed[16 + 8 * n * (1 + P)..];
                let mut lo = 0;
                let mut hi = rows.len() / QUAD_SIZE;
                while lo < hi {
                    let mid = (lo + hi) / 2;
                    if index(&rows[mid * QUAD_SIZE..]) < i {
                        lo = mid + 1
                    } else {
                        hi = mid
                    }
                }
                let record = rows.get(lo * QUAD_SIZE..(lo + 1) * QUAD_SIZE)?;
                if index(record) != i {
                    return None;
                }
                word(&record[4 + p * 8..])
            }
        };
        Some(if value == 1 {
            Expected::TranslationError
        } else {
            Expected::Digest(value)
        })
    }
}
