//! Kurulum penceresi: tıklama gerektirmeyen, ilerleme çubuklu küçük bir yerel pencere (Win32/GDI).
//! Kurulum adımları ayrı bir iş parçacığında çalışır; pencere yalnızca ilerlemeyi gösterir ve iş
//! bitince kendiliğinden kapanır.

use crate::win::{dll_fn, wide, Handle};
use std::ffi::c_void;
use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::Mutex;

/// Kurulum adımlarının pencereye bildirdiği durum.
pub struct Progress {
    /// Hedef yüzde (0..=100); çubuk buna doğru akıcı biçimde ilerler.
    target: AtomicU32,
    done: AtomicBool,
    status: Mutex<String>,
    detail: Mutex<String>,
    dirty: AtomicBool,
}

impl Progress {
    pub fn set(&self, percent: u32, status: &str) {
        self.target.store(percent.min(100), Ordering::Relaxed);
        *self.status.lock().unwrap() = status.to_string();
        self.dirty.store(true, Ordering::Relaxed);
    }
}

static STATE: Progress = Progress {
    target: AtomicU32::new(0),
    done: AtomicBool::new(false),
    status: Mutex::new(String::new()),
    detail: Mutex::new(String::new()),
    dirty: AtomicBool::new(false),
};
/// Çubuğun ekrandaki konumu (binde).
static SHOWN: AtomicU32 = AtomicU32::new(0);
static SCALE: AtomicU32 = AtomicU32::new(96);
static DARK: AtomicBool = AtomicBool::new(false);

#[repr(C)]
#[derive(Clone, Copy)]
struct Rect {
    l: i32,
    t: i32,
    r: i32,
    b: i32,
}

#[repr(C)]
struct WndClass {
    style: u32,
    proc_: unsafe extern "system" fn(Handle, u32, usize, isize) -> isize,
    cls_extra: i32,
    wnd_extra: i32,
    instance: Handle,
    icon: Handle,
    cursor: Handle,
    background: Handle,
    menu: *const u16,
    class: *const u16,
}

#[repr(C)]
struct Msg {
    hwnd: Handle,
    message: u32,
    wparam: usize,
    lparam: isize,
    time: u32,
    pt: [i32; 2],
    extra: u32,
}

#[repr(C)]
struct PaintStruct {
    hdc: Handle,
    erase: i32,
    paint: Rect,
    rest: [u8; 48],
}

#[link(name = "user32")]
extern "system" {
    fn RegisterClassW(c: *const WndClass) -> u16;
    fn CreateWindowExW(
        ex: u32,
        class: *const u16,
        title: *const u16,
        style: u32,
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        parent: Handle,
        menu: Handle,
        instance: Handle,
        param: *const c_void,
    ) -> Handle;
    fn DefWindowProcW(h: Handle, m: u32, w: usize, l: isize) -> isize;
    fn GetMessageW(m: *mut Msg, h: Handle, min: u32, max: u32) -> i32;
    fn TranslateMessage(m: *const Msg) -> i32;
    fn DispatchMessageW(m: *const Msg) -> isize;
    fn PostQuitMessage(code: i32);
    fn SetTimer(h: Handle, id: usize, ms: u32, f: *const c_void) -> usize;
    fn InvalidateRect(h: Handle, r: *const Rect, erase: i32) -> i32;
    fn BeginPaint(h: Handle, ps: *mut PaintStruct) -> Handle;
    fn EndPaint(h: Handle, ps: *const PaintStruct) -> i32;
    fn FillRect(dc: Handle, r: *const Rect, brush: Handle) -> i32;
    fn DrawTextW(dc: Handle, text: *const u16, len: i32, r: *mut Rect, format: u32) -> i32;
    fn GetSystemMetrics(i: i32) -> i32;
    fn ShowWindow(h: Handle, cmd: i32) -> i32;
    fn DestroyWindow(h: Handle) -> i32;
    fn LoadCursorW(inst: Handle, name: usize) -> Handle;
    fn LoadIconW(inst: Handle, name: usize) -> Handle;
    fn SetForegroundWindow(h: Handle) -> i32;
}
#[link(name = "gdi32")]
extern "system" {
    fn CreateSolidBrush(color: u32) -> Handle;
    fn CreateFontW(
        h: i32,
        w: i32,
        esc: i32,
        orient: i32,
        weight: i32,
        italic: u32,
        underline: u32,
        strike: u32,
        charset: u32,
        out_prec: u32,
        clip_prec: u32,
        quality: u32,
        pitch: u32,
        face: *const u16,
    ) -> Handle;
    fn SelectObject(dc: Handle, obj: Handle) -> Handle;
    fn DeleteObject(obj: Handle) -> i32;
    fn SetTextColor(dc: Handle, color: u32) -> u32;
    fn SetBkMode(dc: Handle, mode: i32) -> i32;
}
#[link(name = "kernel32")]
extern "system" {
    fn GetModuleHandleW(name: *const u16) -> Handle;
}

const W: i32 = 480;
const H: i32 = 210;

fn px(v: i32) -> i32 {
    v * SCALE.load(Ordering::Relaxed) as i32 / 96
}

const fn rgb(r: u32, g: u32, b: u32) -> u32 {
    r | (g << 8) | (b << 16)
}

struct Palette {
    bg: u32,
    text: u32,
    muted: u32,
    track: u32,
    border: u32,
}
const ACCENT: u32 = rgb(0x1a, 0x73, 0xc9);

fn palette() -> Palette {
    if DARK.load(Ordering::Relaxed) {
        Palette {
            bg: rgb(0x1b, 0x1d, 0x21),
            text: rgb(0xe8, 0xea, 0xed),
            muted: rgb(0x9a, 0xa0, 0xa8),
            track: rgb(0x33, 0x37, 0x3d),
            border: rgb(0x3a, 0x3e, 0x45),
        }
    } else {
        Palette {
            bg: rgb(0xff, 0xff, 0xff),
            text: rgb(0x1b, 0x1f, 0x24),
            muted: rgb(0x60, 0x67, 0x70),
            track: rgb(0xe3, 0xe6, 0xea),
            border: rgb(0xc9, 0xce, 0xd6),
        }
    }
}

fn bar_rect() -> Rect {
    Rect { l: px(28), t: px(118), r: px(W - 28), b: px(124) }
}

unsafe fn text(dc: Handle, s: &str, size: i32, weight: i32, color: u32, mut r: Rect, format: u32) {
    let face = wide("Segoe UI");
    // 5: CLEARTYPE_QUALITY
    let font = CreateFontW(-px(size), 0, 0, 0, weight, 0, 0, 0, 1, 0, 0, 5, 0, face.as_ptr());
    let old = SelectObject(dc, font);
    SetTextColor(dc, color);
    let w = wide(s);
    DrawTextW(dc, w.as_ptr(), -1, &mut r, format);
    SelectObject(dc, old);
    DeleteObject(font);
}

unsafe fn fill(dc: Handle, r: Rect, color: u32) {
    let b = CreateSolidBrush(color);
    FillRect(dc, &r, b);
    DeleteObject(b);
}

unsafe fn paint(h: Handle) {
    let mut ps: PaintStruct = std::mem::zeroed();
    let dc = BeginPaint(h, &mut ps);
    let p = palette();
    let (w, hh) = (px(W), px(H));
    // Yalnızca çubuk yenileniyorsa metinler yeniden çizilmez (titreme olmaz).
    let bar = bar_rect();
    let only_bar = ps.paint.t >= bar.t && ps.paint.b <= bar.b;
    if !only_bar {
        fill(dc, Rect { l: 0, t: 0, r: w, b: hh }, p.border);
        fill(dc, Rect { l: 1, t: 1, r: w - 1, b: hh - 1 }, p.bg);
        fill(dc, Rect { l: 1, t: 1, r: w - 1, b: px(4) }, ACCENT);
        SetBkMode(dc, 1); // TRANSPARENT
        // 0x20 SINGLELINE | 0x8000 END_ELLIPSIS | 0x800 NOPREFIX
        let line = 0x20 | 0x8000 | 0x800;
        text(dc, crate::APP_NAME, 22, 600, p.text, Rect { l: px(28), t: px(30), r: w - px(28), b: px(62) }, line);
        let status = STATE.status.lock().unwrap().clone();
        text(dc, &status, 14, 400, p.muted, Rect { l: px(28), t: px(78), r: w - px(28), b: px(100) }, line);
        let detail = STATE.detail.lock().unwrap().clone();
        // 0x4000 PATH_ELLIPSIS: uzun yol ortadan kısaltılır.
        text(dc, &detail, 12, 400, p.muted, Rect { l: px(28), t: px(144), r: w - px(110), b: px(164) }, 0x20 | 0x4000 | 0x800);
        let ver = format!("v{}", crate::update::VERSION);
        // 0x2 RIGHT
        text(dc, &ver, 12, 400, p.muted, Rect { l: w - px(110), t: px(144), r: w - px(28), b: px(164) }, line | 0x2);
        text(
            dc,
            "HukukFix Yazılım ve Teknoloji A.Ş.",
            11,
            400,
            p.muted,
            Rect { l: px(28), t: px(172), r: w - px(28), b: px(190) },
            line,
        );
    }
    fill(dc, bar, p.track);
    let shown = SHOWN.load(Ordering::Relaxed) as i32;
    fill(dc, Rect { r: bar.l + (bar.r - bar.l) * shown / 1000, ..bar }, ACCENT);
    EndPaint(h, &ps);
}

unsafe extern "system" fn wnd_proc(h: Handle, m: u32, w: usize, l: isize) -> isize {
    match m {
        0x000F => {
            paint(h); // WM_PAINT
            0
        }
        0x0014 => 1, // WM_ERASEBKGND: arka planı kendimiz boyuyoruz
        0x0113 => {
            // WM_TIMER: çubuğu hedefe doğru yumuşakça ilerlet.
            let target = STATE.target.load(Ordering::Relaxed) * 10;
            let shown = SHOWN.load(Ordering::Relaxed);
            if shown < target {
                let step = ((target - shown) / 6).max(4);
                SHOWN.store((shown + step).min(target), Ordering::Relaxed);
                InvalidateRect(h, &bar_rect(), 0);
            }
            if STATE.dirty.swap(false, Ordering::Relaxed) {
                InvalidateRect(h, null(), 0);
            }
            if STATE.done.load(Ordering::Relaxed) && SHOWN.load(Ordering::Relaxed) >= target {
                DestroyWindow(h);
            }
            0
        }
        0x0084 => 2, // WM_NCHITTEST → HTCAPTION: pencere her yerinden sürüklenebilir
        0x0010 => 0, // WM_CLOSE: kurulum yarıda kesilmez
        0x0002 => {
            PostQuitMessage(0); // WM_DESTROY
            0
        }
        _ => DefWindowProcW(h, m, w, l),
    }
}

fn system_dark() -> bool {
    crate::reg::Key::open(
        crate::reg::HKCU,
        r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize",
        false,
    )
    .and_then(|k| k.get_u32("AppsUseLightTheme"))
        == Some(0)
}

/// Kurulum penceresini gösterir ve `work`ü arka planda çalıştırır; `work` bitince pencere kapanır
/// ve sonucu döner. `detail` pencerede gösterilen kurulum yoludur.
pub fn run(detail: &str, work: impl FnOnce(&'static Progress) -> bool + Send + 'static) -> bool {
    *STATE.detail.lock().unwrap() = detail.to_string();
    DARK.store(system_dark(), Ordering::Relaxed);
    let worker = std::thread::spawn(move || {
        let ok = work(&STATE);
        STATE.done.store(true, Ordering::Relaxed);
        ok
    });
    unsafe {
        // Yüksek çözünürlüklü ekranlarda net çizim.
        if let Some(f) = dll_fn("user32.dll", b"SetProcessDPIAware\0") {
            let f: unsafe extern "system" fn() -> i32 = std::mem::transmute(f);
            f();
        }
        if let Some(f) = dll_fn("user32.dll", b"GetDpiForSystem\0") {
            let f: unsafe extern "system" fn() -> u32 = std::mem::transmute(f);
            SCALE.store(f().clamp(96, 384), Ordering::Relaxed);
        }
        let inst = GetModuleHandleW(null());
        let class = wide("IphoneFixTransferKurulum");
        let wc = WndClass {
            style: 0,
            proc_: wnd_proc,
            cls_extra: 0,
            wnd_extra: 0,
            instance: inst,
            icon: LoadIconW(inst, 1), // damgalanmış exe'nin simgesi (yoksa boş)
            cursor: LoadCursorW(null_mut(), 32512), // IDC_ARROW
            background: null_mut(),
            menu: null(),
            class: class.as_ptr(),
        };
        RegisterClassW(&wc);
        let (w, h) = (px(W), px(H));
        let (sw, sh) = (GetSystemMetrics(0), GetSystemMetrics(1));
        let title = wide(crate::APP_NAME);
        // WS_POPUP; WS_EX_APPWINDOW | WS_EX_TOPMOST
        let hwnd = CreateWindowExW(
            0x0004_0000 | 0x8,
            class.as_ptr(),
            title.as_ptr(),
            0x8000_0000,
            (sw - w) / 2,
            (sh - h) / 2,
            w,
            h,
            null_mut(),
            null_mut(),
            inst,
            null(),
        );
        if !hwnd.is_null() {
            ShowWindow(hwnd, 5);
            SetForegroundWindow(hwnd);
            SetTimer(hwnd, 1, 16, null());
            let mut msg: Msg = std::mem::zeroed();
            while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
    }
    worker.join().unwrap_or(false)
}
