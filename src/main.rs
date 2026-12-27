fn main() {
    #[cfg(unix)]
    if tables::serve_mcp() {
        return;
    }
    tables::start();
}
