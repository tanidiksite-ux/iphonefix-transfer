//! Windows API için küçük yardımcılar (doğrudan sistem DLL'leri; ek bağımlılık yok).

use std::ffi::c_void;
use std::path::{Path, PathBuf};
use std::ptr::{null, null_mut};

pub type Handle = *mut c_void;

#[link(name = "kernel32")]
extern "system" {
    fn LoadLibraryW(name: *const u16) -> Handle;
    fn GetProcAddress(h: Handle, name: *const u8) -> Handle;
    fn WaitForSingleObject(h: Handle, ms: u32) -> u32;
    fn OpenProcess(access: u32, inherit: i32, pid: u32) -> Handle;
    fn CloseHandle(h: Handle) -> i32;
    fn GetCurrentProcessId() -> u32;
    fn GetLocalTime(st: *mut [u16; 8]);
}
#[link(name = "user32")]
extern "system" {
    fn MessageBoxW(hwnd: Handle, text: *const u16, caption: *const u16, kind: u32) -> i32;
    fn GetForegroundWindow() -> Handle;
    fn GetSystemMetrics(i: i32) -> i32;
}
#[link(name = "shell32")]
extern "system" {
    fn SHGetFolderPathW(hwnd: Handle, csidl: i32, token: Handle, flags: u32, path: *mut u16) -> i32;
    fn ShellExecuteW(
        hwnd: Handle,
        op: *const u16,
        file: *const u16,
        params: *const u16,
        dir: *const u16,
        show: i32,
    ) -> isize;
}

pub fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn from_wide(buf: &[u16]) -> String {
    let len = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    String::from_utf16_lossy(&buf[..len])
}

/// Bir sistem DLL'indeki işlevin adresi. `name` sıfır ile bitmelidir (b"Ad\0").
pub fn dll_fn(dll: &str, name: &[u8]) -> Option<Handle> {
    debug_assert!(name.ends_with(&[0]));
    unsafe {
        let h = LoadLibraryW(wide(dll).as_ptr());
        if h.is_null() {
            return None;
        }
        let f = GetProcAddress(h, name.as_ptr());
        (!f.is_null()).then_some(f)
    }
}

/// İşletim sisteminin güvenli rastgele sayı üretecinden `buf`ı doldurur.
pub fn random(buf: &mut [u8]) -> bool {
    unsafe {
        let Some(f) = dll_fn("bcrypt.dll", b"BCryptGenRandom\0") else {
            return false;
        };
        let f: unsafe extern "system" fn(Handle, *mut u8, u32, u32) -> i32 = std::mem::transmute(f);
        // 2: BCRYPT_USE_SYSTEM_PREFERRED_RNG
        f(null_mut(), buf.as_mut_ptr(), buf.len() as u32, 2) == 0
    }
}

pub fn own_pid() -> u32 {
    unsafe { GetCurrentProcessId() }
}

/// `pid` numaralı süreç kapanana kadar (en çok `ms` milisaniye) bekler.
pub fn wait_pid(pid: u32, ms: u32) {
    unsafe {
        let h = OpenProcess(0x0010_0000, 0, pid); // SYNCHRONIZE
        if !h.is_null() {
            WaitForSingleObject(h, ms);
            CloseHandle(h);
        }
    }
}

pub fn clock() -> String {
    let mut st = [0u16; 8];
    unsafe { GetLocalTime(&mut st) };
    format!("{:02}:{:02}:{:02}", st[4], st[5], st[6])
}

/// Yerel güne göre klasör adı (YYYY-AA-GG).
pub fn today() -> String {
    let mut st = [0u16; 8];
    unsafe { GetLocalTime(&mut st) };
    format!("{:04}-{:02}-{:02}", st[0], st[1], st[3])
}

/// flags: 0x10 hata, 0x40 bilgi, 0x24 evet/hayır sorusu. Dönüş: 6 = Evet.
pub fn message(text: &str, flags: u32) -> i32 {
    unsafe { MessageBoxW(null_mut(), wide(text).as_ptr(), wide(crate::APP_NAME).as_ptr(), flags) }
}

/// Masaüstü klasörü (OneDrive'a yönlendirilmişse orası).
pub fn desktop_dir() -> Option<PathBuf> {
    let mut buf = [0u16; 260];
    // CSIDL_DESKTOPDIRECTORY = 0x10
    let hr = unsafe { SHGetFolderPathW(null_mut(), 0x10, null_mut(), 0, buf.as_mut_ptr()) };
    (hr == 0).then(|| PathBuf::from(from_wide(&buf)))
}

/// Dosyayı, klasörü ya da adresi varsayılan programıyla açar.
pub fn shell_open(target: &str, params: &str) {
    let (op, t, p) = (wide("open"), wide(target), wide(params));
    unsafe {
        ShellExecuteW(
            null_mut(),
            op.as_ptr(),
            t.as_ptr(),
            if params.is_empty() { null() } else { p.as_ptr() },
            null(),
            1,
        );
    }
}

/// Dosyayı Gezgin'de seçili olarak gösterir.
pub fn show_in_folder(path: &Path) {
    shell_open("explorer.exe", &format!("/select,\"{}\"", path.display()));
}

#[repr(C)]
struct BrowseInfo {
    owner: Handle,
    root: *const c_void,
    display: *mut u16,
    title: *const u16,
    flags: u32,
    callback: *const c_void,
    lparam: isize,
    image: i32,
}

/// Windows'un klasör seçme penceresi. İptal edilirse None.
pub fn pick_folder(title: &str) -> Option<PathBuf> {
    let title = title.to_string();
    let owner = unsafe { GetForegroundWindow() } as usize;
    std::thread::spawn(move || unsafe {
        let ole = |n: &[u8]| dll_fn("ole32.dll", n);
        let sh = |n: &[u8]| dll_fn("shell32.dll", n);
        let init: unsafe extern "system" fn(*mut c_void, u32) -> i32 = std::mem::transmute(ole(b"CoInitializeEx\0")?);
        let uninit: unsafe extern "system" fn() = std::mem::transmute(ole(b"CoUninitialize\0")?);
        let free: unsafe extern "system" fn(*mut c_void) = std::mem::transmute(ole(b"CoTaskMemFree\0")?);
        let browse: unsafe extern "system" fn(*mut BrowseInfo) -> *mut c_void =
            std::mem::transmute(sh(b"SHBrowseForFolderW\0")?);
        let path_of: unsafe extern "system" fn(*const c_void, *mut u16) -> i32 =
            std::mem::transmute(sh(b"SHGetPathFromIDListW\0")?);
        init(null_mut(), 2);
        let t = wide(&title);
        let mut display = [0u16; 260];
        let mut bi = BrowseInfo {
            owner: owner as Handle,
            root: null(),
            display: display.as_mut_ptr(),
            title: t.as_ptr(),
            flags: 0x1 | 0x40, // yalnızca dosya sistemi klasörleri, yeni pencere biçimi
            callback: null(),
            lparam: 0,
            image: 0,
        };
        let pidl = browse(&mut bi);
        let mut out = None;
        if !pidl.is_null() {
            let mut buf = [0u16; 1024];
            if path_of(pidl, buf.as_mut_ptr()) != 0 {
                out = Some(PathBuf::from(from_wide(&buf)));
            }
            free(pidl);
        }
        uninit();
        out
    })
    .join()
    .ok()
    .flatten()
}

/// Birincil ekranın boyutu (genişlik, yükseklik).
pub fn screen_size() -> (i32, i32) {
    unsafe { (GetSystemMetrics(0), GetSystemMetrics(1)) }
}
