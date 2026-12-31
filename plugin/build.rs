fn main() {
    #[cfg(windows)]
    {
        let mut res = winresource::WindowsResource::new();
        res.set_icon("../assets/app.ico");
        res.set("ProductName", "WeWill VBAN Plugin");
        res.set("FileDescription", "WeWill VBAN Plugin");
        res.set("CompanyName", "WeWill Creators");
        res.set("LegalCopyright", "Copyright (c) WeWill Creators");
        res.set("OriginalFilename", "WeWillVbanPlugin.exe");
        res.set("InternalName", "WeWillVbanPlugin");
        res.set("FileVersion", "1.0.0.0");
        res.set("ProductVersion", "1.0.0.0");
        res.compile().expect("failed to compile plugin Windows resources");
    }
}
