// Shared by build.rs and the crate's tests (`include!`). The same scheme as the core's game data cache key (a copy
// there: that repository is not one this crate can depend on).

/// `text` with each `\r\n` made `\n`.
fn lf(text: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(text.len());
    for (i, &b) in text.iter().enumerate() {
        if !(b == b'\r' && text.get(i + 1) == Some(&b'\n')) {
            out.push(b);
        }
    }
    out
}

/// Every file under `dir`, in path order.
fn files_under(dir: &std::path::Path, out: &mut Vec<std::path::PathBuf>) {
    let mut entries: Vec<std::path::PathBuf> = std::fs::read_dir(dir)
        .unwrap_or_else(|e| panic!("{}: {e}", dir.display()))
        .map(|e| {
            e.unwrap_or_else(|e| panic!("{}: {e}", dir.display()))
                .path()
        })
        .collect();
    entries.sort();
    for p in entries {
        if p.is_dir() {
            files_under(&p, out);
        } else {
            out.push(p);
        }
    }
}

/// FNV-1a (64 bits) over each (name, text) in turn, the text's line ends made `\n`.
fn fingerprint_of(files: &[(String, Vec<u8>)]) -> u64 {
    let mut h: u64 = 0xcbf29ce484222325;
    let mut eat = |bytes: &[u8]| {
        for b in bytes {
            h ^= *b as u64;
            h = h.wrapping_mul(0x100000001b3);
        }
    };
    for (name, text) in files {
        eat(name.as_bytes());
        eat(&[0]);
        eat(&lf(text));
        eat(&[0]);
    }
    h
}

/// The files the rules come from, each named by its path from the crate's folder with `/`: this crate's `src/` (every
/// file, not only `.rs`) and `../proto/{src,proto}` (how events are read: a field read differently gives other numbers).
fn rules_files(crate_dir: &std::path::Path) -> Vec<(String, Vec<u8>)> {
    let mut files = vec![];
    for d in ["src", "../proto/src", "../proto/proto"] {
        files_under(&crate_dir.join(d), &mut files);
    }
    files
        .iter()
        .map(|f| {
            let rel = f.strip_prefix(crate_dir).unwrap_or(f);
            let name: Vec<String> = rel
                .components()
                .map(|c| c.as_os_str().to_string_lossy().into_owned())
                .collect();
            let text = std::fs::read(f).unwrap_or_else(|e| panic!("{}: {e}", f.display()));
            (name.join("/"), text)
        })
        .collect()
}
