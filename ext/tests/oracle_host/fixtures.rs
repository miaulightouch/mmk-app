//! What the tests put on disk: extension folders and zips made by hand (a zip writer that can name an entry anything
//! and repeat a name, which the `zip` crate's writer will not), the folders around them, and a listing of the result.

use std::path::{Path, PathBuf};

pub fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

fn crc32(data: &[u8]) -> u32 {
    let mut c = !0u32;
    for &b in data {
        c ^= b as u32;
        for _ in 0..8 {
            c = if c & 1 == 1 {
                (c >> 1) ^ 0xEDB8_8320
            } else {
                c >> 1
            };
        }
    }
    !c
}

/// A zip entry: its name as stored, its bytes (none for a folder: a name ending in `/`), and a wrong checksum if asked.
#[derive(Clone, Debug)]
pub struct ZEntry {
    pub name: String,
    pub data: Vec<u8>,
    pub bad_crc: bool,
}

impl ZEntry {
    pub fn file(name: &str, data: &[u8]) -> ZEntry {
        ZEntry {
            name: name.into(),
            data: data.to_vec(),
            bad_crc: false,
        }
    }
}

/// A zip of stored (not compressed) entries, in this order, with exactly these names.
pub fn raw_zip(entries: &[ZEntry]) -> Vec<u8> {
    let mut out = vec![];
    let mut central = vec![];
    let le16 = |o: &mut Vec<u8>, v: u16| o.extend_from_slice(&v.to_le_bytes());
    let le32 = |o: &mut Vec<u8>, v: u32| o.extend_from_slice(&v.to_le_bytes());
    for e in entries {
        let offset = out.len() as u32;
        let crc = crc32(&e.data) ^ if e.bad_crc { 0xdead_beef } else { 0 };
        let name = e.name.as_bytes();
        // Local header.
        le32(&mut out, 0x0403_4b50);
        le16(&mut out, 20);
        le16(&mut out, 0x0800);
        le16(&mut out, 0);
        le16(&mut out, 0);
        le16(&mut out, 0x21);
        le32(&mut out, crc);
        le32(&mut out, e.data.len() as u32);
        le32(&mut out, e.data.len() as u32);
        le16(&mut out, name.len() as u16);
        le16(&mut out, 0);
        out.extend_from_slice(name);
        out.extend_from_slice(&e.data);
        // Central directory entry.
        le32(&mut central, 0x0201_4b50);
        le16(&mut central, 20);
        le16(&mut central, 20);
        le16(&mut central, 0x0800);
        le16(&mut central, 0);
        le16(&mut central, 0);
        le16(&mut central, 0x21);
        le32(&mut central, crc);
        le32(&mut central, e.data.len() as u32);
        le32(&mut central, e.data.len() as u32);
        le16(&mut central, name.len() as u16);
        le16(&mut central, 0);
        le16(&mut central, 0);
        le16(&mut central, 0);
        le16(&mut central, 0);
        le32(&mut central, 0);
        le32(&mut central, offset);
        central.extend_from_slice(name);
    }
    let cd_at = out.len() as u32;
    out.extend_from_slice(&central);
    le32(&mut out, 0x0605_4b50);
    le16(&mut out, 0);
    le16(&mut out, 0);
    le16(&mut out, entries.len() as u16);
    le16(&mut out, entries.len() as u16);
    le32(&mut out, central.len() as u32);
    le32(&mut out, cd_at);
    le16(&mut out, 0);
    out
}

/// Bytes of a file in a fixture: given, or the test backend's library.
#[derive(Clone, Debug)]
pub enum Data {
    Bytes(Vec<u8>),
    /// The backend library built with these cargo features.
    Lib(Vec<&'static str>),
}

impl Data {
    fn bytes(&self) -> Vec<u8> {
        match self {
            Data::Bytes(b) => b.clone(),
            Data::Lib(f) => std::fs::read(mmk_testkit::ext::backend(f)).expect("read the backend"),
        }
    }
}

#[derive(Clone, Debug)]
pub struct ZSpec {
    pub name: String,
    pub data: Data,
    pub bad_crc: bool,
}

#[derive(Clone, Debug)]
pub enum Entry {
    /// A folder: its files by path (with `/`), and folders with nothing in them. `Lib` files are named by the library
    /// file name of the string.
    Folder {
        files: Vec<(String, Data)>,
        dirs: Vec<String>,
    },
    /// A zip of these entries.
    Zip(Vec<ZSpec>),
    /// A plain file (or a zip that is not one).
    File(Vec<u8>),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ExtRoot {
    Dir,
    Missing,
    IsFile,
}

/// Where the unpack folder is, from the extensions folder `ext` and the test's `root`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum UnpackAt {
    Sibling,
    SiblingExisting,
    InsideSub,
    InsideExisting,
    SameAsExt,
    /// `ext/../unpack`: outside, but lexically starting with `ext`.
    Dotdot,
    /// The test's root, which holds `ext`.
    Parent,
    /// `via/../ext/sub`, which exists: it is inside only by where it leads.
    ViaExisting,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum DataAt {
    Missing,
    Existing,
    IsFile,
}

/// Everything a load starts from.
#[derive(Clone, Debug)]
pub struct Scenario {
    pub entries: Vec<(String, Entry)>,
    pub ext_root: ExtRoot,
    /// The extensions folder is named `via/../ext` (so that the name and the real path differ).
    pub via: bool,
    pub unpack: UnpackAt,
    pub data: DataAt,
    pub langs: Vec<String>,
    pub off: Vec<String>,
    pub app: String,
    pub order: (Vec<String>, Vec<String>),
    /// `(extension id, script)`: written to `<data>/<id>/script.txt` before the load.
    pub scripts: Vec<(String, String)>,
}

pub struct Paths {
    pub extensions: PathBuf,
    pub unpack: PathBuf,
    pub data: PathBuf,
}

fn write(path: &Path, bytes: &[u8]) {
    std::fs::create_dir_all(path.parent().expect("a file has a folder")).expect("create folder");
    std::fs::write(path, bytes).expect("write file");
}

fn lib_name(name: &str) -> String {
    libloading::library_filename(name)
        .to_string_lossy()
        .into_owned()
}

pub fn zip_bytes(spec: &[ZSpec]) -> Vec<u8> {
    let entries: Vec<ZEntry> = spec
        .iter()
        .map(|z| ZEntry {
            name: z.name.clone(),
            data: z.data.bytes(),
            bad_crc: z.bad_crc,
        })
        .collect();
    raw_zip(&entries)
}

/// Makes the folders of `sc` under `root` (which exists and is empty).
pub fn materialise(sc: &Scenario, root: &Path) -> Paths {
    let ext = root.join("ext");
    // What the host is told; the folder is `ext` all the same.
    let named = if sc.via {
        std::fs::create_dir_all(root.join("via")).expect("create a folder");
        root.join("via").join("..").join("ext")
    } else {
        ext.clone()
    };
    match sc.ext_root {
        ExtRoot::Missing => {}
        ExtRoot::IsFile => write(&ext, b"not a folder"),
        ExtRoot::Dir => {
            std::fs::create_dir_all(&ext).expect("create the extensions folder");
            for (name, entry) in &sc.entries {
                let p = ext.join(name);
                match entry {
                    Entry::Folder { files, dirs } => {
                        std::fs::create_dir_all(&p).expect("create folder");
                        for (path, data) in files {
                            // A library goes by the name the host looks for.
                            let at = match data {
                                Data::Lib(_) => {
                                    let (dir, name) = path.rsplit_once('/').unwrap_or(("", path));
                                    let file = lib_name(name);
                                    if dir.is_empty() {
                                        file
                                    } else {
                                        format!("{dir}/{file}")
                                    }
                                }
                                Data::Bytes(_) => path.clone(),
                            };
                            write(&p.join(at), &data.bytes());
                        }
                        for d in dirs {
                            std::fs::create_dir_all(p.join(d)).expect("create folder");
                        }
                    }
                    Entry::Zip(spec) => {
                        let spec: Vec<ZSpec> = spec
                            .iter()
                            .map(|z| match &z.data {
                                Data::Lib(_) => ZSpec {
                                    name: lib_name(&z.name),
                                    ..z.clone()
                                },
                                Data::Bytes(_) => z.clone(),
                            })
                            .collect();
                        write(&p, &zip_bytes(&spec));
                    }
                    Entry::File(b) => write(&p, b),
                }
            }
        }
    }
    let unpack = match sc.unpack {
        UnpackAt::Sibling | UnpackAt::SiblingExisting => root.join("unpack"),
        UnpackAt::InsideSub | UnpackAt::InsideExisting => named.join("sub"),
        UnpackAt::SameAsExt => named.clone(),
        UnpackAt::Dotdot => named.join("..").join("unpack"),
        UnpackAt::Parent => root.to_path_buf(),
        UnpackAt::ViaExisting => {
            std::fs::create_dir_all(root.join("via")).expect("create a folder");
            if sc.ext_root == ExtRoot::Dir {
                std::fs::create_dir_all(ext.join("sub")).expect("create a folder");
            }
            root.join("via").join("..").join("ext").join("sub")
        }
    };
    if matches!(
        sc.unpack,
        UnpackAt::SiblingExisting | UnpackAt::InsideExisting
    ) && sc.ext_root == ExtRoot::Dir
    {
        write(&unpack.join("old.txt"), b"left alone");
    }
    let data = root.join("data");
    match sc.data {
        DataAt::Missing => {}
        DataAt::Existing => std::fs::create_dir_all(&data).expect("create the data folder"),
        DataAt::IsFile => write(&data, b"not a folder"),
    }
    for (id, script) in &sc.scripts {
        if sc.data != DataAt::IsFile {
            write(&data.join(id).join("script.txt"), script.as_bytes());
        }
    }
    Paths {
        extensions: named,
        unpack,
        data,
    }
}

fn fnv(b: &[u8]) -> u64 {
    b.iter().fold(0xcbf2_9ce4_8422_2325, |h, x| {
        (h ^ *x as u64).wrapping_mul(0x0100_0000_01b3)
    })
}

/// Every file and folder under `root`, sorted, with a length and a hash of each file's bytes.
pub fn snapshot(root: &Path) -> Vec<String> {
    fn walk(dir: &Path, root: &Path, out: &mut Vec<String>) {
        let Ok(rd) = std::fs::read_dir(dir) else {
            return;
        };
        let mut v: Vec<_> = rd.flatten().map(|e| e.path()).collect();
        v.sort();
        for p in v {
            let rel = p.strip_prefix(root).unwrap().display().to_string();
            let md = std::fs::symlink_metadata(&p).unwrap();
            if md.is_dir() {
                out.push(format!("D {rel}"));
                walk(&p, root, out);
            } else if md.file_type().is_symlink() {
                out.push(format!("L {rel}"));
            } else if p.file_name().is_some_and(|n| n == "trace.txt") {
                // The backend's trace holds the folders' names: the tests compare it as text.
                out.push(format!("F {rel}"));
            } else {
                let b = std::fs::read(&p).unwrap_or_default();
                out.push(format!("F {rel} {} {:016x}", b.len(), fnv(&b)));
            }
        }
    }
    let mut out = vec![];
    walk(root, root, &mut out);
    out
}
