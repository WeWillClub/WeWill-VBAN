fn main() {
    #[cfg(windows)]
    {
        let mut res = winresource::WindowsResource::new();
        res.set_icon("assets/app.ico");
        res.set("ProductName", "WeWill VBAN");
        res.set("FileDescription", "WeWill VBAN");
        res.set("CompanyName", "WeWill Creators");
        res.set("LegalCopyright", "Copyright (c) WeWill Creators");
        res.set("OriginalFilename", "WeWillVBAN.exe");
        res.set("InternalName", "WeWillVBAN");
        res.set("FileVersion", "1.0.0.0");
        res.set("ProductVersion", "1.0.0.0");
        res.compile().expect("failed to compile Windows resources");
    }
}
