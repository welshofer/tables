//! Runs one script for the app from the App Store, which ends this process to stop the script.
fn main() {
    #[cfg(target_os = "macos")]
    tables_macos_auth::script_process::serve();
}
