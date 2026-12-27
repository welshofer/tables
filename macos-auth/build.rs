fn main() {
    println!("cargo:rerun-if-changed=src/app.m");
    println!("cargo:rerun-if-changed=src/session.m");
    println!("cargo:rerun-if-changed=src/scrolling.m");
    cc::Build::new()
        .file("src/app.m")
        .file("src/session.m")
        .file("src/scrolling.m")
        .flag("-fobjc-arc")
        .flag("-fblocks")
        .compile("tables_web_auth");
    println!("cargo:rustc-link-lib=framework=AppKit");
    println!("cargo:rustc-link-lib=framework=AuthenticationServices");
}
