//! Office és PDF: a gépre telepített Windows-előnézet (mint az Intéző előnézeti ablaka), a mi ablakunkba ágyazva.
//! Külön szálon fut, külön folyamatban, csak olvasásra; ha lassú vagy hibázik, a Discovery akkor is él.

use crate::win;
use eframe::egui;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};
use std::sync::mpsc::{Receiver, Sender, TryRecvError, channel};
use std::sync::{Arc, Mutex};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{COLOR_WINDOW, HBRUSH};
use windows::Win32::System::Com::{CLSCTX_LOCAL_SERVER, CoCreateInstance, CoUninitialize, STGM_READ, STGM_SHARE_DENY_NONE};
use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, SetFocus, VK_ESCAPE};
use windows::Win32::UI::Shell::PropertiesSystem::{IInitializeWithFile, IInitializeWithStream};
use windows::Win32::UI::Shell::{
    ASSOCF_INIT_DEFAULTTOSTAR, ASSOCF_NOTRUNCATE, ASSOCSTR_SHELLEXTENSION, AssocQueryStringW, IInitializeWithItem, IPreviewHandler, IShellItem, SHCreateItemFromParsingName,
    SHCreateStreamOnFileEx,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GWL_STYLE, GetForegroundWindow, GetWindowLongPtrW, MSG, MsgWaitForMultipleObjects, PM_REMOVE,
    PeekMessageW, QS_ALLINPUT, RegisterClassW, SW_HIDE, SW_SHOWNA, SWP_NOACTIVATE, SWP_NOZORDER, SetWindowLongPtrW, SetWindowPos, ShowWindow, TranslateMessage, WINDOW_EX_STYLE,
    WNDCLASSW, WS_CHILD, WS_CLIPCHILDREN, WS_CLIPSIBLINGS,
};
use windows::core::{GUID, HSTRING, Interface, PWSTR, w};

/// Amit a telepített előnézetekre bízunk; a többi fájl marad szöveg vagy hexa.
const KIT: [&str; 20] = [
    "doc", "docx", "docm", "dot", "dotx", "rtf", "xls", "xlsx", "xlsm", "xlsb", "xlt", "xltx", "ppt", "pptx", "pptm", "pps", "ppsx", "pot", "potx", "pdf",
];

/// (x, y, szélesség, magasság) képpontban, az ablak belsejéhez mérve; `None`: rejtve.
pub type Hely = Option<(i32, i32, i32, i32)>;

#[derive(Clone, PartialEq, Debug)]
pub enum Allapot {
    Tolt,
    Kesz,
    Hiba(String),
    /// Esc az előnézetben: a nézőke zárjon be.
    Bezar,
}

static FUT: AtomicUsize = AtomicUsize::new(0);

/// Kilépéskor: amíg az előnézetek lezárnak (legfeljebb 3 mp), különben a háttérben ott maradna az Office.
pub fn megvar() {
    let k = std::time::Instant::now();
    while FUT.load(SeqCst) > 0 && k.elapsed().as_secs() < 3 {
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
}

pub struct Elonezet {
    tx: Sender<Hely>,
    pub allapot: Arc<Mutex<Allapot>>,
    hely: Hely,
    ablak: isize,
}

/// A fájltípushoz telepített előnézet azonosítója.
pub fn kezelo(p: &Path) -> Option<GUID> {
    let k = p.extension()?.to_string_lossy().to_lowercase();
    if !KIT.contains(&k.as_str()) {
        return None;
    }
    let mut b = [0u16; 64];
    let mut n = b.len() as u32;
    unsafe {
        AssocQueryStringW(
            ASSOCF_INIT_DEFAULTTOSTAR | ASSOCF_NOTRUNCATE,
            ASSOCSTR_SHELLEXTENSION,
            &HSTRING::from(format!(".{k}")),
            w!("{8895b1c6-b41f-4c1c-a562-0d564250836f}"),
            Some(PWSTR(b.as_mut_ptr())),
            &mut n,
        )
        .ok()
        .ok()?;
    }
    let s = String::from_utf16_lossy(&b[..b.iter().position(|c| *c == 0)?]);
    u128::from_str_radix(&s.trim_matches(['{', '}']).replace('-', ""), 16).ok().map(GUID::from_u128)
}

impl Elonezet {
    pub fn uj(p: &Path, id: GUID, ablak: isize, hely: Hely, ctx: egui::Context) -> Elonezet {
        let (tx, rx) = channel();
        let allapot = Arc::new(Mutex::new(Allapot::Tolt));
        let (a, p) = (allapot.clone(), p.to_path_buf());
        FUT.fetch_add(1, SeqCst);
        std::thread::spawn(move || {
            win::com_szal();
            if let Err(e) = szal(&p, id, HWND(ablak as *mut _), hely, rx, &a, &ctx) {
                *a.lock().unwrap() = Allapot::Hiba(e.message().trim().to_string() + &format!(" ({:08X})", e.code().0));
            }
            ctx.request_repaint();
            unsafe { CoUninitialize() };
            FUT.fetch_sub(1, SeqCst);
        });
        Elonezet { tx, allapot, hely, ablak }
    }

    pub fn hely(&mut self, h: Hely) {
        if h != self.hely {
            self.hely = h;
            let _ = self.tx.send(h);
            if h.is_none() {
                self.fokusz_vissza();
            }
        }
    }

    /// A billentyűk megint a Discoverynek szóljanak.
    fn fokusz_vissza(&self) {
        let h = HWND(self.ablak as *mut _);
        unsafe {
            if self.ablak != 0 && GetForegroundWindow() == h {
                let _ = SetFocus(Some(h));
            }
        }
    }
}

impl Drop for Elonezet {
    fn drop(&mut self) {
        self.fokusz_vissza();
    }
}

unsafe extern "system" fn eljaras(h: HWND, u: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    unsafe { DefWindowProcW(h, u, w, l) }
}

/// A fájl átadása: ahány előnézet, annyiféleképpen kéri.
unsafe fn betolt(e: &IPreviewHandler, p: &Path) -> windows::core::Result<()> {
    unsafe {
        let r = win::rovid(p);
        let ut = HSTRING::from(r.as_os_str());
        let mod_ = STGM_READ.0 | STGM_SHARE_DENY_NONE.0;
        if let Ok(i) = e.cast::<IInitializeWithStream>() {
            let s = SHCreateStreamOnFileEx(&ut, mod_, 0, false, None)?;
            return i.Initialize(&s, STGM_READ.0);
        }
        if let Ok(i) = e.cast::<IInitializeWithItem>() {
            let s: IShellItem = SHCreateItemFromParsingName(&ut, None)?;
            return i.Initialize(&s, STGM_READ.0);
        }
        e.cast::<IInitializeWithFile>()?.Initialize(&ut, STGM_READ.0)
    }
}

fn szal(p: &PathBuf, id: GUID, fo: HWND, mut hely: Hely, rx: Receiver<Hely>, a: &Mutex<Allapot>, ctx: &egui::Context) -> windows::core::Result<()> {
    unsafe {
        // Az egui ne fessen rá a beágyazott ablakra.
        let st = GetWindowLongPtrW(fo, GWL_STYLE);
        if st & WS_CLIPCHILDREN.0 as isize == 0 {
            SetWindowLongPtrW(fo, GWL_STYLE, st | WS_CLIPCHILDREN.0 as isize);
        }
        let o = WNDCLASSW { lpfnWndProc: Some(eljaras), lpszClassName: w!("DiscoveryElonezet"), hbrBackground: HBRUSH((COLOR_WINDOW.0 + 1) as usize as *mut _), ..Default::default() };
        RegisterClassW(&o);
        let (x, y, sz, m) = hely.unwrap_or((0, 0, 100, 100));
        let h = CreateWindowExW(WINDOW_EX_STYLE(0), o.lpszClassName, w!(""), WS_CHILD | WS_CLIPCHILDREN | WS_CLIPSIBLINGS, x, y, sz, m, Some(fo), None, None, None)?;
        let teglalap = |k: Hely| k.map(|k| RECT { left: 0, top: 0, right: k.2, bottom: k.3 });
        let r = (|| {
            let e: IPreviewHandler = CoCreateInstance(&id, None, CLSCTX_LOCAL_SERVER)?;
            let kesz = (|| {
                betolt(&e, p)?;
                e.SetWindow(h, &teglalap(hely).unwrap_or(RECT { right: sz, bottom: m, ..Default::default() }))?;
                e.DoPreview()
            })();
            if let Err(x) = kesz {
                let _ = e.Unload();
                return Err(x);
            }
            Ok(e)
        })();
        let e = match r {
            Ok(e) => e,
            Err(x) => {
                let _ = DestroyWindow(h);
                return Err(x);
            }
        };
        let mut uj = true;
        // A korábban leütött Esc nem számít.
        GetAsyncKeyState(VK_ESCAPE.0 as i32);
        *a.lock().unwrap() = Allapot::Kesz;
        ctx.request_repaint();
        'fut: loop {
            loop {
                match rx.try_recv() {
                    Ok(k) => {
                        hely = k;
                        uj = true;
                    }
                    Err(TryRecvError::Empty) => break,
                    Err(TryRecvError::Disconnected) => break 'fut,
                }
            }
            if std::mem::take(&mut uj) {
                match (hely, teglalap(hely)) {
                    (Some((x, y, sz, m)), Some(t)) => {
                        let _ = SetWindowPos(h, None, x, y, sz, m, SWP_NOZORDER | SWP_NOACTIVATE);
                        let _ = e.SetRect(&t);
                        if !ShowWindow(h, SW_SHOWNA).as_bool() && GetForegroundWindow() == fo {
                            // A görgetés billentyűzetről is menjen.
                            let _ = e.SetFocus();
                        }
                    }
                    _ => {
                        let _ = ShowWindow(h, SW_HIDE);
                    }
                }
            }
            if hely.is_some() && GetAsyncKeyState(VK_ESCAPE.0 as i32) != 0 && GetForegroundWindow() == fo {
                *a.lock().unwrap() = Allapot::Bezar;
                ctx.request_repaint();
            }
            MsgWaitForMultipleObjects(None, false, 30, QS_ALLINPUT);
            let mut u = MSG::default();
            while PeekMessageW(&mut u, None, 0, 0, PM_REMOVE).as_bool() {
                let _ = TranslateMessage(&u);
                DispatchMessageW(&u);
            }
        }
        let _ = e.Unload();
        let _ = DestroyWindow(h);
        Ok(())
    }
}
