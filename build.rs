fn main() {
    #[cfg(windows)]
    {
        println!("cargo:rerun-if-changed=app.ico");
        let mut res = winres::WindowsResource::new();
        if std::path::Path::new("app.ico").exists() {
            res.set_icon("app.ico");
        }
        let _ = res.compile();
    }
}
