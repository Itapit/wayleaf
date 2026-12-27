//! The icon and name Windows shows for Wayleaf.exe.

fn main() {
    println!("cargo:rerun-if-changed=assets/wayleaf.ico");
    #[cfg(windows)]
    {
        let mut about = winresource::WindowsResource::new();
        about
            .set_icon("assets/wayleaf.ico")
            .set("ProductName", "Wayleaf")
            .set("FileDescription", "Wayleaf");
        about.compile().expect("the icon goes into the program");
    }
}
