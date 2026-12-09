#![windows_subsystem = "windows"]
// T8 Mod Manager: ASI-моды Tekken 8 (вкл/выкл, правка ini, установка из zip, защита загрузчика).
use eframe::egui;
use std::{fs, io::Read, path::{Path, PathBuf}};

const GOVERNOR: &[u8] = include_bytes!("../assets/T8FpsGovernor.asi");
const LOADER: &[u8] = include_bytes!("../assets/dinput8.dll"); // Ultimate ASI Loader (ThirteenAG, MIT)
const FOD_ZIP: &[u8] = include_bytes!("../assets/FrameOfDestruction.zip");
const FOD_PRESET: &str = include_str!("../assets/fod_preset.ini"); // мой пресет: размер текста фреймов 134, цвета, кольца
const GAME_SUB: &str = r"steamapps\common\TEKKEN 8\Polaris\Binaries\Win64";
// Загрузчики в архивах модов: их ставить нельзя, иначе ломается чужой загрузчик.
const LOADERS: &[&str] = &["dinput8.dll", "version.dll", "winmm.dll", "dsound.dll", "d3d11.dll", "d3d12.dll", "xinput1_3.dll", "xinput1_4.dll", "xinput9_1_0.dll", "wininet.dll", "wsock32.dll"];

const UNLOCKER_PAGE: &str = "https://tekkenmods.com/mod/7695/fps-unlocker";
const NOCAM_PAGE: &str = "https://tekkenmods.com/mod/7781/no-cinematic-camera";

fn has_asi(g: &Path, name: &str) -> bool {
    ["", "plugins"].iter().any(|d| g.join(d).join(name).exists() || g.join(d).join(format!("{name}.off")).exists())
}

/// Скачивает архив мода со страницы tekkenmods (ссылка со страницы одноразовая, поэтому берём её каждый раз).
fn download_mod(page: &str) -> Result<Vec<u8>, String> {
    let ua = "Mozilla/5.0";
    let html = ureq::get(page).header("User-Agent", ua).call().map_err(|e| e.to_string())?.body_mut().read_to_string().map_err(|e| e.to_string())?;
    let i = html.find("https://tekkenmods.com/mod/download/").ok_or("на странице мода нет ссылки на скачивание")?;
    let url = &html[i..i + html[i..].find('"').ok_or("битая ссылка")?];
    let data = ureq::get(url).header("User-Agent", ua).call().map_err(|e| e.to_string())?.body_mut().read_to_vec().map_err(|e| e.to_string())?;
    if !data.starts_with(b"PK") { return Err("скачан не zip-архив".into()); }
    Ok(data)
}

/// Куда класть FPS Governor, если его нет или стоит старая версия (иначе исправления не доходят).
fn governor_target(g: &Path) -> Option<PathBuf> {
    let found = ["", "plugins"].iter().map(|d| g.join(d).join("T8FpsGovernor.asi")).find(|p| p.exists());
    match found { Some(p) if fs::read(&p).is_ok_and(|b| b == GOVERNOR) => None, Some(p) => Some(p), None => Some(g.join("T8FpsGovernor.asi")) }
}

/// Ставит всё недостающее: загрузчик, FPS Governor, Frame of Destruction с пресетом, No Cinematic Camera (скачивает).
fn install_all(g: &Path) -> String {
    let mut r: Vec<String> = Vec::new();
    let loader = g.join("dinput8.dll");
    if !loader.exists() {
        r.push(match fs::write(&loader, LOADER) { Ok(_) => "загрузчик: ок".into(), Err(e) => format!("загрузчик: {e}") });
    }
    if let Some(t) = governor_target(g) {
        r.push(match fs::write(t, GOVERNOR) { Ok(_) => "FPS Governor: ок".into(), Err(e) => format!("FPS Governor: {e} (закрой игру)") });
        if let Ok(t) = fs::read_to_string(g.join("Tekken8FpsUnlocker.ini")) { let _ = t; let _ = ini_set(&g.join("Tekken8FpsUnlocker.ini"), "fps_limit", "0"); }
    }
    if !has_asi(g, "T8FrameOfDestruction.asi") {
        r.push(match install_bytes(FOD_ZIP.to_vec(), g) { Ok(_) => { let _ = write_fod_preset(); if let Some(a) = fod_asi(&g) { let _ = set_menu_key(&a, 6); } "Frame of Destruction + пресет: ок".into() } Err(e) => format!("Frame of Destruction: {e}") });
    }
    if !has_asi(g, "Tekken8FpsUnlocker.asi") {
        r.push(match download_mod(UNLOCKER_PAGE).and_then(|d| install_bytes(d, g)) { Ok(_) => "FPS Unlocker (скачан): ок".into(), Err(e) => format!("FPS Unlocker: {e}") });
    }
    // Анлокер снимает лимит игры (60), реальный лимит ставит FPS Governor: в ini анлокера должно быть 0.
    for d in ["", "plugins"] { let p = g.join(d).join("Tekken8FpsUnlocker.ini"); if p.exists() { let _ = ini_set(&p, "fps_limit", "0"); } }
    if !has_asi(g, "NoCinematicCam.asi") {
        r.push(match download_mod(NOCAM_PAGE).and_then(|d| install_bytes(d, g)) { Ok(_) => "No Cinematic Camera (скачан): ок".into(), Err(e) => format!("No Cinematic Camera: {e}") });
    }
    if r.is_empty() { "Всё уже установлено".into() } else { r.join("; ") }
}

fn vcruntime_ok() -> bool { Path::new(r"C:\Windows\System32\vcruntime140_1.dll").exists() }

fn data_dir() -> PathBuf {
    let d = PathBuf::from(std::env::var("LOCALAPPDATA").unwrap_or_else(|_| ".".into())).join("T8ModManager");
    let _ = fs::create_dir_all(&d);
    d
}

fn find_game() -> Option<PathBuf> {
    if let Ok(s) = fs::read_to_string(data_dir().join("dir.txt")) {
        let p = PathBuf::from(s.trim());
        if p.join("Polaris-Win64-Shipping.exe").exists() { return Some(p); }
    }
    for d in b'C'..=b'Z' {
        for lib in ["- Steam", "Steam", "SteamLibrary", r"Program Files (x86)\Steam", r"Program Files\Steam", "Games", "- Games"] {
            let p = PathBuf::from(format!("{}:\\", d as char)).join(lib).join(GAME_SUB);
            if p.join("Polaris-Win64-Shipping.exe").exists() { return Some(p); }
        }
    }
    None
}

fn is_ultimate_loader(p: &Path) -> bool {
    fs::read(p).map(|b| b.windows(19).any(|w| w == b"Ultimate-ASI-Loader")).unwrap_or(false)
}

struct Mod { path: PathBuf, on: bool, ini: Option<PathBuf>, dup: bool }

fn scan(game: &Path) -> Vec<Mod> {
    let mut v = Vec::new();
    for dir in [game.to_path_buf(), game.join("plugins")] {
        let Ok(rd) = fs::read_dir(&dir) else { continue };
        for e in rd.flatten() {
            let p = e.path();
            let n = p.file_name().unwrap().to_string_lossy().to_lowercase();
            let on = n.ends_with(".asi");
            if on || n.ends_with(".asi.off") {
                let stem = n.trim_end_matches(".off").trim_end_matches(".asi").to_string();
                let ini = [p.with_file_name(format!("{stem}.ini"))].into_iter().find(|i| i.exists());
                v.push(Mod { path: p, on, ini, dup: false });
            }
        }
    }
    let names: Vec<String> = v.iter().map(|m| m.name()).collect();
    for (i, m) in v.iter_mut().enumerate() { m.dup = names.iter().filter(|n| **n == names[i]).count() > 1; }
    v.sort_by_key(|m| m.name());
    v
}

impl Mod {
    fn name(&self) -> String {
        self.path.file_name().unwrap().to_string_lossy().trim_end_matches(".off").to_string()
    }
    fn toggle(&mut self) -> std::io::Result<()> {
        let new = if self.on { PathBuf::from(format!("{}.off", self.path.display())) } else { self.path.with_extension("asi") };
        fs::rename(&self.path, &new)?;
        self.path = new;
        self.on = !self.on;
        Ok(())
    }
}

/// Ставит из zip всё, кроме загрузчиков; общую верхнюю папку архива отбрасывает; чужие ini не затирает.
fn install_zip(zip_path: &Path, game: &Path) -> Result<String, String> {
    install_bytes(fs::read(zip_path).map_err(|e| e.to_string())?, game)
}

fn install_bytes(data: Vec<u8>, game: &Path) -> Result<String, String> {
    let mut z = zip::ZipArchive::new(std::io::Cursor::new(data)).map_err(|e| e.to_string())?;
    let names: Vec<String> = (0..z.len()).filter_map(|i| z.by_index(i).ok().and_then(|f| f.name().ok().map(|n| n.replace('\\', "/")))).collect();
    let first = |n: &str| n.split('/').next().unwrap_or("").to_string();
    let top = names.first().map(|n| first(n)).unwrap_or_default();
    let strip = !top.is_empty() && names.iter().all(|n| first(n) == top && n.contains('/'));
    let (mut done, mut skipped) = (0, Vec::new());
    for i in 0..z.len() {
        let mut f = z.by_index(i).map_err(|e| e.to_string())?;
        if f.is_dir() { continue; }
        let rel = f.name().map_err(|e| e.to_string())?.replace('\\', "/");
        let rel = if strip { rel[top.len() + 1..].to_string() } else { rel };
        if rel.split('/').any(|c| c == "..") || rel.contains(':') || rel.starts_with('/') { continue; } // защита от выхода из папки
        let file = rel.rsplit('/').next().unwrap().to_lowercase();
        if LOADERS.contains(&file.as_str()) || file.ends_with(".txt") || file.ends_with(".pdb") || file.ends_with(".md") {
            if LOADERS.contains(&file.as_str()) { skipped.push(file); }
            continue;
        }
        let dest = game.join(&rel);
        if file.ends_with(".ini") && dest.exists() { continue; }
        if let Some(p) = dest.parent() { fs::create_dir_all(p).map_err(|e| e.to_string())?; }
        let mut buf = Vec::new();
        f.read_to_end(&mut buf).map_err(|e| e.to_string())?;
        fs::write(&dest, buf).map_err(|e| format!("{}: {e} (закрой игру)", dest.display()))?;
        done += 1;
    }
    Ok(format!("Установлено файлов: {done}. Пропущены загрузчики: {}", if skipped.is_empty() { "нет".into() } else { skipped.join(", ") }))
}

/// Подменяет в ini секции из пресета (остальные секции, например голосовой чат, не трогает).
fn apply_preset(existing: &str, preset: &str) -> String {
    let blocks = |t: &str| -> Vec<(String, String)> {
        let mut v: Vec<(String, String)> = Vec::new();
        for l in t.lines() {
            if l.trim().starts_with('[') { v.push((l.trim().to_string(), String::new())); }
            if let Some(b) = v.last_mut() { b.1.push_str(l); b.1.push_str("
"); }
        }
        v
    };
    let mut cur = blocks(existing);
    for (h, body) in blocks(preset) {
        match cur.iter_mut().find(|(ch, _)| *ch == h) { Some(b) => b.1 = body, None => cur.push((h, body)) }
    }
    cur.iter().map(|(_, b)| b.trim_end().to_string() + "

").collect()
}

/// Значение key внутри секции [sec] ini-файла.
fn sec_get(text: &str, sec: &str, key: &str) -> Option<String> {
    let mut cur = String::new();
    for l in text.lines() {
        let t = l.trim();
        if t.starts_with('[') { cur = t.trim_matches(|c| c == '[' || c == ']').to_string(); continue; }
        if cur == sec { if let Some((k, v)) = t.split_once('=') { if k.trim() == key { return Some(v.trim().to_string()); } } }
    }
    None
}

/// Записывает key=val в секцию [sec], создаёт файл, секцию и ключ, если их нет.
fn sec_set(path: &Path, sec: &str, key: &str, val: &str) -> std::io::Result<()> {
    if let Some(d) = path.parent() { fs::create_dir_all(d)?; }
    let text = fs::read_to_string(path).unwrap_or_default();
    let mut lines: Vec<String> = text.lines().map(String::from).collect();
    let (mut cur, mut sec_end, mut done) = (String::new(), None, false);
    for i in 0..lines.len() {
        let t = lines[i].trim().to_string();
        if t.starts_with('[') { cur = t.trim_matches(|c| c == '[' || c == ']').to_string(); if cur == sec { sec_end = Some(i + 1); } continue; }
        if cur == sec {
            sec_end = Some(i + 1);
            if t.split_once('=').map(|(k, _)| k.trim() == key).unwrap_or(false) { lines[i] = format!("{key}={val}"); done = true; break; }
        }
    }
    if !done {
        match sec_end {
            Some(i) => lines.insert(i, format!("{key}={val}")),
            None => { lines.push(format!("[{sec}]")); lines.push(format!("{key}={val}")); }
        }
    }
    fs::write(path, lines.join("\r\n") + "\r\n")
}

/// Установленный T8FrameOfDestruction.asi (в корне или в plugins).
fn fod_asi(g: &Path) -> Option<PathBuf> {
    ["", "plugins"].iter().map(|d| g.join(d).join("T8FrameOfDestruction.asi")).find(|p| p.exists())
}

/// Места в коде, где плагин проверяет клавишу открытия меню: mov ecx,VK(F1..F12); call GetAsyncKeyState; test al,1; je; cmp byte [rip+x],sil.
fn menu_key_sites(b: &[u8]) -> Vec<usize> {
    (0..b.len().saturating_sub(18)).filter(|&i| {
        b[i] == 0xb9 && (0x70..=0x7b).contains(&b[i + 1]) && b[i + 2..i + 5] == [0, 0, 0] && b[i + 5..i + 7] == [0xff, 0x15]
            && b[i + 11..i + 14] == [0xa8, 0x01, 0x74] && b[i + 15..i + 18] == [0x40, 0x38, 0x35]
    }).map(|i| i + 1).collect()
}

/// Текущая клавиша меню: 1 для F1 ... 9 для F9.
fn read_menu_key(p: &Path) -> Option<u8> {
    let b = fs::read(p).ok()?;
    menu_key_sites(&b).first().map(|&i| b[i] - 0x6f)
}

/// Меняет клавишу меню Frame of Destruction на F<n> (n = 1..9) вместе с подсказками в оверлее. Игра должна быть закрыта.
fn set_menu_key(p: &Path, n: u8) -> Result<String, String> {
    let mut b = fs::read(p).map_err(|e| e.to_string())?;
    let sites = menu_key_sites(&b);
    if sites.is_empty() { return Err("в плагине не найдена проверка клавиши (другая версия?)".into()); }
    for &i in &sites { b[i] = 0x6f + n; }
    let d = b'0' + n;
    for (pre, post) in [(&b"F"[..], &b"   Menu"[..]), (&b"Press F"[..], &b" to open menu"[..])] {
        let mut i = 0;
        while i + pre.len() + 1 + post.len() <= b.len() {
            if b[i..].starts_with(pre) && b[i + pre.len()].is_ascii_digit() && b[i + pre.len() + 1..].starts_with(post) { b[i + pre.len()] = d; }
            i += 1;
        }
    }
    fs::write(p, b).map_err(|e| format!("{e} (закрой игру)"))?;
    Ok(format!("Клавиша меню Frame of Destruction: F{n}"))
}

fn fod_settings() -> PathBuf {
    PathBuf::from(std::env::var("LOCALAPPDATA").unwrap_or_default()).join("T8-FrameOfDestruction").join("user_settings.ini")
}

fn write_fod_preset() -> std::io::Result<()> {
    let p = fod_settings();
    fs::create_dir_all(p.parent().unwrap())?;
    fs::write(&p, apply_preset(&fs::read_to_string(&p).unwrap_or_default(), FOD_PRESET))?;
    if sec_get(&fs::read_to_string(&p).unwrap_or_default(), "VoiceChat", "microphone_muted").is_none() { sec_set(&p, "VoiceChat", "microphone_muted", "true")?; }
    Ok(())
}

/// Строки ini вида key=value (не комментарии и не секции).
fn ini_pairs(text: &str) -> Vec<(usize, String, String)> {
    text.lines().enumerate().filter_map(|(i, l)| {
        let t = l.trim();
        if t.starts_with(';') || t.starts_with('[') { return None; }
        t.split_once('=').map(|(k, v)| (i, k.trim().to_string(), v.trim().to_string()))
    }).collect()
}

fn ini_get(path: &Path, key: &str) -> Option<String> {
    ini_pairs(&fs::read_to_string(path).ok()?).into_iter().find(|(_, k, _)| k == key).map(|(_, _, v)| v)
}

fn ini_set(path: &Path, key: &str, val: &str) -> std::io::Result<()> {
    let text = fs::read_to_string(path)?;
    let mut lines: Vec<String> = text.lines().map(String::from).collect();
    match ini_pairs(&text).into_iter().find(|(_, k, _)| k == key) {
        Some((i, _, _)) => lines[i] = format!("{key}={val}"),
        None => lines.push(format!("{key}={val}")),
    }
    fs::write(path, lines.join("\r\n"))
}

const CAMS: &[(&str, &str)] = &[
    ("DisableTornadoCamera", "Tornado"), ("DisableHeatBurstCamera", "Heat Burst"), ("DisableHeatEngagerCamera", "Heat Engager"),
    ("DisableHeatDashCamera", "Heat Dash"), ("DisableAttackHitZoomCamera", "Зум при попадании / контрударе"),
];

struct App {
    fod_key: Option<u8>,
    rx: Option<std::sync::mpsc::Receiver<String>>,
    fps: String,
    game: Option<PathBuf>,
    mods: Vec<Mod>,
    ini_open: Option<(PathBuf, Vec<(usize, String, String)>, String)>,
    msg: String,
}

impl App {
    // Если стоит T8FpsGovernor, лимит боя хранится у него, иначе у FPS Unlocker.
    fn fps_ini(&self) -> Option<PathBuf> { self.ini_path("T8FpsGovernor.ini").or_else(|| self.ini_path("Tekken8FpsUnlocker.ini")) }
    fn fps_key(&self) -> &'static str { if self.ini_path("T8FpsGovernor.ini").is_some() { "fight_fps" } else { "fps_limit" } }
    fn ini_path(&self, name: &str) -> Option<PathBuf> {
        let g = self.game.as_ref()?;
        [g.join(name), g.join("plugins").join(name)].into_iter().find(|p| p.exists())
    }
}

impl App {
    fn new() -> Self {
        let game = find_game();
        let mut a = App { fod_key: None, rx: None, fps: String::new(), game, mods: vec![], ini_open: None, msg: String::new() };
        a.refresh();
        // Первый запуск у нового человека (нет ни загрузчика, ни плагина): ставим всё сами.
        if let Some(g) = a.game.clone() { if !g.join("dinput8.dll").exists() || governor_target(&g).is_some() || !has_asi(&g, "Tekken8FpsUnlocker.asi") { a.start_install(); } }
        a
    }
    fn start_install(&mut self) {
        let Some(g) = self.game.clone() else { return };
        let (tx, rx) = std::sync::mpsc::channel();
        self.rx = Some(rx);
        self.msg = "Идёт установка, скачиваю недостающее...".into();
        std::thread::spawn(move || { let _ = tx.send(install_all(&g)); });
    }
    fn refresh(&mut self) {
        if let Some(g) = &self.game {
            let _ = fs::write(data_dir().join("dir.txt"), g.display().to_string());
            self.mods = scan(g);
            self.fod_key = fod_asi(g).and_then(|p| read_menu_key(&p));
            self.fps = self.fps_ini().and_then(|p| ini_get(&p, self.fps_key())).unwrap_or_default();
            // Копия рабочего загрузчика, чтобы можно было вернуть, если его заменит другой мод.
            let (l, b) = (g.join("dinput8.dll"), data_dir().join("dinput8.good.dll"));
            if !b.exists() && is_ultimate_loader(&l) { let _ = fs::copy(&l, &b); }
        }
    }
}

// Тема как в VASU+: розовый акцент на почти чёрном, Segoe UI, скруглённые карточки.
const fn hex(c: u32) -> egui::Color32 { egui::Color32::from_rgb((c >> 16) as u8, (c >> 8) as u8, c as u8) }
const BG: egui::Color32 = hex(0x0d090c);
const CARD: egui::Color32 = hex(0x1c1619);
const CARD2: egui::Color32 = hex(0x2c2228);
const LINE: egui::Color32 = hex(0x3b2d36);
const ACC: egui::Color32 = hex(0xb23d7c);
const ACCT: egui::Color32 = hex(0xdf7fb3);
const TXT: egui::Color32 = hex(0xf5eaef);
const MUT: egui::Color32 = hex(0xb093a2);
const GOOD: egui::Color32 = hex(0x62e3a6);
const WARN: egui::Color32 = hex(0xffc569);
const BAD: egui::Color32 = hex(0xff6b81);

fn setup_theme(ctx: &egui::Context) {
    use egui::{FontData, FontDefinitions, FontFamily};
    let mut f = FontDefinitions::default();
    let w = std::env::var("WINDIR").unwrap_or("C:/Windows".into());
    for (name, file) in [("segoe", "segoeui.ttf"), ("segoeb", "segoeuib.ttf")] {
        if let Ok(d) = fs::read(format!("{w}/Fonts/{file}")) { f.font_data.insert(name.into(), FontData::from_owned(d).into()); }
    }
    if f.font_data.contains_key("segoe") { f.families.get_mut(&FontFamily::Proportional).unwrap().insert(0, "segoe".into()); }
    let mut bold = vec![if f.font_data.contains_key("segoeb") { "segoeb" } else { "segoe" }.to_string()];
    bold.extend(f.families[&FontFamily::Proportional].clone());
    f.families.insert(FontFamily::Name("bold".into()), bold);
    ctx.set_fonts(f);
    ctx.global_style_mut(|s| {
        s.visuals = egui::Visuals::dark();
        s.visuals.panel_fill = BG;
        s.visuals.window_fill = CARD;
        s.visuals.extreme_bg_color = CARD2;
        s.visuals.override_text_color = Some(TXT);
        s.visuals.selection.bg_fill = ACC;
        for w in [&mut s.visuals.widgets.inactive, &mut s.visuals.widgets.hovered, &mut s.visuals.widgets.active] { w.corner_radius = egui::CornerRadius::same(8); }
        s.visuals.widgets.inactive.bg_fill = CARD2;
        s.visuals.widgets.inactive.weak_bg_fill = CARD2;
        s.visuals.widgets.hovered.weak_bg_fill = LINE;
        s.visuals.widgets.hovered.bg_fill = LINE;
        s.visuals.widgets.active.weak_bg_fill = ACC;
        s.spacing.item_spacing = egui::vec2(8.0, 6.0);
        s.text_styles.insert(egui::TextStyle::Body, egui::FontId::proportional(15.0));
        s.text_styles.insert(egui::TextStyle::Button, egui::FontId::proportional(15.0));
    });
}

fn bold(s: impl Into<String>, size: f32, c: egui::Color32) -> egui::RichText {
    egui::RichText::new(s).font(egui::FontId::new(size, egui::FontFamily::Name("bold".into()))).color(c)
}

fn pill(ui: &mut egui::Ui, text: &str, fill: egui::Color32) -> egui::Response {
    let b = egui::Button::new(egui::RichText::new(text).color(egui::Color32::WHITE)).fill(fill).corner_radius(egui::CornerRadius::same(255)).stroke(egui::Stroke::NONE);
    ui.scope(|ui| { ui.spacing_mut().button_padding = egui::vec2(12.0, 5.0); ui.add(b) }).inner.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// Капсульный переключатель как в VASU+.
fn switch(ui: &mut egui::Ui, on: &mut bool) -> bool {
    let (rect, r) = ui.allocate_exact_size(egui::vec2(46.0, 26.0), egui::Sense::click());
    let r = r.on_hover_cursor(egui::CursorIcon::PointingHand);
    let changed = r.clicked();
    if changed { *on = !*on; }
    let k = ui.ctx().animate_bool_with_time(r.id, *on, 0.12);
    let p = ui.painter();
    p.rect_filled(rect.shrink(2.0), egui::CornerRadius::same(11), hex(0x3d3138).lerp_to_gamma(ACC, k));
    p.circle_filled(egui::pos2(egui::lerp(rect.left() + 13.0..=rect.right() - 13.0, k), rect.center().y), 9.0, egui::Color32::WHITE);
    changed
}

fn card<R>(ui: &mut egui::Ui, title: &str, body: impl FnOnce(&mut egui::Ui) -> R) {
    egui::Frame::new().fill(CARD).stroke(egui::Stroke::new(1.0, LINE)).corner_radius(egui::CornerRadius::same(14)).inner_margin(14).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.label(bold(title, 17.0, ACCT));
        ui.add_space(4.0);
        body(ui);
    });
    ui.add_space(8.0);
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _f: &mut eframe::Frame) {
        egui::CentralPanel::default().frame(egui::Frame::new().fill(BG).inner_margin(18)).show(ui, |ui| egui::ScrollArea::vertical().show(ui, |ui| {
            ui.label(bold("T8 Mod Manager", 26.0, TXT));
            let Some(game) = self.game.clone() else {
                ui.label(egui::RichText::new("Папка Tekken 8 не найдена. Выбери ...\\Polaris\\Binaries\\Win64 (где Polaris-Win64-Shipping.exe).").color(MUT));
                if pill(ui, "Выбрать папку", ACC).clicked() {
                    if let Some(p) = rfd::FileDialog::new().pick_folder() { self.game = Some(p); self.refresh(); }
                }
                return;
            };
            ui.label(egui::RichText::new(game.display().to_string()).color(MUT).size(13.0));
            ui.add_space(8.0);

            if let Some(rx) = &self.rx {
                if let Ok(m) = rx.try_recv() { self.msg = m; self.rx = None; self.refresh(); } else { ui.ctx().request_repaint_after(std::time::Duration::from_millis(200)); }
            }
            if !vcruntime_ok() {
                card(ui, "Нужен Visual C++", |ui| {
                    ui.label(egui::RichText::new("Для Frame of Destruction нужен Microsoft Visual C++ Redistributable x64.").color(WARN));
                    if pill(ui, "Скачать и установить", ACC).clicked() {
                        let _ = std::process::Command::new("cmd").args(["/c", "start", "", "https://aka.ms/vc14/vc_redist.x64.exe"]).spawn();
                    }
                });
            }
            card(ui, "Установка", |ui| {
                ui.label("Ставит недостающее: загрузчик, FPS Governor, Frame of Destruction с пресетом и No Cinematic Camera (скачивается с tekkenmods). Закрой игру.");
                ui.add_enabled_ui(self.rx.is_none(), |ui| { if pill(ui, "Установить всё", ACC).clicked() { self.start_install(); } });
            });

            card(ui, "Загрузчик", |ui| {
                let loader = game.join("dinput8.dll");
                if !loader.exists() {
                    ui.label(egui::RichText::new("ASI-загрузчика нет: моды не загрузятся.").color(WARN));
                    if pill(ui, "Установить загрузчик", ACC).clicked() {
                        self.msg = match fs::write(&loader, LOADER) { Ok(_) => "Загрузчик установлен".into(), Err(e) => format!("Ошибка: {e} (закрой игру)") };
                    }
                } else if is_ultimate_loader(&loader) {
                    ui.label(egui::RichText::new("ASI-загрузчик в порядке").color(GOOD));
                } else {
                    ui.label(egui::RichText::new("dinput8.dll заменён или отсутствует: моды не загрузятся.").color(BAD));
                    let good = data_dir().join("dinput8.good.dll");
                    if good.exists() && pill(ui, "Вернуть рабочий загрузчик", ACC).clicked() {
                        self.msg = match fs::copy(&good, &loader) { Ok(_) => "Загрузчик восстановлен".into(), Err(e) => format!("Ошибка: {e} (закрой игру)") };
                    }
                }
            });

            if self.ini_path("T8FpsGovernor.ini").is_none() && !game.join("T8FpsGovernor.asi").exists() && !game.join("T8FpsGovernor.asi.off").exists() {
                card(ui, "FPS Governor", |ui| {
                    ui.label("Лимит FPS везде: в бою, тренировке, ранкеде и на загрузках.");
                    if pill(ui, "Установить FPS Governor", ACC).clicked() {
                        self.msg = match fs::write(game.join("T8FpsGovernor.asi"), GOVERNOR) {
                            Ok(_) => {
                                if let Some(u) = self.ini_path("Tekken8FpsUnlocker.ini") { let _ = ini_set(&u, "fps_limit", "0"); }
                                self.refresh();
                                "FPS Governor установлен. Запусти игру.".into()
                            }
                            Err(e) => format!("Ошибка: {e} (закрой игру)"),
                        };
                    }
                });
            }

            let fod = |g: &Path| ["", "plugins"].iter().any(|d| g.join(d).join("T8FrameOfDestruction.asi").exists() || g.join(d).join("T8FrameOfDestruction.asi.off").exists());
            card(ui, "Frame of Destruction", |ui| {
                ui.label("Фрейм-дата оверлей и голосовой чат (F1 в игре открывает меню).");
                if !fod(&game) {
                    if pill(ui, "Установить Frame of Destruction", ACC).clicked() {
                        self.msg = match install_bytes(FOD_ZIP.to_vec(), &game) {
                            Ok(m) => { let _ = write_fod_preset(); if let Some(a) = fod_asi(&game) { let _ = set_menu_key(&a, 6); } format!("{m}. Пресет применён.") }
                            Err(e) => format!("Ошибка: {e}"),
                        };
                        self.refresh();
                    }
                }
                ui.add_space(4.0);
                let st = fs::read_to_string(fod_settings()).unwrap_or_default();
                // По умолчанию: голос включён, микрофон заглушен (чтобы случайно не слышали друга).
                let flag = |k: &str, d: bool| sec_get(&st, "VoiceChat", k).map(|v| v == "true").unwrap_or(d);
                for (key, label, inv, def) in [("enabled", "Голосовой чат включён", false, true), ("microphone_muted", "Мой микрофон заглушен", false, true)] {
                    let mut on = flag(key, def);
                    let _ = inv;
                    ui.horizontal(|ui| {
                        if switch(ui, &mut on) {
                            self.msg = match sec_set(&fod_settings(), "VoiceChat", key, if on { "true" } else { "false" }) {
                                Ok(_) => "Сохранено. Если игра открыта, то же самое можно сделать по F1 в оверлее.".into(),
                                Err(e) => format!("Ошибка: {e}"),
                            };
                        }
                        ui.label(label);
                    });
                }
                if let Some(asi) = fod_asi(&game) {
                    ui.horizontal_wrapped(|ui| {
                        ui.label("Клавиша открытия оверлея:");
                        for n in 1..=9u8 {
                            if pill(ui, &format!("F{n}"), if self.fod_key == Some(n) { ACC } else { CARD2 }).clicked() {
                                self.msg = set_menu_key(&asi, n).unwrap_or_else(|e| format!("Ошибка: {e}"));
                                self.fod_key = read_menu_key(&asi);
                            }
                        }
                    });
                }
                if pill(ui, "Применить мой пресет (текст фреймов 134, цвета)", CARD2).clicked() {
                    self.msg = match write_fod_preset() { Ok(_) => "Пресет применён. Делай это при закрытой игре.".into(), Err(e) => format!("Ошибка: {e}") };
                }
            });

            card(ui, "Быстрые настройки", |ui| {
                if !has_asi(&game, "Tekken8FpsUnlocker.asi") && self.rx.is_none() {
                    ui.label(egui::RichText::new("FPS Unlocker не установлен: выше 60 FPS не заработает.").color(WARN));
                    if pill(ui, "Скачать и установить FPS Unlocker", ACC).clicked() { self.start_install(); }
                }
                if let Some(p) = self.fps_ini() {
                    ui.horizontal(|ui| {
                        ui.label("Лимит FPS в бою (0 = без лимита)");
                        ui.add(egui::TextEdit::singleline(&mut self.fps).desired_width(60.0));
                        let mut set = None;
                        if pill(ui, "Применить", ACC).clicked() { set = self.fps.trim().parse::<u32>().ok(); if set.is_none() { self.msg = "FPS: нужно число".into(); } }
                        if let Some(v) = set {
                            self.fps = v.to_string();
                            self.msg = match ini_set(&p, self.fps_key(), &self.fps) { Ok(_) => "FPS сохранён. Перезапусти игру.".into(), Err(e) => format!("Ошибка: {e}") };
                        }
                    });
                }
                if let Some(p) = self.fps_ini() {
                    ui.horizontal(|ui| {
                        for v in [60, 120, 144, 240, 400, 0] {
                            if pill(ui, &v.to_string(), CARD2).clicked() {
                                self.fps = v.to_string();
                                self.msg = match ini_set(&p, self.fps_key(), &self.fps) { Ok(_) => "FPS сохранён. Перезапусти игру.".into(), Err(e) => format!("Ошибка: {e}") };
                            }
                        }
                    });
                }
                if let Some(p) = self.ini_path("NoCinematicCam.ini") {
                    ui.add_space(4.0);
                    for (key, label) in CAMS {
                        let mut on = ini_get(&p, key).as_deref() == Some("1");
                        ui.horizontal(|ui| {
                            if switch(ui, &mut on) {
                                self.msg = match ini_set(&p, key, if on { "1" } else { "0" }) { Ok(_) => "Сохранено. В игре нажми F12 (перечитать ini).".into(), Err(e) => format!("Ошибка: {e}") };
                            }
                            ui.label(format!("Убрать камеру: {label}"));
                        });
                    }
                }
            });

            card(ui, "Моды", |ui| {
                let mut err = None;
                for m in self.mods.iter_mut() {
                    ui.horizontal(|ui| {
                        let mut on = m.on;
                        if switch(ui, &mut on) { if let Err(e) = m.toggle() { err = Some(format!("{e} (закрой игру)")); } }
                        ui.label(m.name());
                        if m.dup { ui.label(egui::RichText::new("дубликат в plugins/ и корне, оставь один").color(WARN)); }
                        if let Some(ini) = &m.ini {
                            if pill(ui, "настройки", CARD2).clicked() {
                                let t = fs::read_to_string(ini).unwrap_or_default();
                                self.ini_open = Some((ini.clone(), ini_pairs(&t), t));
                            }
                        }
                    });
                }
                if let Some(e) = err { self.msg = e; }
                if self.mods.is_empty() { ui.label(egui::RichText::new("Модов (.asi) нет.").color(MUT)); }
                ui.add_space(4.0);
                if pill(ui, "Установить мод из zip", ACC).clicked() {
                    if let Some(p) = rfd::FileDialog::new().add_filter("zip", &["zip"]).pick_file() {
                        self.msg = install_zip(&p, &game).unwrap_or_else(|e| format!("Ошибка: {e}"));
                        self.refresh();
                    }
                }
            });

            if let Some((path, pairs, text)) = &mut self.ini_open {
                let title = path.file_name().unwrap().to_string_lossy().to_string();
                let (mut save, mut close) = (false, false);
                card(ui, &title, |ui| {
                    for (_, k, v) in pairs.iter_mut() {
                        ui.horizontal(|ui| { ui.label(k.as_str()); ui.text_edit_singleline(v); });
                    }
                    ui.horizontal(|ui| { save = pill(ui, "Сохранить", ACC).clicked(); close = pill(ui, "Закрыть", CARD2).clicked(); });
                });
                if save {
                    let mut lines: Vec<String> = text.lines().map(String::from).collect();
                    for (i, k, v) in pairs.iter() { lines[*i] = format!("{k}={v}"); }
                    *text = lines.join("\r\n");
                    self.msg = match fs::write(&*path, text.as_bytes()) { Ok(_) => "Сохранено. Перезапусти игру (или F12 в моде).".into(), Err(e) => format!("Ошибка: {e}") };
                }
                if close { self.ini_open = None; }
            }
            if !self.msg.is_empty() { ui.label(egui::RichText::new(&self.msg).color(ACCT)); }
        }));
    }
}

fn main() -> eframe::Result {
    let opts = eframe::NativeOptions { viewport: egui::ViewportBuilder::default().with_inner_size([620.0, 700.0]).with_icon(egui::IconData { rgba: include_bytes!("../assets/icon.rgba").to_vec(), width: 256, height: 256 }), centered: true, ..Default::default() };
    eframe::run_native("T8 Mod Manager", opts, Box::new(|cc| { setup_theme(&cc.egui_ctx); Ok(Box::new(App::new())) }))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn preset_replaces_only_its_sections() {
        let old = "[FrameAdvantageHints]
fontSize=20

[VoiceChat]
microphone_name=X
";
        let out = apply_preset(old, FOD_PRESET);
        assert!(out.contains("fontSize=134.315994") && !out.contains("fontSize=20"));
        assert!(out.contains("microphone_name=X") && out.contains("[HitRings]"));
    }

    #[test]
    fn section_set_targets_right_section() {
        let d = std::env::temp_dir().join("t8mm_sec.ini");
        fs::write(&d, "[A]
enabled=true
[VoiceChat]
enabled=true
").unwrap();
        sec_set(&d, "VoiceChat", "enabled", "false").unwrap();
        sec_set(&d, "VoiceChat", "microphone_muted", "true").unwrap();
        let t = fs::read_to_string(&d).unwrap();
        assert_eq!(sec_get(&t, "A", "enabled").as_deref(), Some("true"));
        assert_eq!(sec_get(&t, "VoiceChat", "enabled").as_deref(), Some("false"));
        assert_eq!(sec_get(&t, "VoiceChat", "microphone_muted").as_deref(), Some("true"));
        let _ = fs::remove_file(&d);
    }

    #[test]
    fn menu_key_patch_finds_two_sites_and_roundtrips() {
        let d = std::env::temp_dir().join("t8mm_key");
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        install_bytes(FOD_ZIP.to_vec(), &d).unwrap();
        let asi = fod_asi(&d).unwrap();
        assert_eq!(read_menu_key(&asi), Some(1));
        assert_eq!(menu_key_sites(&fs::read(&asi).unwrap()).len(), 2);
        set_menu_key(&asi, 6).unwrap();
        assert_eq!(read_menu_key(&asi), Some(6));
        let b = fs::read(&asi).unwrap();
        assert!(b.windows(9).any(|w| w == b"F6   Menu"));
        set_menu_key(&asi, 1).unwrap();
        assert_eq!(read_menu_key(&asi), Some(1));
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn old_governor_gets_replaced() {
        let d = std::env::temp_dir().join("t8mm_gov");
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(d.join("plugins")).unwrap();
        let old = d.join("plugins").join("T8FpsGovernor.asi");
        fs::write(&old, b"old").unwrap();
        assert_eq!(governor_target(&d), Some(old.clone()));
        fs::write(&old, GOVERNOR).unwrap();
        assert_eq!(governor_target(&d), None);
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn fod_installs_without_loader_and_pdb() {
        let d = std::env::temp_dir().join("t8mm_test_game");
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        let msg = install_bytes(FOD_ZIP.to_vec(), &d).unwrap();
        println!("{msg}");
        assert!(d.join("plugins").join("T8FrameOfDestruction.asi").exists());
        assert!(!d.join("dinput8.dll").exists(), "загрузчик из архива не должен ставиться");
        assert!(!d.join("plugins").join("T8FrameOfDestruction.pdb").exists());
        let _ = fs::remove_dir_all(&d);
    }
}

#[cfg(test)]
mod net_tests {
    use super::*;
    #[test]
    fn downloads_unlocker() {
        let d = std::env::temp_dir().join("t8mm_test_unl");
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        install_bytes(download_mod(UNLOCKER_PAGE).unwrap(), &d).unwrap();
        assert!(has_asi(&d, "Tekken8FpsUnlocker.asi"), "{:?}", fs::read_dir(&d).unwrap().flatten().map(|e| e.path()).collect::<Vec<_>>());
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn downloads_nocam_into_plugins() {
        let d = std::env::temp_dir().join("t8mm_test_net");
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        let data = download_mod(NOCAM_PAGE).unwrap();
        install_bytes(data, &d).unwrap();
        assert!(has_asi(&d, "NoCinematicCam.asi"));
        let _ = fs::remove_dir_all(&d);
    }
}
