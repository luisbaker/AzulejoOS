fn main() {
    // musl has dlopen inside its libc, and Rust's copy of it leaves out the
    // empty libdl.a that programs still ask for.
    if std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("musl") {
        let out = std::env::var("OUT_DIR").unwrap();
        std::fs::write(format!("{out}/libdl.a"), "!<arch>\n").unwrap();
        println!("cargo:rustc-link-search=native={out}");
    }
    let config = slint_build::CompilerConfiguration::new()
        .with_debug_info(std::env::var("PROFILE").as_deref() != Ok("release"));
    slint_build::compile_with_config("ui/recovery.slint", config).unwrap();
}
