use super::{Canvas, decode, invalid, write_over};
use std::{
    fs, io,
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};
use uuid::Uuid;

pub(in crate::canvas) struct Copy {
    pub(in crate::canvas) path: PathBuf,
    pub(in crate::canvas) at: u64,
}

fn prefix(path: &Path) -> String {
    format!(
        "{}.good-",
        path.file_stem().unwrap_or_default().to_string_lossy()
    )
}

pub(in crate::canvas) fn list(path: &Path) -> io::Result<Vec<Copy>> {
    let mut copies = Vec::new();
    let prefix = prefix(path);
    for entry in fs::read_dir(path.parent().unwrap_or(Path::new(".")))? {
        let entry = entry?;
        if !entry.file_type()?.is_file() {
            continue;
        }
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if let Some(at) = name
            .strip_prefix(&prefix)
            .and_then(|n| n.strip_suffix(".json"))
            .and_then(|n| n.parse().ok())
        {
            copies.push(Copy {
                path: entry.path(),
                at,
            });
        }
    }
    copies.sort_by_key(|copy| std::cmp::Reverse(copy.at));
    Ok(copies)
}

fn date(at: u64) -> io::Result<(String, String)> {
    #[cfg(unix)]
    {
        let mut command = std::process::Command::new("/bin/date");
        #[cfg(target_os = "macos")]
        command.args(["-r", &at.to_string()]);
        #[cfg(not(target_os = "macos"))]
        command.args(["-d", &format!("@{at}")]);
        let output = command
            .env("LC_ALL", "C")
            .arg("+%Y%m%d|%b %-d, %Y at %-I:%M %p %Z")
            .output()?;
        if output.status.success() {
            let text = String::from_utf8_lossy(&output.stdout);
            if let Some((day, when)) = text.trim().split_once('|') {
                return Ok((day.to_owned(), when.to_owned()));
            }
        }
        Err(io::Error::other(
            "Couldn’t read the date of a library copy.",
        ))
    }
    #[cfg(not(unix))]
    Ok(((at / 86400).to_string(), format!("UTC day {}", at / 86400)))
}

impl Copy {
    pub(in crate::canvas) fn when(&self) -> io::Result<String> {
        date(self.at).map(|(_, when)| when)
    }
}

pub(super) fn remember(path: &Path, bytes: &[u8], now: SystemTime) -> io::Result<()> {
    let at = now
        .duration_since(UNIX_EPOCH)
        .map_err(io::Error::other)?
        .as_secs();
    let copies = list(path)?;
    let day = date(at)?.0;
    let unchanged = copies
        .first()
        .is_some_and(|copy| fs::read(&copy.path).is_ok_and(|b| b == bytes));
    let today = copies
        .iter()
        .any(|copy| date(copy.at).is_ok_and(|(d, _)| d == day));
    if !unchanged && !today {
        let copy = path.with_file_name(format!("{}{at}.json", prefix(path)));
        // Independent files protect a good copy even if the library is edited in place.
        write_over(&copy, bytes, || Ok(()))?;
    }
    for copy in list(path)?.into_iter().skip(7) {
        fs::remove_file(copy.path)?;
    }
    fs::File::open(path.parent().unwrap_or(Path::new(".")))?.sync_all()
}

pub(super) fn recover(
    path: &Path,
    broken: &[u8],
    error: io::Error,
    choose: impl FnOnce(&Copy, &str) -> bool,
) -> io::Result<(Canvas, String)> {
    let mut good = None;
    for copy in list(path)? {
        let Ok(bytes) = fs::read(&copy.path) else {
            continue;
        };
        let Ok((state, _, _, repairs)) = decode(&bytes) else {
            continue;
        };
        if repairs.is_empty() {
            good = Some((copy, state));
            break;
        }
    }
    let Some((copy, mut state)) = good else {
        return Err(error);
    };
    let when = copy.when()?;
    if !choose(&copy, &when) {
        return Err(io::Error::new(
            error.kind(),
            format!(
                "{error} The last good copy is from {when}, in {}.",
                copy.path.display()
            ),
        ));
    }
    if fs::read(path)? != broken {
        return Err(invalid(
            "Your library changed while choosing a copy. Open it again.",
        ));
    }
    let saved = path.with_extension(format!("broken-{}.json", Uuid::new_v4()));
    write_over(&saved, broken, || Ok(()))?;
    for p in state.projects.iter_mut().chain(&mut state.deleted) {
        if let Some(link) = &mut p.google {
            link.live = super::google::Auto::Off;
        }
    }
    Ok((
        state,
        format!(
            "Opened the last good copy from {when}. Your damaged library is kept in {}. Automatic syncing is off; review your changes before sending them.",
            saved.display()
        ),
    ))
}
