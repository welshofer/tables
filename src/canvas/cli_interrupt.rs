//! Only the real Terminal process installs a signal handler, never a shared app or test.

pub(in crate::canvas) use tables_macos_auth::javascript::Interrupt as Guard;

pub(in crate::canvas) struct Output;

impl std::io::Write for Output {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        self.write_all(bytes)?;
        Ok(bytes.len())
    }
    fn write_all(&mut self, bytes: &[u8]) -> std::io::Result<()> {
        tables_macos_auth::javascript::write_script_output(bytes)
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}
