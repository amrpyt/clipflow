fn main() {
    println!("cargo:rerun-if-env-changed=CLIPFLOW_RELEASE_PUBLIC_KEY_HEX");
    println!("cargo:rerun-if-changed=../frontend/dist");
    println!("cargo:rerun-if-changed=assets/clipflow.ico");
    #[cfg(windows)]
    {
        if std::path::Path::new("assets/clipflow.ico").is_file() {
            let mut res = winres::WindowsResource::new();
            res.set_icon("assets/clipflow.ico");
            res.set("ProductName", "ClipFlow");
            res.set(
                "FileDescription",
                "ClipFlow — YouTube Clipping & Automation Studio",
            );
            let _ = res.compile();
        }
    }
}
