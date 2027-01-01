use crate::windows::*;
use serde::{Deserialize, Serialize};
use std::{
    fs,
    io::{self, Error},
    os::windows::fs::MetadataExt,
    path::{Path, PathBuf},
    time::SystemTime,
};
pub const ROOT: &str = r"C:\actions-runner";
pub const DIRS: [&str; 7] = [
    r"_work\_temp",
    "_diag",
    r"_work\_build\incremental",
    r"_work\_build\deps",
    r"_work\_cargo\registry\cache",
    r"_work\_tool",
    "_work",
];
pub const LABELS: [&str; 7] = [
    "Temporary files",
    "Diagnostic logs",
    "Incremental builds",
    "Compiled dependencies",
    "Cargo archives",
    "Runner tools • protected",
    "Other workspace • protected",
];
pub const MODES: [&str; 5] = ["Quick", "Recommended", "Deep", "Custom", "Full Build Reset"];
#[derive(Clone, Serialize, Deserialize, PartialEq)]
pub struct Policy {
    pub service: String,
    pub manual: [bool; 5],
    pub auto: [bool; 5],
    pub enabled: bool,
    pub hours: u32,
    pub cache: u32,
    pub logs: u32,
    pub temp: u32,
    pub low: u32,
    pub critical: u32,
    pub budget: u32,
    pub mode: usize,
}
impl Default for Policy {
    fn default() -> Self {
        Self {
            service: String::new(),
            manual: preset(1),
            auto: preset(1),
            enabled: false,
            hours: 24,
            cache: 30,
            logs: 14,
            temp: 1,
            low: 20,
            critical: 10,
            budget: 50,
            mode: 1,
        }
    }
}
pub fn preset(mode: usize) -> [bool; 5] {
    [
        true,
        mode != 0,
        mode == 1 || mode == 4,
        mode == 4,
        mode == 2,
    ]
}
#[derive(Default, Clone, PartialEq, Debug)]
pub struct Entry {
    pub path: PathBuf,
    pub group: usize,
    pub size: u64,
    pub id: (u32, u32, u32, u32, u32),
}
#[derive(Default, Clone)]
pub struct Scan {
    pub sizes: [u64; 7],
    pub free: Option<u64>,
    pub files: Vec<Entry>,
    pub issues: Vec<String>,
}
impl Scan {
    pub fn selected(&self, set: [bool; 5]) -> Vec<Entry> {
        self.files
            .iter()
            .filter(|f| set[f.group])
            .cloned()
            .collect()
    }
    fn walk(&mut self, p: &Path, group: usize, policy: &Policy, depth: usize) -> io::Result<()> {
        if depth > 64 {
            return Err(Error::other("Depth limit"));
        }
        let _parent = pin(p, true, false)?;
        for item in fs::read_dir(p)? {
            let item = item?;
            let path = item.path();
            let g = DIRS[..6]
                .iter()
                .position(|d| path == Path::new(ROOT).join(d))
                .unwrap_or(group);
            let m = fs::symlink_metadata(&path)?;
            if m.file_attributes() & 1024 != 0 {
                self.issues
                    .push(format!("Skipped reparse point {}", path.display()));
                continue;
            }
            if m.is_dir() {
                if let Err(e) = self.walk(&path, g, policy, depth + 1) {
                    self.issues.push(format!("{}: {e}", path.display()))
                }
                continue;
            }
            self.sizes[g] += m.len();
            if g >= 5 || !allowed(&path, g) {
                continue;
            }
            let days = match g {
                0 => policy.temp,
                1 => policy.logs,
                _ if policy.mode == 4 && (2..=3).contains(&g) => 0,
                _ => policy.cache,
            };
            if m.modified()?
                .elapsed()
                .is_ok_and(|age| age.as_secs() >= 86400 * u64::from(days))
            {
                match identity(&path, g, false) {
                    Ok((file, entry)) if runner_owned(&file)? => self.files.push(entry),
                    Ok(_) => self
                        .issues
                        .push(format!("Untrusted owner: {}", path.display())),
                    Err(e) => self.issues.push(format!("Skipped {}: {e}", path.display())),
                }
            }
        }
        Ok(())
    }
}
fn allowed(p: &Path, g: usize) -> bool {
    let Some(name) = p.file_name().and_then(|n| n.to_str()) else {
        return false;
    };
    if !name
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b))
        || name.starts_with('.')
    {
        return false;
    }
    let ext = p.extension().and_then(|s| s.to_str()).unwrap_or("");
    match g {
        0 => ext == "tmp",
        1 => ext == "log" && (name.starts_with("Runner_") || name.starts_with("Worker_")),
        2 => {
            matches!(ext, "o" | "bin")
                && (name.ends_with(".o")
                    || matches!(
                        name,
                        "dep-graph.bin" | "query-cache.bin" | "work-products.bin"
                    ))
        }
        3 => {
            matches!(ext, "rlib" | "rmeta" | "d" | "obj" | "pdb" | "exe")
                && name.split_once('-').is_some_and(|(_, s)| {
                    s.split('.')
                        .next()
                        .is_some_and(|h| h.len() == 16 && h.bytes().all(|b| b.is_ascii_hexdigit()))
                })
        }
        4 => ext == "crate",
        _ => false,
    }
}
fn identity(p: &Path, g: usize, delete: bool) -> io::Result<(fs::File, Entry)> {
    let (f, i) = pin(p, false, delete)?;
    let size = f.metadata()?.len();
    Ok((
        f,
        Entry {
            path: p.into(),
            group: g,
            size,
            id: (
                i.dwVolumeSerialNumber,
                i.nFileIndexHigh,
                i.nFileIndexLow,
                i.ftLastWriteTime.dwHighDateTime,
                i.ftLastWriteTime.dwLowDateTime,
            ),
        },
    ))
}
pub fn scan(policy: &Policy) -> Scan {
    let root = Path::new(ROOT);
    let mut s = Scan {
        free: free(Path::new(r"C:\")).ok(),
        ..Default::default()
    };
    if let Err(e) = pin(root, true, false).and_then(|_guard| {
        for (d, g) in [("_work", 6), ("_diag", 1)] {
            s.walk(&root.join(d), g, policy, 0)?
        }
        Ok(())
    }) {
        s.issues.push(e.to_string())
    }
    s.files.sort_by(|a, b| a.path.cmp(&b.path));
    s
}
fn erase(root: &Path, entry: &Entry, gate: impl Fn() -> io::Result<()>) -> io::Result<()> {
    if entry.group >= 5 || !allowed(&entry.path, entry.group) {
        return Err(Error::other("Protected"));
    }
    let relative = entry
        .path
        .strip_prefix(root.join(DIRS[entry.group]))
        .map_err(|_| Error::other("Outside boundary"))?;
    if !relative.components().all(|c|matches!(c,std::path::Component::Normal(n) if n.to_str().is_some_and(|s|!s.contains(':')&&!s.ends_with(['.',' '])))){return Err(Error::other("Invalid path"))}
    let mut guards = vec![pin(root, true, false)?];
    let mut dir = root.to_owned();
    for part in entry.path.parent().unwrap().strip_prefix(root).unwrap() {
        dir.push(part);
        guards.push(pin(&dir, true, false)?)
    }
    let (file, current) = identity(&entry.path, entry.group, true)?;
    if current != *entry {
        return Err(Error::other("Changed since preview"));
    }
    if root == Path::new(ROOT) && !runner_owned(&file)? {
        return Err(Error::other("Owner changed"));
    }
    gate()?;
    remove(&file)
}
pub fn clean(policy: &Policy, files: Vec<Entry>) -> Vec<String> {
    let start = SystemTime::now();
    let root = Path::new(ROOT);
    if files.is_empty() {
        return vec!["No approved files".into()];
    }
    let mut history = vec![format!("{start:?} • {} candidates", files.len())];
    let before = free(root);
    let _locks = match maintenance(root, &policy.service) {
        Ok(locks) => locks,
        Err(e) => {
            history.push(format!("Blocked: {e}. Skipped {} files", files.len()));
            return history;
        }
    };
    let gate = || idle(&policy.service, root);
    let mut bytes = 0;
    for (idx, f) in files.iter().enumerate() {
        if let Err(e) = gate() {
            history.push(format!(
                "Blocked: {e}. Skipped {} remaining",
                files.len() - idx
            ));
            break;
        }
        match erase(root, f, gate) {
            Ok(()) => {
                bytes += f.size;
                history.push(format!("Deleted {} • {} bytes", f.path.display(), f.size))
            }
            Err(e) => history.push(format!("Skipped {}: {e}", f.path.display())),
        }
    }
    let delta = before
        .and_then(|b| free(root).map(|a| i128::from(a) - i128::from(b)))
        .ok();
    history.insert(
        0,
        format!(
            "Deleted {bytes} logical bytes • volume free change {delta:?} bytes • {:?}",
            start.elapsed().unwrap_or_default()
        ),
    );
    history
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn protected() {
        for path in [
            ".credentials",
            "Cargo.toml",
            "model.gguf",
            "config.json",
            "RunnerService.exe",
            ".runner",
            "id_rsa",
            ".env",
        ] {
            for g in 0..7 {
                assert!(!allowed(Path::new(path), g))
            }
        }
        assert_eq!(Policy::default().manual, [true, true, true, false, false]);
        assert!(!Policy::default().enabled);
    }
    #[test]
    fn isolated_delete() {
        let root = std::env::temp_dir().join(format!("runner-test-{}", std::process::id()));
        fs::create_dir(&root).unwrap();
        let dir = root.join(DIRS[0]);
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("build.tmp");
        fs::write(&path, b"123").unwrap();
        let entry = identity(&path, 0, false).unwrap().1;
        assert_eq!(entry.size, 3);
        assert!(erase(&root, &entry, || Err(Error::other("busy"))).is_err());
        assert!(path.exists());
        let outside = root.join("outside.tmp");
        fs::hard_link(&path, &outside).unwrap();
        assert!(erase(&root, &entry, || Ok(())).is_err());
        fs::remove_file(&outside).unwrap();
        fs::write(&path, b"changed").unwrap();
        assert!(erase(&root, &entry, || Ok(())).is_err());
        let fresh = identity(&path, 0, false).unwrap().1;
        assert!(
            erase(&root, &fresh, || {
                fs::rename(&dir, root.join("swapped"))?;
                Ok(())
            })
            .is_err()
        );
        assert!(path.exists());
        assert!(
            erase(&root, &fresh, || {
                fs::rename(&path, &outside)?;
                Ok(())
            })
            .is_err()
        );
        assert!(path.exists());
        erase(&root, &fresh, || Ok(())).unwrap();
        assert!(!path.exists());
        fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn policy_round_trip() {
        let p = Policy::default();
        assert!(serde_json::from_slice::<Policy>(&serde_json::to_vec(&p).unwrap()).unwrap() == p);
        assert!(idle("", Path::new(ROOT)).is_err());
    }
}
