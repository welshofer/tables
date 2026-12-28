use std::fs::{self, File};
use std::io;
use std::path::Path;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::canvas) enum Barrier {
    File,
    BeforeRename,
    AfterRename,
}

#[cfg(test)]
static FAILURES: std::sync::Mutex<
    std::collections::BTreeMap<std::path::PathBuf, (Barrier, usize)>,
> = std::sync::Mutex::new(std::collections::BTreeMap::new());

#[cfg(test)]
pub(in crate::canvas) fn fail_sync(path: &Path, barrier: Barrier, count: usize) {
    FAILURES
        .lock()
        .unwrap()
        .insert(path.to_owned(), (barrier, count));
}

pub(in crate::canvas) fn sync(_: Barrier, file: &File) -> io::Result<()> {
    // On macOS, Rust’s sync_all uses F_FULLFSYNC to flush the drive’s cache too.
    file.sync_all()
}

pub(in crate::canvas) fn store(
    path: &Path,
    write: impl FnOnce(&mut File) -> io::Result<()>,
    ready: impl FnOnce() -> io::Result<()>,
    sync: impl Fn(Barrier, &File) -> io::Result<()>,
) -> io::Result<()> {
    let synchronize = |barrier, file: &File| {
        #[cfg(test)]
        if FAILURES
            .lock()
            .unwrap()
            .get_mut(path)
            .is_some_and(|(at, left)| {
                if *at != barrier || *left == 0 {
                    return false;
                }
                *left -= 1;
                true
            })
        {
            return Err(io::Error::from(io::ErrorKind::StorageFull));
        }
        sync(barrier, file)
    };
    let parent = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let directory = File::open(parent)?;
    let temp = path.with_extension(format!("{}.tmp", std::process::id()));
    let mut file = File::create_new(&temp)?;
    let result = (|| {
        write(&mut file)?;
        synchronize(Barrier::File, &file)?;
        drop(file);
        ready()?;
        synchronize(Barrier::BeforeRename, &directory)?;
        fs::rename(&temp, path)?;
        synchronize(Barrier::AfterRename, &directory)
    })();
    if result.is_err() {
        let _ = fs::remove_file(temp);
    }
    result
}
