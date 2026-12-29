//! Where the files of images are kept: each once, in a folder beside the library, named by a hash
//! of what is in it. The library itself only mentions them.

use crate::canvas::persistence::write_over;
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use sha2::{Digest as _, Sha256};
use std::collections::{HashMap, HashSet};
use std::fmt;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, SystemTime};

const FOLDER: &str = "images";
/// An image that nothing mentions any more stays this long, in case someone goes back to an older
/// library by hand.
const KEPT: Duration = Duration::from_secs(24 * 60 * 60);

/// What tells a file from every other one, whatever they are called.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub(in crate::canvas) struct Digest(pub(super) [u8; 32]);

impl Digest {
    pub(in crate::canvas) fn of(bytes: &[u8]) -> Self {
        Self(Sha256::digest(bytes).into())
    }

    pub(in crate::canvas) fn read(hex: &str) -> Option<Self> {
        let digits = hex.as_bytes();
        if digits.len() != 64 {
            return None;
        }
        let mut bytes = [0; 32];
        for (byte, pair) in bytes.iter_mut().zip(digits.chunks(2)) {
            let digit = |c: u8| match c {
                b'0'..=b'9' => Some(c - b'0'),
                b'a'..=b'f' => Some(c - b'a' + 10),
                _ => None,
            };
            *byte = digit(pair[0])? * 16 + digit(pair[1])?;
        }
        Some(Self(bytes))
    }
}

impl fmt::Display for Digest {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.iter().try_for_each(|byte| write!(f, "{byte:02x}"))
    }
}

impl Serialize for Digest {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.collect_str(self)
    }
}

/// One that can't be read belongs to no file. The image is missing then, and the library opens.
impl<'de> Deserialize<'de> for Digest {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let hex = String::deserialize(d)?;
        Ok(Self::read(&hex).unwrap_or_default())
    }
}

/// Images that couldn't be written, and what the system said.
pub(in crate::canvas) type Unwritten = Vec<(Digest, io::Error)>;

/// What to tell someone about it.
pub(in crate::canvas) fn reason(error: &io::Error) -> String {
    match error.kind() {
        io::ErrorKind::StorageFull | io::ErrorKind::QuotaExceeded => {
            "There isn’t enough space on the disk.".into()
        }
        _ => format!("It couldn’t be written beside your canvases: {error}."),
    }
}

/// The folder, and what isn't in it yet. Saving writes those files before a library that mentions
/// them. Without a folder, as in a preview, everything stays in memory.
#[derive(Clone, Default)]
pub(in crate::canvas) struct Files {
    folder: Option<PathBuf>,
    fresh: Arc<Mutex<HashMap<Digest, Arc<[u8]>>>>,
    /// Several threads write, and the same image can come twice.
    writing: Arc<Mutex<()>>,
}

impl Files {
    pub(in crate::canvas) fn beside(library: &Path) -> Self {
        Self {
            folder: Some(library.with_file_name(FOLDER)),
            ..Self::default()
        }
    }

    /// Copies the images beside another library to this one.
    pub(in crate::canvas) fn bring(from: &Path, library: &Path) -> io::Result<()> {
        let (from, to) = (Self::beside(from), Self::beside(library));
        for entry in from
            .folder
            .iter()
            .flat_map(fs::read_dir)
            .flatten()
            .flatten()
        {
            let hash = Digest::read(&entry.file_name().to_string_lossy());
            if let Some(bytes) = hash.and_then(|hash| from.read(hash)) {
                to.store(bytes)?;
            }
        }
        Ok(())
    }

    fn fresh(&self) -> MutexGuard<'_, HashMap<Digest, Arc<[u8]>>> {
        self.fresh.lock().unwrap_or_else(|held| held.into_inner())
    }

    /// Has it in memory until a library that mentions it is saved.
    pub(super) fn keep(&self, bytes: Arc<[u8]>) -> Digest {
        let hash = Digest::of(&bytes);
        self.fresh().insert(hash, bytes);
        hash
    }

    /// Writes it at once, so that many of them never fill the memory.
    pub(super) fn store(&self, bytes: Arc<[u8]>) -> io::Result<Digest> {
        if self.folder.is_none() {
            return Ok(self.keep(bytes));
        }
        let hash = Digest::of(&bytes);
        self.put(hash, &bytes)?;
        Ok(hash)
    }

    #[cfg(test)]
    pub(in crate::canvas) fn waiting(&self) -> usize {
        self.fresh().len()
    }

    /// What was in the file, unless it is gone or something else is in there now.
    pub(in crate::canvas) fn read(&self, hash: Digest) -> Option<Arc<[u8]>> {
        if let Some(bytes) = self.fresh().get(&hash) {
            return Some(bytes.clone());
        }
        let bytes = fs::read(self.folder.as_ref()?.join(hash.to_string())).ok()?;
        (Digest::of(&bytes) == hash).then(|| bytes.into())
    }

    fn put(&self, hash: Digest, bytes: &[u8]) -> io::Result<()> {
        let Some(folder) = &self.folder else {
            return Ok(());
        };
        let _turn = self.writing.lock().unwrap_or_else(|held| held.into_inner());
        fs::create_dir_all(folder)?;
        let path = folder.join(hash.to_string());
        if !fs::read(&path).is_ok_and(|old| *old == *bytes) {
            write_over(&path, bytes, || Ok(()))?;
        }
        self.fresh().remove(&hash);
        Ok(())
    }

    /// Writes those of these images that aren't in the folder yet. What can't be written stays in
    /// memory, as do all others, which Undo may bring back.
    pub(in crate::canvas) fn write(&self, used: &HashSet<Digest>) -> Unwritten {
        let fresh = self.fresh().clone();
        let fresh = fresh.into_iter().filter(|(hash, _)| used.contains(hash));
        fresh
            .filter_map(|(hash, bytes)| Some((hash, self.put(hash, &bytes).err()?)))
            .collect()
    }

    /// Removes the files that neither this library mentions nor a copy of it. When in doubt they
    /// stay: young ones, and all of them if a copy can't be read.
    pub(in crate::canvas) fn tidy(
        &self,
        library: &Path,
        used: impl IntoIterator<Item = Digest>,
        now: SystemTime,
    ) {
        let Some(folder) = &self.folder else { return };
        let used: HashSet<_> = used.into_iter().collect();
        let mut stale: HashMap<_, Vec<_>> = HashMap::new();
        for entry in fs::read_dir(folder).into_iter().flatten().flatten() {
            let name = entry.file_name();
            let name = name.to_string_lossy();
            // An unfinished file has the name of the one it would have become.
            let hash = name.strip_suffix(".tmp").and_then(|n| n.split('.').next());
            let Some(hash) = Digest::read(hash.unwrap_or(&name)) else {
                continue;
            };
            let old = entry.metadata().and_then(|file| file.modified());
            let old = old.is_ok_and(|at| now.duration_since(at).is_ok_and(|age| age > KEPT));
            if old && (!used.contains(&hash) || name.ends_with(".tmp")) {
                stale.entry(hash).or_default().push(entry.path());
            }
        }
        if stale.is_empty() {
            return;
        }
        let Ok(mentioned) = mentioned(library) else {
            return;
        };
        for (hash, paths) in stale {
            for path in paths {
                if !mentioned.contains(&hash) || path.extension().is_some() {
                    let _ = fs::remove_file(path);
                }
            }
        }
    }
}

/// Every image that the library or a copy beside it names, such as the last good ones.
fn mentioned(library: &Path) -> io::Result<HashSet<Digest>> {
    let stem = library.file_stem().unwrap_or_default().to_string_lossy();
    let mut found = HashSet::new();
    for entry in fs::read_dir(library.parent().unwrap_or(Path::new(".")))? {
        let entry = entry?;
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if !name.starts_with(&*stem) || !name.ends_with(".json") {
            continue;
        }
        let bytes = fs::read(entry.path())?;
        let words = bytes.split(|c| !c.is_ascii_hexdigit());
        found.extend(
            words
                .filter(|word| word.len() == 64)
                .filter_map(|word| Digest::read(std::str::from_utf8(word).ok()?)),
        );
    }
    Ok(found)
}
