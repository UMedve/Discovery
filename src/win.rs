//! Minden közvetlen Windows-hívás itt van.

use std::ffi::{OsStr, c_void};
use std::io;
use std::os::windows::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use windows::Win32::Foundation::{HANDLE, HWND};
use windows::Win32::Globalization::{MULTI_BYTE_TO_WIDE_CHAR_FLAGS, MultiByteToWideChar};
use windows::Win32::Graphics::Gdi::{
    BI_RGB, BITMAPINFO, BITMAPINFOHEADER, DIB_RGB_COLORS, DeleteObject, GetDC, GetDIBits, ReleaseDC,
};
use windows::Win32::Storage::FileSystem::{
    COPY_FILE_FAIL_IF_EXISTS, COPYPROGRESSROUTINE_PROGRESS, CopyFileExW, PROGRESS_CANCEL, PROGRESS_CONTINUE, FILE_ATTRIBUTE_DIRECTORY, FILE_ATTRIBUTE_NORMAL,
    GetDiskFreeSpaceExW, GetDriveTypeW, GetLogicalDrives, GetVolumeInformationW,
    LPPROGRESS_ROUTINE_CALLBACK_REASON, MOVEFILE_REPLACE_EXISTING, MOVEFILE_WRITE_THROUGH,
    MoveFileExW,
};
use windows::Win32::System::Com::{
    CLSCTX_ALL, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx, CoUninitialize,
};
use windows::Win32::UI::Shell::{
    FOF_ALLOWUNDO, FOF_NOCONFIRMATION, FOF_WANTNUKEWARNING, FOFX_RECYCLEONDELETE, FileOperation,
    IFileOperation, IShellItem, SHCreateItemFromParsingName, SHFILEINFOW, SHGFI_ICON,
    SHGFI_LARGEICON, SHGFI_USEFILEATTRIBUTES, SHGetFileInfoW, SHOP_FILEPATH, SHObjectProperties,
    ShellExecuteW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    DestroyIcon, GetIconInfo, HICON, ICONINFO, SW_SHOWNORMAL,
};
use windows::Win32::System::Registry::{HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_READ, RegCloseKey, RegEnumValueW, RegOpenKeyExW};
use windows::core::{HSTRING, PCWSTR, PWSTR, w};

fn szeles(s: &OsStr) -> Vec<u16> {
    s.encode_wide().chain([0]).collect()
}

/// `\\?\` alak: hosszú útvonal is jó, és a végén álló pont vagy szóköz sem vész el
/// (különben „a.txt.” helyett a Windows az „a.txt”-hez nyúlna).
pub fn hosszu(p: &Path) -> PathBuf {
    // A `\\?\` után a `/` nem elválasztó, ezért előbb `\` lesz belőle.
    let w: Vec<u16> = p.as_os_str().encode_wide().map(|c| if c == 47 { 92 } else { c }).collect();
    let csere = <std::ffi::OsString as std::os::windows::ffi::OsStringExt>::from_wide(&w);
    let s = csere.to_string_lossy();
    if s.starts_with(r"\\?\") || s.starts_with(r"\\.\") {
        return p.to_path_buf();
    }
    // Összefűzés OsString-gel, hogy a nem szabályos nevek se sérüljenek.
    let b = csere.as_os_str();
    if s.starts_with(r"\\") {
        let w: Vec<u16> = b.encode_wide().skip(2).collect();
        let mut o = std::ffi::OsString::from(r"\\?\UNC\");
        o.push(<std::ffi::OsString as std::os::windows::ffi::OsStringExt>::from_wide(&w));
        return o.into();
    }
    if s.len() >= 3 && s.as_bytes()[1] == b':' {
        let mut o = std::ffi::OsString::from(r"\\?\");
        o.push(b);
        return o.into();
    }
    p.to_path_buf()
}

/// A `\\?\` előtag levétele, kiíráshoz és a rendszerhéjnak.
pub fn rovid(p: &Path) -> PathBuf {
    let s = p.to_string_lossy();
    if let Some(m) = s.strip_prefix(r"\\?\UNC\") {
        return PathBuf::from(format!(r"\\{m}"));
    }
    match s.strip_prefix(r"\\?\") {
        Some(m) => PathBuf::from(m),
        None => p.to_path_buf(),
    }
}

fn io_hiba(e: windows::core::Error) -> io::Error {
    let k = e.code().0 as u32;
    if k & 0xFFFF_0000 == 0x8007_0000 {
        io::Error::from_raw_os_error((k & 0xFFFF) as i32)
    } else {
        io::Error::other(e.message())
    }
}

struct Atadas<'a> {
    jelez: &'a mut dyn FnMut(u64) -> bool,
}

unsafe extern "system" fn masolas_jel(
    _osszes: i64,
    kesz: i64,
    _s: i64,
    _st: i64,
    _n: u32,
    _ok: LPPROGRESS_ROUTINE_CALLBACK_REASON,
    _a: HANDLE,
    _b: HANDLE,
    adat: *const c_void,
) -> COPYPROGRESSROUTINE_PROGRESS {
    let a = unsafe { &mut *(adat as *mut Atadas) };
    if (a.jelez)(kesz.max(0) as u64) { PROGRESS_CONTINUE } else { PROGRESS_CANCEL }
}

pub const MEGSZAKITVA: i32 = 1235; // ERROR_REQUEST_ABORTED
pub const MASIK_KOTET: i32 = 17; // ERROR_NOT_SAME_DEVICE

/// Másolás időponttal, jellemzőkkel, mellékadatfolyamokkal együtt. Meglévőt nem ír felül.
/// A `jelez` a kész bájtokat kapja; hamis értékre a másolás megszakad.
pub fn masol(src: &Path, dst: &Path, jelez: &mut dyn FnMut(u64) -> bool) -> io::Result<()> {
    let (a, b) = (szeles(hosszu(src).as_os_str()), szeles(hosszu(dst).as_os_str()));
    let mut at = Atadas { jelez };
    unsafe {
        CopyFileExW(
            PCWSTR(a.as_ptr()),
            PCWSTR(b.as_ptr()),
            Some(masolas_jel),
            Some(&mut at as *mut Atadas as *const c_void),
            None,
            COPY_FILE_FAIL_IF_EXISTS,
        )
    }
    .map_err(io_hiba)
}

/// Átnevezés egy köteten belül. Másik kötetre nem másol, hanem `MASIK_KOTET` hibát ad.
pub fn atnevez(src: &Path, dst: &Path, felulir: bool) -> io::Result<()> {
    let (a, b) = (szeles(hosszu(src).as_os_str()), szeles(hosszu(dst).as_os_str()));
    let mut f = MOVEFILE_WRITE_THROUGH;
    if felulir {
        f |= MOVEFILE_REPLACE_EXISTING;
    }
    unsafe { MoveFileExW(PCWSTR(a.as_ptr()), PCWSTR(b.as_ptr()), f) }.map_err(io_hiba)
}

/// A fájl kikerül a Windows gyorsítótárából, így az összehasonlítás a lemezről olvassa vissza.
/// Ha nem sikerül, az összehasonlítás akkor is teljes, csak a memóriából is jöhet az adat.
pub fn gyorsitotar_ki(p: &Path) {
    use std::os::windows::fs::OpenOptionsExt;
    const NO_BUFFERING: u32 = 0x2000_0000;
    let _ = std::fs::OpenOptions::new().read(true).custom_flags(NO_BUFFERING).open(hosszu(p));
}

/// Törlés a Lomtárba. Ahol nincs Lomtár, ott a Windows maga kérdez rá a végleges törlésre.
pub fn lomtarba(utak: &[PathBuf], ablak: isize) -> Result<(), String> {
    unsafe {
        let com = CoInitializeEx(None, COINIT_APARTMENTTHREADED).is_ok();
        let r = lomtar_belso(utak, ablak);
        if com {
            CoUninitialize();
        }
        r
    }
}

unsafe fn lomtar_belso(utak: &[PathBuf], ablak: isize) -> Result<(), String> {
    let h = |e: windows::core::Error| e.message();
    unsafe {
        let op: IFileOperation = CoCreateInstance(&FileOperation, None, CLSCTX_ALL).map_err(h)?;
        op.SetOperationFlags(
            FOF_ALLOWUNDO | FOF_NOCONFIRMATION | FOF_WANTNUKEWARNING | FOFX_RECYCLEONDELETE,
        )
        .map_err(h)?;
        if ablak != 0 {
            let _ = op.SetOwnerWindow(HWND(ablak as *mut c_void));
        }
        for u in utak {
            let r = rovid(u);
            let nev = r.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            // A rendszerhéj ezeket csonkolná, és más fájlt törölne.
            if nev.is_empty() || nev.ends_with('.') || nev.ends_with(' ') {
                return Err(format!("{}: ilyen nevet a Lomtár nem kezel", r.display()));
            }
            let i: IShellItem = SHCreateItemFromParsingName(&HSTRING::from(r.as_os_str()), None)
                .map_err(|e| format!("{}: {}", r.display(), e.message()))?;
            op.DeleteItem(&i, None).map_err(h)?;
        }
        op.PerformOperations().map_err(h)?;
        if op.GetAnyOperationsAborted().map_err(h)?.as_bool() {
            return Err("A törlés egy része elmaradt.".into());
        }
        Ok(())
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Meghajto {
    pub betu: char,
    pub cimke: String,
    pub halozati: bool,
    /// `C:\`, vagy a felhő mappája; annál a betű szóköz.
    pub ut: PathBuf,
}

impl Meghajto {
    pub fn felho(&self) -> bool {
        self.betu == ' '
    }
    /// Felhő-e, akkor is, ha betűjele van (a Google Drive meghajtóként jelenik meg).
    pub fn szinkron(&self) -> bool {
        self.felho() || self.cimke.contains("Google Drive")
    }
    pub fn nev(&self) -> String {
        match (self.felho(), self.halozati, self.cimke.is_empty()) {
            (true, ..) => self.cimke.clone(),
            (_, true, _) => format!("{}:  hálózati", self.betu),
            (_, _, true) => format!("{}:  névtelen", self.betu),
            _ => format!("{}:  {}", self.betu, self.cimke),
        }
    }
}

/// Az Intéző bal oldalára bejegyzett felhőmappák: MEGA, Google Drive (mappaként), iCloud, Dropbox és a többi.
pub fn nevter(helyek: &str, osztalyok: &str) -> Vec<(String, PathBuf)> {
    let olvas = |kulcs: &str, nev: &str| unsafe {
        let mut b = [0u16; 2048];
        let mut m = size_of_val(&b) as u32;
        RegGetValueW(HKEY_CURRENT_USER, &HSTRING::from(kulcs), &HSTRING::from(nev), RRF_RT_REG_SZ, None, Some(b.as_mut_ptr() as *mut c_void), Some(&mut m)).ok().ok()?;
        let s = String::from_utf16_lossy(&b[..b.iter().position(|c| *c == 0)?]);
        (!s.is_empty()).then_some(s)
    };
    let mut ki = vec![];
    unsafe {
        let mut k = HKEY::default();
        if RegOpenKeyExW(HKEY_CURRENT_USER, &HSTRING::from(helyek), None, KEY_READ, &mut k).is_err() {
            return ki;
        }
        for i in 0.. {
            let mut n = [0u16; 256];
            let mut h = n.len() as u32;
            if RegEnumKeyExW(k, i, Some(PWSTR(n.as_mut_ptr())), &mut h, None, None, None, None).is_err() {
                break;
            }
            let id = String::from_utf16_lossy(&n[..h as usize]);
            let Some(ut) = olvas(&format!(r"{osztalyok}\{id}\Instance\InitPropertyBag"), "TargetFolderPath").map(PathBuf::from) else { continue };
            let nev = olvas(&format!(r"{osztalyok}\{id}"), "").unwrap_or_else(|| ut.file_name().unwrap_or_default().to_string_lossy().into_owned());
            // A MEGA több mappát is szinkronizálhat, mindnek saját neve van.
            let mega = olvas(&format!(r"{helyek}\{id}"), "").is_some_and(|s| s == "MEGA");
            ki.push((if mega && !nev.to_uppercase().contains("MEGA") { format!("MEGA: {nev}") } else { nev }, ut));
        }
        let _ = RegCloseKey(k);
    }
    ki
}

/// A felhőtárhelyek mappái ezen a gépen.
fn felhok() -> Vec<Meghajto> {
    let h = std::env::var_os("USERPROFILE").map(PathBuf::from).unwrap_or_default();
    let mut v = vec![("iCloud Drive".to_string(), h.join("iCloudDrive")), ("iCloud Fényképek".into(), h.join(r"Pictures\iCloud Photos\Photos"))];
    v.extend(["OneDrive", "OneDriveCommercial"].iter().filter_map(|n| std::env::var_os(n)).map(PathBuf::from).map(|p| {
        (p.file_name().unwrap_or_default().to_string_lossy().into_owned(), p)
    }));
    v.push(("Dropbox".into(), h.join("Dropbox")));
    v.extend(nevter(r"Software\Microsoft\Windows\CurrentVersion\Explorer\Desktop\NameSpace", r"Software\Classes\CLSID"));
    // Ha a MEGA mappája az Intézőben ki van kapcsolva: a szokásos helyek.
    v.extend(["MEGA", r"Documents\MEGA", r"Documents\MEGAsync"].map(|m| ("MEGA".to_string(), h.join(m))));
    let kis = |p: &Path| p.to_string_lossy().trim_end_matches('\\').to_lowercase();
    let mut ki: Vec<Meghajto> = vec![];
    for (cimke, ut) in v {
        if ut.is_dir() && !ki.iter().any(|m| kis(&m.ut) == kis(&ut)) {
            ki.push(Meghajto { betu: ' ', cimke, halozati: false, ut });
        }
    }
    ki
}

// A Windows beépített SQLite-ja.
#[link(name = "winsqlite3", kind = "raw-dylib")]
unsafe extern "system" {
    fn sqlite3_open_v2(ut: *const u8, db: *mut *mut c_void, mod_: i32, vfs: *const u8) -> i32;
    fn sqlite3_prepare_v2(db: *mut c_void, sql: *const u8, n: i32, st: *mut *mut c_void, veg: *mut *const u8) -> i32;
    fn sqlite3_step(st: *mut c_void) -> i32;
    fn sqlite3_column_text(st: *mut c_void, i: i32) -> *const std::ffi::c_char;
    fn sqlite3_finalize(st: *mut c_void) -> i32;
    fn sqlite3_close(db: *mut c_void) -> i32;
}

/// Egy szöveges oszlop minden sora; a fájlt csak olvassa. `None`: most nem olvasható.
fn sqlite_oszlop(db: &Path, sql: &str) -> Option<Vec<String>> {
    let (f, s) = (format!("{}\0", db.display()), format!("{sql}\0"));
    unsafe {
        let (mut d, mut st) = (std::ptr::null_mut(), std::ptr::null_mut());
        let mut ki = vec![];
        let mut r = sqlite3_open_v2(f.as_ptr(), &mut d, 1, std::ptr::null());
        if r == 0 {
            r = sqlite3_prepare_v2(d, s.as_ptr(), -1, &mut st, std::ptr::null_mut());
        }
        while r == 0 || r == 100 {
            r = sqlite3_step(st);
            if r == 100 {
                let t = sqlite3_column_text(st, 0);
                if !t.is_null() {
                    ki.push(std::ffi::CStr::from_ptr(t).to_string_lossy().into_owned());
                }
            }
        }
        sqlite3_finalize(st);
        sqlite3_close(d);
        (r == 101).then_some(ki)
    }
}

pub fn drive_adatok() -> PathBuf {
    PathBuf::from(std::env::var_os("LOCALAPPDATA").unwrap_or_default()).join(r"Google\DriveFS\root_preference_sqlite.db")
}

/// A gépnek azok a mappái, amelyeket a Google Drive kliense szinkronizál.
/// `None`: most nem olvasható, a korábbi lista marad érvényben.
pub fn drive_mappak(db: &Path) -> Option<Vec<PathBuf>> {
    if !db.is_file() {
        return Some(vec![]);
    }
    let v = sqlite_oszlop(db, "SELECT last_seen_absolute_path FROM roots ORDER BY 1")?;
    Some(v.into_iter().map(PathBuf::from).filter(|p| p.is_absolute()).collect())
}

/// Ha az utak közül bármelyik felhőben van, vagy szinkronizált mappát tartalmaz: a felhő neve.
pub fn felhoben(m: &[Meghajto], drive: &[PathBuf], utak: &[PathBuf]) -> Option<String> {
    let kis = |p: &Path| p.to_string_lossy().trim_end_matches('\\').to_lowercase() + "\\";
    utak.iter().find_map(|u| {
        let u = rovid(u);
        if let Some(i) = melyik(m, &u).filter(|i| m[*i].szinkron()) {
            return Some(m[i].cimke.clone());
        }
        let k = kis(&u);
        if let Some(d) = drive.iter().find(|d| k.starts_with(&kis(d)) || kis(d).starts_with(&k)) {
            return Some(format!("Google Drive: {}", d.display()));
        }
        m.iter().find(|f| f.felho() && kis(&f.ut).starts_with(&k)).map(|f| f.cimke.clone())
    })
}

/// Melyik meghajtón vagy felhőmappában van az út; a leghosszabb egyező nyer.
pub fn melyik(m: &[Meghajto], p: &Path) -> Option<usize> {
    let r = |p: &Path| p.to_string_lossy().trim_end_matches('\\').to_lowercase();
    let p = r(p);
    (0..m.len()).filter(|i| p.strip_prefix(&r(&m[*i].ut)).is_some_and(|v| v.is_empty() || v.starts_with('\\'))).max_by_key(|i| m[*i].ut.as_os_str().len())
}

pub fn meghajto_tipus(gyoker: &str) -> u32 {
    unsafe { GetDriveTypeW(&HSTRING::from(gyoker)) }
}

pub fn meghajtok() -> Vec<Meghajto> {
    let m = unsafe { GetLogicalDrives() };
    (0..26)
        .filter(|i| m & (1 << i) != 0)
        .map(|i| {
            let betu = (b'A' + i as u8) as char;
            let gy = format!("{betu}:\\");
            let t = meghajto_tipus(&gy);
            let mut n = [0u16; 64];
            // Hálózati meghajtó címkéjét nem kérdezzük: egy elérhetetlen kiszolgálóra sokáig várna.
            if t != 4 {
                let _ = unsafe {
                    GetVolumeInformationW(&HSTRING::from(gy.as_str()), Some(&mut n), None, None, None, None)
                };
            }
            let v = n.iter().position(|c| *c == 0).unwrap_or(0);
            Meghajto { betu, cimke: String::from_utf16_lossy(&n[..v]), halozati: t == 4, ut: gy.into() }
        })
        .chain(felhok())
        .collect()
}

/// (szabad, összes) bájt.
pub fn szabad_hely(p: &Path) -> Option<(u64, u64)> {
    let (mut sz, mut o) = (0u64, 0u64);
    unsafe { GetDiskFreeSpaceExW(&HSTRING::from(p.as_os_str()), Some(&mut sz), Some(&mut o), None) }.ok()?;
    Some((sz, o))
}

/// Megnyitás a hozzárendelt programmal.
pub fn megnyit(p: &Path, parameter: Option<&Path>) -> Result<(), String> {
    let r = rovid(p);
    let mappa = r.parent().map(|m| HSTRING::from(m.as_os_str())).unwrap_or_default();
    let par = parameter.map(|q| HSTRING::from(format!("\"{}\"", rovid(q).display()))).unwrap_or_default();
    let k = unsafe {
        ShellExecuteW(None, PCWSTR::null(), &HSTRING::from(r.as_os_str()), &par, &mappa, SW_SHOWNORMAL)
    }
    .0 as isize;
    match k {
        33.. => Ok(()),
        31 => Err("Ehhez a fájltípushoz nincs program rendelve.".into()),
        2 | 3 => Err("A fájl nem található.".into()),
        5 => Err("Nincs hozzá jogosultság, vagy megszakítottad.".into()),
        _ => Err(format!("Nem nyitható meg ({k}).")),
    }
}

/// Az Intéző megnyitása, a fájl kijelölésével.
pub fn intezoben(p: &Path) {
    let a = HSTRING::from(format!("/select,\"{}\"", rovid(p).display()));
    unsafe {
        ShellExecuteW(None, PCWSTR::null(), &HSTRING::from("explorer.exe"), &a, PCWSTR::null(), SW_SHOWNORMAL)
    };
}

pub fn tulajdonsagok(p: &Path, ablak: isize) {
    let _ = unsafe {
        SHObjectProperties(
            Some(HWND(ablak as *mut c_void)),
            SHOP_FILEPATH,
            &HSTRING::from(rovid(p).as_os_str()),
            PCWSTR::null(),
        )
    };
}

/// Kódlapos szöveg (852: régi magyar zip, 1250: régi magyar szövegfájl).
pub fn kodlapbol(b: &[u8], kodlap: u32) -> String {
    if b.is_empty() {
        return String::new();
    }
    unsafe {
        let n = MultiByteToWideChar(kodlap, MULTI_BYTE_TO_WIDE_CHAR_FLAGS(0), b, None);
        let mut w = vec![0u16; n.max(0) as usize];
        MultiByteToWideChar(kodlap, MULTI_BYTE_TO_WIDE_CHAR_FLAGS(0), b, Some(&mut w));
        String::from_utf16_lossy(&w)
    }
}

pub struct Kep {
    pub szel: usize,
    pub mag: usize,
    pub rgba: Vec<u8>,
}

/// Kép (jpg, png …) kibontása a Windows saját képolvasójával.
pub fn kepet_bont(b: &[u8]) -> Option<Kep> {
    use windows::Win32::Graphics::Imaging::{CLSID_WICImagingFactory, GUID_WICPixelFormat32bppRGBA, IWICImagingFactory, WICConvertBitmapSource, WICDecodeMetadataCacheOnDemand};
    com_szal();
    unsafe {
        let f: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_ALL).ok()?;
        let s = f.CreateStream().ok()?;
        s.InitializeFromMemory(b).ok()?;
        let d = f.CreateDecoderFromStream(&s, std::ptr::null(), WICDecodeMetadataCacheOnDemand).ok()?;
        let k = WICConvertBitmapSource(&GUID_WICPixelFormat32bppRGBA, &d.GetFrame(0).ok()?).ok()?;
        let (mut sz, mut m) = (0, 0);
        k.GetSize(&mut sz, &mut m).ok()?;
        if sz == 0 || m == 0 || sz > 8192 || m > 8192 {
            return None;
        }
        let mut rgba = vec![0; (sz * m * 4) as usize];
        k.CopyPixels(std::ptr::null(), sz * 4, &mut rgba).ok()?;
        Some(Kep { szel: sz as usize, mag: m as usize, rgba })
    }
}

/// A fájltípus ikonja a kiterjesztésből; a lemezhez nem nyúl.
pub fn ikon(kiterjesztes: &str, mappa: bool) -> Option<Kep> {
    unsafe {
        let nev = if mappa { "mappa".to_string() } else { format!("x.{kiterjesztes}") };
        let mut i = SHFILEINFOW::default();
        let r = SHGetFileInfoW(
            &HSTRING::from(nev),
            if mappa { FILE_ATTRIBUTE_DIRECTORY } else { FILE_ATTRIBUTE_NORMAL },
            Some(&mut i),
            size_of::<SHFILEINFOW>() as u32,
            SHGFI_ICON | SHGFI_LARGEICON | SHGFI_USEFILEATTRIBUTES,
        );
        if r == 0 || i.hIcon.is_invalid() {
            return None;
        }
        let k = ikon_kep(i.hIcon);
        let _ = DestroyIcon(i.hIcon);
        k
    }
}

/// Háttérszál előkészítése a rendszerhéj hívásaihoz.
pub fn com_szal() {
    let _ = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
}

/// Egy fájl vagy mappa saját ikonja. A lemezről olvas, ezért csak háttérszálról.
pub fn sajat_ikon(p: &Path) -> Option<Kep> {
    unsafe {
        let mut i = SHFILEINFOW::default();
        let u = HSTRING::from(rovid(p).as_os_str());
        let r = SHGetFileInfoW(&u, Default::default(), Some(&mut i), size_of::<SHFILEINFOW>() as u32, SHGFI_ICON | SHGFI_LARGEICON);
        if r == 0 || i.hIcon.is_invalid() {
            return None;
        }
        let k = ikon_kep(i.hIcon);
        let _ = DestroyIcon(i.hIcon);
        k
    }
}

/// A telepített betűtípusok (név, fájl) a rendszerleíróból, név szerint.
pub fn betutipusok() -> &'static [(String, PathBuf)] {
    static B: std::sync::OnceLock<Vec<(String, PathBuf)>> = std::sync::OnceLock::new();
    B.get_or_init(|| {
        let gy = PathBuf::from(std::env::var_os("WINDIR").unwrap_or(r"C:\Windows".into())).join("Fonts");
        let mut v = vec![];
        for k in [HKEY_LOCAL_MACHINE, HKEY_CURRENT_USER] {
            unsafe {
                let mut h = HKEY::default();
                if RegOpenKeyExW(k, w!(r"SOFTWARE\Microsoft\Windows NT\CurrentVersion\Fonts"), None, KEY_READ, &mut h).is_err() {
                    continue;
                }
                for i in 0.. {
                    let (mut n, mut nh) = ([0u16; 512], 512u32);
                    let (mut a, mut ah) = ([0u8; 2048], 2048u32);
                    if RegEnumValueW(h, i, Some(PWSTR(n.as_mut_ptr())), &mut nh, None, None, Some(a.as_mut_ptr()), Some(&mut ah)).is_err() {
                        break;
                    }
                    let s: Vec<u16> = a[..ah as usize].chunks_exact(2).map(|b| u16::from_le_bytes([b[0], b[1]])).take_while(|c| *c != 0).collect();
                    let fajl = gy.join(String::from_utf16_lossy(&s));
                    let nev = String::from_utf16_lossy(&n[..nh as usize]);
                    // „Cambria & Cambria Math (TrueType)”: a gyűjtemény első tagja.
                    let nev = nev.split(" (").next().unwrap_or("").split(" & ").next().unwrap_or("").trim().to_string();
                    let kit = fajl.extension().unwrap_or_default().to_string_lossy().to_lowercase();
                    if !nev.is_empty() && ["ttf", "ttc", "otf"].contains(&kit.as_str()) {
                        v.push((nev, fajl));
                    }
                }
                let _ = RegCloseKey(h);
            }
        }
        v.sort_by_key(|x| x.0.to_lowercase());
        v.dedup_by(|a, b| a.0 == b.0);
        v
    })
}

unsafe fn ikon_kep(h: HICON) -> Option<Kep> {
    unsafe {
        let mut ii = ICONINFO::default();
        GetIconInfo(h, &mut ii).ok()?;
        let dc = GetDC(None);
        let mut bi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER { biSize: size_of::<BITMAPINFOHEADER>() as u32, ..Default::default() },
            ..Default::default()
        };
        let mut ki = None;
        if GetDIBits(dc, ii.hbmColor, 0, 0, None, &mut bi, DIB_RGB_COLORS) != 0 {
            let (w, m) = (bi.bmiHeader.biWidth, bi.bmiHeader.biHeight.abs());
            bi.bmiHeader.biHeight = -m;
            bi.bmiHeader.biBitCount = 32;
            bi.bmiHeader.biCompression = BI_RGB.0;
            let mut b = vec![0u8; (w * m * 4) as usize];
            let n = GetDIBits(dc, ii.hbmColor, 0, m as u32, Some(b.as_mut_ptr() as *mut c_void), &mut bi, DIB_RGB_COLORS);
            if n != 0 {
                for p in b.chunks_exact_mut(4) {
                    p.swap(0, 2);
                }
                if b.chunks_exact(4).all(|p| p[3] == 0) {
                    b.chunks_exact_mut(4).for_each(|p| p[3] = 255);
                }
                ki = Some(Kep { szel: w as usize, mag: m as usize, rgba: b });
            }
        }
        ReleaseDC(None, dc);
        let _ = DeleteObject(ii.hbmColor.into());
        let _ = DeleteObject(ii.hbmMask.into());
        ki
    }
}

// ---- telepítés, belépések ----

use windows::Win32::Foundation::{CloseHandle, WAIT_OBJECT_0};
use windows::Win32::Security::Credentials::{CRED_PERSIST_LOCAL_MACHINE, CRED_TYPE_GENERIC, CREDENTIALW, CredDeleteW, CredFree, CredReadW, CredWriteW};
use windows::Win32::System::Com::{CoTaskMemFree, IPersistFile, STGM_READ};
use windows::Win32::System::Registry::{RegEnumKeyExW, KEY_WRITE, REG_DWORD, REG_OPTION_NON_VOLATILE, REG_SZ, RRF_RT_REG_SZ, RegCreateKeyExW, RegDeleteTreeW, RegGetValueW, RegSetValueExW};
use windows::Win32::System::Threading::{GetExitCodeProcess, INFINITE, WaitForSingleObject};
use windows::Win32::UI::Shell::{
    FOLDERID_Desktop, FOLDERID_Programs, FOS_PICKFOLDERS, FileOpenDialog, IFileOpenDialog, IShellLinkW, KF_FLAG_DEFAULT, SEE_MASK_NOCLOSEPROCESS,
    SHELLEXECUTEINFOW, SHGetKnownFolderPath, SIGDN_FILESYSPATH, ShellExecuteExW, ShellLink,
};
use windows::Win32::UI::WindowsAndMessaging::{IDNO, IDYES, MB_ICONERROR, MB_ICONINFORMATION, MB_ICONQUESTION, MB_YESNOCANCEL, MessageBoxW};
use windows::core::{GUID, Interface};

/// A Windows hitelesítőadat-kezelőjébe: csak ez a Windows-felhasználó olvashatja.
pub fn titok_ment(nev: &str, titok: &str) -> Result<(), String> {
    let mut n = szeles(OsStr::new(nev));
    let mut b = titok.as_bytes().to_vec();
    let c = CREDENTIALW {
        Type: CRED_TYPE_GENERIC,
        TargetName: PWSTR(n.as_mut_ptr()),
        CredentialBlobSize: b.len() as u32,
        CredentialBlob: b.as_mut_ptr(),
        Persist: CRED_PERSIST_LOCAL_MACHINE,
        ..Default::default()
    };
    unsafe { CredWriteW(&c, 0) }.map_err(|e| format!("A belépés nem jegyezhető meg: {}", e.message()))
}

pub fn titok_olvas(nev: &str) -> Option<String> {
    unsafe {
        let mut c: *mut CREDENTIALW = std::ptr::null_mut();
        CredReadW(&HSTRING::from(nev), CRED_TYPE_GENERIC, None, &mut c).ok()?;
        let b = std::slice::from_raw_parts((*c).CredentialBlob, (*c).CredentialBlobSize as usize).to_vec();
        CredFree(c as *const c_void);
        String::from_utf8(b).ok()
    }
}

pub fn titok_torol(nev: &str) {
    let _ = unsafe { CredDeleteW(&HSTRING::from(nev), CRED_TYPE_GENERIC, None) };
}

/// Weblap a felhasználó böngészőjében.
pub fn weblap(cim: &str) {
    if cim.starts_with("https://") {
        unsafe { ShellExecuteW(None, w!("open"), &HSTRING::from(cim), PCWSTR::null(), PCWSTR::null(), SW_SHOWNORMAL) };
    }
}

pub fn uzen(cim: &str, s: &str, jo: bool) {
    unsafe { MessageBoxW(None, &HSTRING::from(s), &HSTRING::from(cim), if jo { MB_ICONINFORMATION } else { MB_ICONERROR }) };
}

/// Igen, nem, vagy mégse.
pub fn kerdez(cim: &str, s: &str) -> Option<bool> {
    match unsafe { MessageBoxW(None, &HSTRING::from(s), &HSTRING::from(cim), MB_YESNOCANCEL | MB_ICONQUESTION) } {
        IDYES => Some(true),
        IDNO => Some(false),
        _ => None,
    }
}

/// Program indítása; `var`: megvárja, és a kilépési kódját adja. `None`: nem indult el.
pub fn indit(exe: &Path, par: &[&str], rendszergazda: bool, var: bool) -> Option<u32> {
    // Az útban nem lehet idézőjel; a végén álló \ megenné a záró idézőjelet.
    let p = par.iter().map(|x| format!("\"{}\"", x.trim_end_matches('\\'))).collect::<Vec<_>>().join(" ");
    let (f, p) = (HSTRING::from(exe.as_os_str()), HSTRING::from(p));
    let mut i = SHELLEXECUTEINFOW {
        cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_NOCLOSEPROCESS,
        lpVerb: if rendszergazda { w!("runas") } else { w!("open") },
        lpFile: PCWSTR(f.as_ptr()),
        lpParameters: PCWSTR(p.as_ptr()),
        nShow: SW_SHOWNORMAL.0,
        ..Default::default()
    };
    unsafe {
        ShellExecuteExW(&mut i).ok()?;
        let mut kod = 0;
        if var && WaitForSingleObject(i.hProcess, INFINITE) == WAIT_OBJECT_0 {
            GetExitCodeProcess(i.hProcess, &mut kod).ok()?;
        }
        let _ = CloseHandle(i.hProcess);
        Some(kod)
    }
}

fn ismert(id: &GUID) -> Option<PathBuf> {
    unsafe {
        let p = SHGetKnownFolderPath(id, KF_FLAG_DEFAULT, None).ok()?;
        let s = p.to_string().ok();
        CoTaskMemFree(Some(p.0 as _));
        s.map(PathBuf::from)
    }
}
pub fn asztal() -> Option<PathBuf> {
    ismert(&FOLDERID_Desktop)
}
pub fn startmenu() -> Option<PathBuf> {
    ismert(&FOLDERID_Programs)
}

pub fn parancsikon(lnk: &Path, exe: &Path) -> Result<(), String> {
    com_szal();
    (|| unsafe {
        let l: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_ALL)?;
        l.SetPath(&HSTRING::from(exe.as_os_str()))?;
        l.SetWorkingDirectory(&HSTRING::from(exe.parent().unwrap_or(exe).as_os_str()))?;
        l.SetDescription(w!("Discovery fájlkezelő"))?;
        l.cast::<IPersistFile>()?.Save(&HSTRING::from(lnk.as_os_str()), true)
    })()
    .map_err(|e| format!("a parancsikon nem készült el: {}", e.message()))
}

pub fn parancsikon_celja(lnk: &Path) -> Option<PathBuf> {
    com_szal();
    unsafe {
        let l: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_ALL).ok()?;
        l.cast::<IPersistFile>().ok()?.Load(&HSTRING::from(lnk.as_os_str()), STGM_READ).ok()?;
        let mut b = [0u16; 1024];
        l.GetPath(&mut b, std::ptr::null_mut(), 0).ok()?;
        Some(PathBuf::from(String::from_utf16_lossy(&b[..b.iter().position(|c| *c == 0)?])))
    }
}

pub fn mappat_valaszt(kezdo: &Path) -> Option<PathBuf> {
    unsafe {
        let d: IFileOpenDialog = CoCreateInstance(&FileOpenDialog, None, CLSCTX_ALL).ok()?;
        d.SetOptions(d.GetOptions().ok()? | FOS_PICKFOLDERS).ok()?;
        if let Some(k) = kezdo.ancestors().find(|p| p.is_dir())
            && let Ok(i) = SHCreateItemFromParsingName::<_, _, IShellItem>(&HSTRING::from(k.as_os_str()), None)
        {
            let _ = d.SetFolder(&i);
        }
        d.Show(None).ok()?;
        let n = d.GetResult().ok()?.GetDisplayName(SIGDN_FILESYSPATH).ok()?;
        let s = n.to_string().ok();
        CoTaskMemFree(Some(n.0 as _));
        s.map(PathBuf::from)
    }
}

const KULCS: PCWSTR = w!(r"Software\Microsoft\Windows\CurrentVersion\Uninstall\Discovery");

/// Bejegyzés a Gépház Alkalmazások listájába.
pub fn telepitest_bejegyez(hely: &Path, exe: &Path, verzio: &str) -> Result<(), String> {
    let kb = std::fs::metadata(exe).map_or(0, |m| m.len() / 1024) as u32;
    unsafe {
        let mut k = HKEY::default();
        RegCreateKeyExW(HKEY_CURRENT_USER, KULCS, None, None, REG_OPTION_NON_VOLATILE, KEY_WRITE, None, &mut k, None)
            .ok()
            .map_err(|e| format!("nem jegyezhető be: {}", e.message()))?;
        let e = exe.display();
        for (n, s) in [
            (w!("DisplayName"), "Discovery".to_string()),
            (w!("DisplayVersion"), verzio.into()),
            (w!("Publisher"), "Discovery".into()),
            (w!("InstallLocation"), hely.display().to_string()),
            (w!("DisplayIcon"), e.to_string()),
            (w!("UninstallString"), format!("\"{e}\" --eltavolit")),
        ] {
            let b: Vec<u8> = szeles(OsStr::new(&s)).iter().flat_map(|c| c.to_le_bytes()).collect();
            let _ = RegSetValueExW(k, n, None, REG_SZ, Some(&b));
        }
        for (n, x) in [(w!("EstimatedSize"), kb), (w!("NoModify"), 1), (w!("NoRepair"), 1)] {
            let _ = RegSetValueExW(k, n, None, REG_DWORD, Some(&x.to_le_bytes()));
        }
        let _ = RegCloseKey(k);
    }
    Ok(())
}

/// (hely, verzió), ha telepítve van.
pub fn telepitve() -> Option<(PathBuf, String)> {
    let olvas = |n: PCWSTR| unsafe {
        let mut b = [0u16; 1024];
        let mut m = size_of_val(&b) as u32;
        RegGetValueW(HKEY_CURRENT_USER, KULCS, n, RRF_RT_REG_SZ, None, Some(b.as_mut_ptr() as *mut c_void), Some(&mut m)).ok().ok()?;
        Some(String::from_utf16_lossy(&b[..b.iter().position(|c| *c == 0)?]))
    };
    Some((olvas(w!("InstallLocation"))?.into(), olvas(w!("DisplayVersion"))?))
}

pub fn telepitest_torol() {
    let _ = unsafe { RegDeleteTreeW(HKEY_CURRENT_USER, KULCS) };
}