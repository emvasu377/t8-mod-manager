fn main() {
    let mut r = winresource::WindowsResource::new();
    r.set_icon("assets/icon.ico");
    r.compile().expect("не удалось встроить иконку (нужен rc.exe из Windows SDK)");
}
