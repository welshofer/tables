fn main() {
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("macos") {
        return;
    }
    println!("cargo:rerun-if-changed=src/app.m");
    println!("cargo:rerun-if-changed=src/session.m");
    println!("cargo:rerun-if-changed=src/scrolling.m");
    println!("cargo:rerun-if-changed=src/script.m");
    println!("cargo:rerun-if-changed=src/pdf.m");
    println!("cargo:rerun-if-changed=src/image.m");
    println!("cargo:rerun-if-changed=src/spelling.m");
    println!("cargo:rerun-if-changed=src/applescript.m");
    println!("cargo:rerun-if-changed=src/file.m");
    println!("cargo:rerun-if-changed=src/page.m");
    let mut build = cc::Build::new();
    if std::env::var_os("CARGO_FEATURE_STORE").is_some() {
        build.define("TABLES_STORE", None);
    }
    build
        .file("src/app.m")
        .file("src/session.m")
        .file("src/scrolling.m")
        .file("src/script.m")
        .file("src/pdf.m")
        .file("src/image.m")
        .file("src/spelling.m")
        .file("src/applescript.m")
        .file("src/file.m")
        .file("src/page.m")
        .flag("-fobjc-arc")
        .flag("-fblocks")
        .compile("tables_web_auth");
    println!("cargo:rustc-link-lib=framework=AppKit");
    println!("cargo:rustc-link-lib=framework=CoreGraphics");
    println!("cargo:rustc-link-lib=framework=ImageIO");
    println!("cargo:rustc-link-lib=framework=AuthenticationServices");
    println!("cargo:rustc-link-lib=framework=JavaScriptCore");
    println!("cargo:rustc-link-lib=framework=PDFKit");
    println!("cargo:rustc-link-lib=framework=WebKit");
}
