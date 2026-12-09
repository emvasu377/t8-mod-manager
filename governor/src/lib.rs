//! T8 FPS Governor: ASI-плагин для Tekken 8. Ограничивает FPS в Present: в бою/тренировке до fight_fps,
//! во время загрузок (высокая скорость чтения диска процессом) до loading_fps (0 = без лимита).
//! Работает независимо от FPS Unlocker: в его ini поставь fps_limit=0.
use std::{ffi::c_void, fs, io::Write, path::PathBuf, sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering::Relaxed}, time::{Duration, Instant, SystemTime}};
use windows::{
    core::*,
    Win32::{
        Foundation::*,
        Graphics::{Direct3D::*, Direct3D11::*, Dxgi::{Common::*, *}},
        System::{LibraryLoader::*, Memory::*, Performance::*, Threading::*},
        UI::WindowsAndMessaging::*,
    },
};

#[link(name = "winmm")]
extern "system" {
    fn timeBeginPeriod(ms: u32) -> u32;
}

static MODULE: AtomicUsize = AtomicUsize::new(0);
static ORIG_PRESENT: AtomicUsize = AtomicUsize::new(0);
static ORIG_PRESENT1: AtomicUsize = AtomicUsize::new(0);
static INTERVAL_TICKS: AtomicU64 = AtomicU64::new(0); // 0 = без лимита
static NEXT_TICK: AtomicU64 = AtomicU64::new(0);
static PRESENTS: AtomicU64 = AtomicU64::new(0);
static LOADING: AtomicBool = AtomicBool::new(false);
static QPF: AtomicU64 = AtomicU64::new(1);

thread_local! { static IN_HOOK: std::cell::Cell<bool> = const { std::cell::Cell::new(false) }; }

struct Cfg { fight: f64, loading: f64, thr_mb: f64, log: bool }

fn dir() -> PathBuf {
    let mut buf = [0u16; 520];
    let n = unsafe { GetModuleFileNameW(Some(HMODULE(MODULE.load(Relaxed) as *mut c_void)), &mut buf) } as usize;
    let p = PathBuf::from(String::from_utf16_lossy(&buf[..n]));
    p.parent().map(|d| d.to_path_buf()).unwrap_or_default()
}

fn ini_path() -> PathBuf { dir().join("T8FpsGovernor.ini") }

fn load_cfg() -> Cfg {
    let p = ini_path();
    if !p.exists() {
        let _ = fs::write(&p, "; T8 FPS Governor\r\n; FPS в бою и тренировке (0 = без лимита)\r\nfight_fps=200\r\n; FPS во время загрузок (0 = без лимита)\r\nloading_fps=0\r\n; Порог чтения диска, МБ/с, выше которого считаем, что идёт загрузка\r\nloading_read_mb_s=25\r\n; Писать T8FpsGovernor.log (1/0)\r\nlog=1\r\n");
    }
    let mut c = Cfg { fight: 200.0, loading: 0.0, thr_mb: 25.0, log: true };
    let mut dynamic = false;
    for l in fs::read_to_string(&p).unwrap_or_default().lines() {
        let l = l.trim();
        if l.starts_with(';') { continue; }
        if let Some((k, v)) = l.split_once('=') {
            let v = v.trim();
            match k.trim() {
                "fight_fps" => c.fight = v.parse().unwrap_or(c.fight),
                "loading_fps" => c.loading = v.parse().unwrap_or(c.loading),
                "loading_read_mb_s" => c.thr_mb = v.parse().unwrap_or(c.thr_mb),
                "dynamic" => dynamic = v == "1",
                "log" => c.log = v != "0",
                _ => {}
            }
        }
    }
    if !dynamic { c.loading = c.fight; }
    c
}

fn qpc() -> u64 {
    let mut t = 0i64;
    unsafe { let _ = QueryPerformanceCounter(&mut t); }
    t as u64
}

fn set_limit(fps: f64) {
    let ticks = if fps > 0.0 { (QPF.load(Relaxed) as f64 / fps) as u64 } else { 0 };
    INTERVAL_TICKS.store(ticks, Relaxed);
}

fn limit_frame() {
    let iv = INTERVAL_TICKS.load(Relaxed);
    if iv == 0 { NEXT_TICK.store(0, Relaxed); return; }
    let qpf = QPF.load(Relaxed);
    let mut next = NEXT_TICK.load(Relaxed);
    let now = qpc();
    if next == 0 || now > next + iv * 2 { next = now; }
    loop {
        let now = qpc();
        if now >= next { break; }
        let rem_ms = (next - now) as f64 * 1000.0 / qpf as f64;
        if rem_ms > 1.5 { unsafe { Sleep(1) } } else { std::hint::spin_loop() }
    }
    NEXT_TICK.store(next + iv, Relaxed);
}

unsafe extern "system" fn present_hook(this: *mut c_void, sync: u32, flags: u32) -> i32 {
    let orig: unsafe extern "system" fn(*mut c_void, u32, u32) -> i32 = std::mem::transmute(ORIG_PRESENT.load(Relaxed));
    if flags & 4 != 0 || IN_HOOK.with(|c| c.replace(true)) { return orig(this, sync, flags); } // 4 = DXGI_PRESENT_TEST
    PRESENTS.fetch_add(1, Relaxed);
    limit_frame();
    let r = orig(this, sync, flags);
    IN_HOOK.with(|c| c.set(false));
    r
}

unsafe extern "system" fn present1_hook(this: *mut c_void, sync: u32, flags: u32, pp: *const c_void) -> i32 {
    let orig: unsafe extern "system" fn(*mut c_void, u32, u32, *const c_void) -> i32 = std::mem::transmute(ORIG_PRESENT1.load(Relaxed));
    if flags & 4 != 0 || IN_HOOK.with(|c| c.replace(true)) { return orig(this, sync, flags, pp); }
    PRESENTS.fetch_add(1, Relaxed);
    limit_frame();
    let r = orig(this, sync, flags, pp);
    IN_HOOK.with(|c| c.set(false));
    r
}

unsafe fn patch(slot: *mut usize, new: usize) -> usize {
    let mut old = PAGE_PROTECTION_FLAGS(0);
    let _ = VirtualProtect(slot as *const c_void, 8, PAGE_READWRITE, &mut old);
    let orig = *slot;
    *slot = new;
    let _ = VirtualProtect(slot as *const c_void, 8, old, &mut old);
    orig
}

fn install() -> Result<()> {
    unsafe {
        let hwnd = CreateWindowExA(WINDOW_EX_STYLE(0), s!("STATIC"), s!("t8gov"), WS_OVERLAPPED, 0, 0, 100, 100, None, None, None, None)?;
        let sd = DXGI_SWAP_CHAIN_DESC {
            BufferDesc: DXGI_MODE_DESC { Width: 100, Height: 100, Format: DXGI_FORMAT_R8G8B8A8_UNORM, ..Default::default() },
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
            BufferCount: 2,
            OutputWindow: hwnd,
            Windowed: TRUE,
            SwapEffect: DXGI_SWAP_EFFECT_DISCARD,
            ..Default::default()
        };
        let (mut sc, mut dev): (Option<IDXGISwapChain>, Option<ID3D11Device>) = (None, None);
        let r = D3D11CreateDeviceAndSwapChain(None, D3D_DRIVER_TYPE_HARDWARE, HMODULE::default(), D3D11_CREATE_DEVICE_FLAG(0), None, D3D11_SDK_VERSION, Some(&sd), Some(&mut sc), Some(&mut dev), None, None);
        let res = (|| -> Result<()> {
            r?;
            let sc = sc.as_ref().ok_or(Error::from(E_FAIL))?;
            let vt = *(sc.as_raw() as *const *mut usize);
            ORIG_PRESENT.store(patch(vt.add(8), present_hook as usize), Relaxed);
            let vt1 = *(sc.cast::<IDXGISwapChain1>()?.as_raw() as *const *mut usize);
            ORIG_PRESENT1.store(patch(vt1.add(22), present1_hook as usize), Relaxed);
            Ok(())
        })();
        let _ = DestroyWindow(hwnd);
        res
    }
}

fn worker() {
    unsafe {
        timeBeginPeriod(1);
        let mut f = 0i64;
        let _ = QueryPerformanceFrequency(&mut f);
        QPF.store(f.max(1) as u64, Relaxed);
    }
    let mut log = fs::File::create(dir().join("T8FpsGovernor.log")).ok();
    let mut say = |s: String| { if let Some(f) = log.as_mut() { let _ = writeln!(f, "{s}"); let _ = f.flush(); } };
    // ждём, пока игра поднимет D3D12
    for _ in 0..240 {
        if unsafe { GetModuleHandleW(w!("d3d12.dll")) }.is_ok() { break; }
        std::thread::sleep(Duration::from_millis(500));
    }
    std::thread::sleep(Duration::from_secs(3));
    match install() { Ok(_) => say("hook installed".into()), Err(e) => { say(format!("hook FAILED: {e}")); return; } }

    let mut cfg = load_cfg();
    let mut cfg_time = fs::metadata(ini_path()).and_then(|m| m.modified()).unwrap_or(SystemTime::UNIX_EPOCH);
    say(format!("cfg: fight={} loading={} thr={}MB/s", cfg.fight, cfg.loading, cfg.thr_mb));
    set_limit(cfg.fight);
    let (mut last_read, mut hi, mut lo, mut last_pres) = (0u64, 0u32, 0u32, 0u64);
    let (start, mut tick) = (Instant::now(), 0u32);
    loop {
        std::thread::sleep(Duration::from_millis(250));
        tick += 1;
        let mut io = IO_COUNTERS::default();
        let rate = unsafe {
            if GetProcessIoCounters(GetCurrentProcess(), &mut io).is_ok() {
                let d = io.ReadTransferCount.saturating_sub(last_read);
                last_read = io.ReadTransferCount;
                d as f64 * 4.0 / 1e6 // за 250 мс -> МБ/с
            } else { 0.0 }
        };
        // вход в загрузку: 5 выборок (1,25 с) подряд выше 4*порога (иначе онлайн-подгрузка в ранкеде даёт скачки FPS);
        // выход: 6 выборок подряд ниже порога
        let was = LOADING.load(Relaxed);
        if rate > if was { cfg.thr_mb } else { cfg.thr_mb * 4.0 } { hi += 1; lo = 0; } else { lo += 1; hi = 0; }
        let now = if !was && hi >= 5 { true } else if was && lo >= 6 { false } else { was };
        if now != was {
            LOADING.store(now, Relaxed);
            set_limit(if now { cfg.loading } else { cfg.fight });
        }
        if tick % 4 == 0 {
            let p = PRESENTS.load(Relaxed);
            if cfg.log { say(format!("t={:>5}s io={:>6.1}MB/s fps={:>4} loading={} limit={}", start.elapsed().as_secs(), rate, p - last_pres, now, if now { cfg.loading } else { cfg.fight })); }
            last_pres = p;
            let mt = fs::metadata(ini_path()).and_then(|m| m.modified()).unwrap_or(SystemTime::UNIX_EPOCH);
            if mt != cfg_time {
                cfg_time = mt;
                cfg = load_cfg();
                set_limit(if LOADING.load(Relaxed) { cfg.loading } else { cfg.fight });
                say(format!("cfg reloaded: fight={} loading={} thr={}", cfg.fight, cfg.loading, cfg.thr_mb));
            }
        }
    }
}

#[no_mangle]
pub extern "system" fn DllMain(h: HMODULE, reason: u32, _: *mut c_void) -> BOOL {
    if reason == 1 {
        MODULE.store(h.0 as usize, Relaxed);
        std::thread::spawn(worker);
    }
    TRUE
}
