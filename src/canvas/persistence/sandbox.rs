//! The app from TestFlight or the App Store runs in a sandbox. It has a home folder of its own there
//! and only reaches the files that someone picks.

use super::{CANVAS_ID, decode, images, write_over};
use std::fs;
use std::io::{self, ErrorKind};
use std::path::{Path, PathBuf};

pub(in crate::canvas) fn sandboxed() -> bool {
    cfg!(target_os = "macos") && std::env::var_os("APP_SANDBOX_CONTAINER_ID").is_some()
}

/// The folder with the library of the app that doesn't run in a sandbox. The home of one that does
/// is `Library/Containers/<app>/Data` in the real one.
fn outside(home: &Path) -> Option<PathBuf> {
    let containers = home.ancestors().nth(2)?;
    let library = containers.parent()?;
    (containers.ends_with("Library/Containers") && home.ends_with("Data"))
        .then(|| library.join("Application Support").join(CANVAS_ID))
}

/// Starts with a copy of the library that this Mac already has, which stays as it is. Says whether
/// there was one.
pub(in crate::canvas) fn bring(library: &Path, home: &Path) -> io::Result<bool> {
    let (Some(from), Some(to), Some(name)) = (outside(home), library.parent(), library.file_name())
    else {
        return Ok(false);
    };
    if library.exists() {
        return Ok(false);
    }
    let bytes = match fs::read(from.join(name)) {
        Ok(bytes) => bytes,
        // Without the entitlement for that folder it is as if there were none.
        Err(e) if matches!(e.kind(), ErrorKind::NotFound | ErrorKind::PermissionDenied) => {
            return Ok(false);
        }
        Err(e) => return Err(e),
    };
    // One that doesn't open would keep the app from opening at all.
    decode(&bytes)?;
    fs::create_dir_all(to)?;
    for extra in ["agents.json", "prefs.json"] {
        if let Ok(bytes) = fs::read(from.join(extra)) {
            write_over(&to.join(extra), &bytes, || Ok(()))?;
        }
    }
    images::Files::bring(&from.join(name), library)?;
    // Last, because everything is here once it is.
    write_over(library, &bytes, || Ok(()))?;
    Ok(true)
}
