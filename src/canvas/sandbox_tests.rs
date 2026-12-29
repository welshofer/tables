use super::google_tests::linked;
use super::images::Digest;
use super::persistence::{CANVAS_ID, bring};
use super::persistence_tests::Workspace;
use super::*;
use std::path::PathBuf;
use std::{fs, io};

/// A home folder with the app that has no sandbox, and the empty home of the one in a sandbox.
struct Mac(PathBuf);

impl Mac {
    fn new() -> Self {
        let mac = Self(std::env::temp_dir().join(format!("tables-sandbox-{}", Uuid::new_v4())));
        fs::create_dir_all(mac.outside("images")).unwrap();
        fs::create_dir_all(mac.home()).unwrap();
        mac
    }
    fn home(&self) -> PathBuf {
        self.0.join("Library/Containers/com.example.tables/Data")
    }
    fn outside(&self, file: &str) -> PathBuf {
        let library = self.0.join("Library/Application Support");
        library.join(CANVAS_ID).join(file)
    }
    fn inside(&self, file: &str) -> PathBuf {
        let library = self.home().join("Library/Application Support");
        library.join(CANVAS_ID).join(file)
    }
    fn bring(&self) -> io::Result<bool> {
        bring(&self.inside("canvases.json"), &self.home())
    }
}

impl Drop for Mac {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn the_first_launch_in_a_sandbox_copies_the_library_once() {
    let saved = Workspace::new();
    let mut w = saved.open();
    let first = &mut w.rt.state.projects[0];
    first.name = "Camera Gear".into();
    let link = linked(first);
    w.rt.state.changed();
    assert_eq!(w.rt.request_close(), rune::CloseResponse::Close);
    let library = fs::read(saved.path()).unwrap();
    let mac = Mac::new();
    let image = format!("images/{}", Digest::of(b"picture"));
    let half = format!("{image}.7.tmp");
    for (file, bytes) in [
        ("canvases.json", &library[..]),
        ("agents.json", br#"{"access":"read"}"#),
        (&image, b"picture"),
        (&half, b"pic"),
    ] {
        fs::write(mac.outside(file), bytes).unwrap();
    }
    assert!(mac.bring().unwrap());
    let read = |file: &str| fs::read(mac.inside(file)).ok();
    assert_eq!(read("canvases.json").unwrap(), library);
    assert_eq!(read("agents.json").unwrap(), br#"{"access":"read"}"#);
    assert_eq!(read(&image).unwrap(), b"picture");
    assert_eq!(read(&half), None);
    let copy = Canvas::open(mac.inside("canvases.json")).unwrap();
    assert_eq!(copy.projects[0].name, "Camera Gear");
    assert_eq!(copy.projects[0].google, Some(link));
    drop(copy);

    // From then on, each app has its own.
    fs::write(mac.inside("canvases.json"), b"changed").unwrap();
    assert!(!mac.bring().unwrap());
    assert_eq!(read("canvases.json").unwrap(), b"changed");
    assert_eq!(fs::read(mac.outside("canvases.json")).unwrap(), library);
}

#[test]
fn a_library_that_doesnt_open_is_left_where_it_is() {
    let mac = Mac::new();
    assert!(!mac.bring().unwrap(), "there is none yet");
    fs::write(mac.outside("canvases.json"), br#"{"version":9999}"#).unwrap();
    assert!(mac.bring().is_err());
    assert!(!mac.inside("canvases.json").exists());
    // Without a sandbox the home folder isn't in a container, so there is nothing to look for.
    assert!(!bring(&mac.inside("canvases.json"), &mac.0).unwrap());
}

#[cfg(target_os = "macos")]
#[test]
fn the_system_writes_chosen_files_whole_and_says_why_it_cant() {
    use std::os::unix::fs::PermissionsExt;
    let mac = Mac::new();
    let write = |file: &str| tables_macos_auth::file::write(&mac.0.join(file), b"new");
    fs::write(mac.0.join("Übersicht.csv"), b"a longer old one").unwrap();
    write("Übersicht.csv").unwrap();
    assert_eq!(fs::read(mac.0.join("Übersicht.csv")).unwrap(), b"new");
    assert_eq!(
        write("none/a.csv").unwrap_err().kind(),
        io::ErrorKind::NotFound
    );
    let shut = mac.0.join("shut");
    fs::create_dir(&shut).unwrap();
    fs::set_permissions(&shut, fs::Permissions::from_mode(0o555)).unwrap();
    assert_eq!(
        write("shut/a.csv").unwrap_err().kind(),
        io::ErrorKind::PermissionDenied
    );
    assert_eq!(
        fs::read_dir(&mac.0).unwrap().count(),
        3,
        "nothing unfinished is left"
    );
}
