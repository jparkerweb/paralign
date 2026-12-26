fn main() {
    println!("cargo:rerun-if-changed=assets/icon.ico");
    // The build runs on this machine, so check the system being built for: a Linux check from Windows has no icon to embed.
    #[cfg(windows)]
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        winresource::WindowsResource::new().set_icon("assets/icon.ico").compile().expect("the icon and version details");
    }
}
