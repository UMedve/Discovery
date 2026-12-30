#![windows_subsystem = "windows"]
//! Önkicsomagoló: a saját végéhez fűzött 7z adatot bontja ki.
//! Rákattintva kérdez. `/ki <mappa>`: kérdés nélkül oda, a meglévőt nem írja felül (kilépési kód: 0 rendben, 1 hiba).

#[path = "../../src/kozos.rs"]
mod kozos;

use kozos::{Eltolt, biztonsagos, hetz_kezdet};
use sevenz_rust2::{ArchiveReader, Error, Password};
use std::ffi::OsString;
use std::fs::{self, File};
use std::io::{self, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use windows::Win32::Globalization::GetUserDefaultUILanguage;
use windows::Win32::System::Com::{CLSCTX_ALL, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx, CoTaskMemFree};
use windows::Win32::UI::Shell::{
    FOS_PICKFOLDERS, FileOpenDialog, IFileOpenDialog, IProgressDialog, IShellItem, PROGDLG_AUTOTIME, PROGDLG_NORMAL,
    SHCreateItemFromParsingName, SIGDN_FILESYSPATH, ShellExecuteW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    IDNO, IDYES, MB_ICONERROR, MB_ICONQUESTION, MB_OK, MB_YESNOCANCEL, MESSAGEBOX_RESULT, MESSAGEBOX_STYLE, MessageBoxW, SW_SHOWNORMAL,
};
use windows::core::{GUID, HSTRING, PCWSTR};

/// A Windows saját folyamatjelző ablaka (CLSID_ProgressDialog).
const FOLYAMAT: GUID = GUID::from_u128(0xf8383852_fcd3_11d1_a6b9_006097df5bd4);

/// (magyar, német, angol): a Windows nyelve dönt.
fn sz(m: [&'static str; 3]) -> &'static str {
    match unsafe { GetUserDefaultUILanguage() } & 0x3ff {
        0x0e => m[0],
        0x07 => m[1],
        _ => m[2],
    }
}

fn uzen(cim: &str, s: &str, st: MESSAGEBOX_STYLE) -> MESSAGEBOX_RESULT {
    unsafe { MessageBoxW(None, &HSTRING::from(s), &HSTRING::from(cim), st) }
}

fn hosszu(p: &Path) -> PathBuf {
    let s = p.as_os_str().to_string_lossy();
    let mut o = OsString::new();
    if s.starts_with(r"\\?\") {
        return p.into();
    } else if let Some(h) = s.strip_prefix(r"\\") {
        o.push(r"\\?\UNC\");
        o.push(h);
    } else {
        o.push(r"\\?\");
        o.push(p);
    }
    o.into()
}

fn zona(p: &Path) -> PathBuf {
    let mut o = hosszu(p).into_os_string();
    o.push(":Zone.Identifier");
    o.into()
}

struct Kibonto<'a> {
    cel: PathBuf,
    /// Mi legyen a meglévővel; semmi: kérdezni kell.
    felulir: Option<bool>,
    kerdez: &'a mut dyn FnMut(&Path) -> Option<bool>,
    /// (kész bájt, a fájl neve) → hamis: megszakítás
    jelez: &'a mut dyn FnMut(u64, &str) -> bool,
    kesz: u64,
    hibak: Vec<String>,
}

fn megse() -> Error {
    Error::Other("megse".into())
}

impl Kibonto<'_> {
    fn egy(&mut self, nev: &str, mappa: bool, ido: Option<std::time::SystemTime>, z: Option<&[u8]>, be: &mut dyn Read) -> Result<(), Error> {
        let Some(n) = biztonsagos(nev) else {
            let s = sz(["veszélyes vagy hibás név", "gefährlicher oder ungültiger Name", "unsafe or invalid name"]);
            self.hibak.push(format!("{nev}: {s}"));
            return Ok(());
        };
        if !(self.jelez)(self.kesz, &n) {
            return Err(megse());
        }
        let d = self.cel.join(n.replace('/', "\\"));
        let szulo = if mappa { &d } else { d.parent().unwrap_or(&self.cel) };
        if let Err(e) = fs::create_dir_all(hosszu(szulo)) {
            self.hibak.push(format!("{}: {e}", szulo.display()));
            return Ok(());
        }
        if mappa {
            return Ok(());
        }
        let van = fs::symlink_metadata(hosszu(&d)).ok();
        if van.as_ref().is_some_and(|m| m.is_dir()) {
            let s = sz(["itt ilyen nevű mappa van", "ein Ordner mit diesem Namen existiert", "a folder with this name exists"]);
            self.hibak.push(format!("{}: {s}", d.display()));
            return Ok(());
        }
        if van.is_some() {
            if self.felulir.is_none() {
                self.felulir = Some((self.kerdez)(&d).ok_or_else(megse)?);
            }
            if self.felulir == Some(false) {
                return Ok(());
            }
        }
        // Ideiglenes néven készül: félkész fájl nem marad, a régi csak a kész új után tűnik el.
        let t = d.with_file_name(format!("~kicsomagolo-{}.tmp", std::process::id()));
        let mut ki = match File::create(hosszu(&t)) {
            Ok(k) => k,
            Err(e) => {
                self.hibak.push(format!("{}: {e}", d.display()));
                return Ok(());
            }
        };
        let mut b = vec![0u8; 256 * 1024];
        let r: Result<(), Error> = loop {
            match be.read(&mut b) {
                Ok(0) => break Ok(()),
                Ok(k) => {
                    if let Err(e) = ki.write_all(&b[..k]) {
                        break Err(e.into());
                    }
                    self.kesz += k as u64;
                    if !(self.jelez)(self.kesz, &n) {
                        break Err(megse());
                    }
                }
                Err(e) => break Err(e.into()),
            }
        };
        if let Err(e) = r {
            drop(ki);
            let _ = fs::remove_file(hosszu(&t));
            return Err(e);
        }
        if let Some(z) = z {
            let _ = fs::write(zona(&t), z);
        }
        if let Some(i) = ido {
            let _ = ki.set_modified(i);
        }
        drop(ki);
        if let Err(e) = fs::rename(hosszu(&t), hosszu(&d)) {
            let _ = fs::remove_file(hosszu(&t));
            self.hibak.push(format!("{}: {e}", d.display()));
        }
        Ok(())
    }
}

type Olvaso = ArchiveReader<Eltolt<BufReader<File>>>;

fn nyit(en: &Path) -> Result<Olvaso, String> {
    let serult = || {
        sz(["A csomag sérült vagy hiányos. Töltsd le újra.", "Das Paket ist beschädigt oder unvollständig.", "The package is damaged or incomplete."])
            .to_string()
    };
    let mut f = BufReader::new(File::open(en).map_err(|e| e.to_string())?);
    let k = hetz_kezdet(&mut f).ok().flatten().ok_or_else(serult)?;
    let r = Eltolt::uj(f, k).map_err(|e: io::Error| e.to_string())?;
    ArchiveReader::new(r, Password::empty()).map_err(|_| serult())
}

fn mappat_kerdez(kezdo: &Path) -> Option<PathBuf> {
    unsafe {
        let d: IFileOpenDialog = CoCreateInstance(&FileOpenDialog, None, CLSCTX_ALL).ok()?;
        d.SetOptions(d.GetOptions().ok()? | FOS_PICKFOLDERS).ok()?;
        if let Ok(i) = SHCreateItemFromParsingName::<_, _, IShellItem>(&HSTRING::from(kezdo.as_os_str()), None) {
            let _ = d.SetFolder(&i);
        }
        d.Show(None).ok()?;
        let n = d.GetResult().ok()?.GetDisplayName(SIGDN_FILESYSPATH).ok()?;
        let s = n.to_string().ok();
        CoTaskMemFree(Some(n.0 as _));
        s.map(PathBuf::from)
    }
}

fn main() {
    let en = std::env::current_exe().unwrap_or_default();
    let nev = en.file_stem().unwrap_or_default().to_string_lossy().into_owned();
    let a: Vec<OsString> = std::env::args_os().skip(1).collect();
    let csendes = (a.len() == 2 && a[0] == "/ki").then(|| PathBuf::from(&a[1]));
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
    }
    let hibaval = |s: &str| -> ! {
        if csendes.is_none() {
            uzen(&nev, s, MB_OK | MB_ICONERROR);
        }
        std::process::exit(1)
    };
    let mut z = nyit(&en).unwrap_or_else(|e| hibaval(&e));
    let fajlok = &z.archive().files;
    let ossz: u64 = fajlok.iter().map(|f| f.size).sum();
    let mappa = en.parent().unwrap_or(Path::new(".")).to_path_buf();
    // Ha a csomagban egyetlen mappa van, azt nem tesszük még egy ugyanolyanba.
    let mut felsok: Vec<String> = fajlok.iter().filter_map(|f| f.name.split(['/', '\\']).next()).map(String::from).collect();
    felsok.sort();
    felsok.dedup();
    let felso = match &felsok[..] {
        [n] if fajlok.iter().any(|f| f.name.len() > n.len() || f.is_directory) => biztonsagos(n),
        _ => None,
    };
    let cel = match &csendes {
        Some(c) => std::path::absolute(c).unwrap_or(c.clone()),
        None => {
            let alap = if felso.is_some() { mappa.clone() } else { mappa.join(&nev) };
            let lathato = felso.as_ref().map_or(alap.clone(), |f| mappa.join(f));
            let s = format!(
                "{}\n\n{}\n\n{}",
                sz(["Kicsomagolás ide?", "Hierher entpacken?", "Extract to this folder?"]),
                lathato.display(),
                sz(["Igen: ide.  Nem: másik mappát választok.", "Ja: hierher.  Nein: anderen Ordner wählen.", "Yes: here.  No: choose another folder."])
            );
            match uzen(&nev, &s, MB_YESNOCANCEL | MB_ICONQUESTION) {
                IDYES => alap,
                IDNO => match mappat_kerdez(&mappa) {
                    Some(m) => m,
                    None => return,
                },
                _ => return,
            }
        }
    };
    let zon = fs::read(zona(&en)).ok();
    let p: Option<IProgressDialog> = if csendes.is_none() { unsafe { CoCreateInstance(&FOLYAMAT, None, CLSCTX_ALL).ok() } } else { None };
    if let Some(p) = &p {
        unsafe {
            let _ = p.SetTitle(&HSTRING::from(nev.as_str()));
            let _ = p.SetLine(1, &HSTRING::from(sz(["Kicsomagolás…", "Entpacken…", "Extracting…"])), false, None);
            let _ = p.StartProgressDialog(None, None, PROGDLG_NORMAL | PROGDLG_AUTOTIME, None);
        }
    }
    let mut utolso = String::new();
    let mut jelez = |k: u64, n: &str| {
        let Some(p) = &p else { return true };
        unsafe {
            if utolso != n {
                utolso = n.into();
                let _ = p.SetLine(2, &HSTRING::from(n), true, None);
            }
            let _ = p.SetProgress64(k, ossz.max(1));
            !p.HasUserCancelled().as_bool()
        }
    };
    let csend = csendes.is_some();
    let mut kerdez = |d: &Path| {
        if csend {
            return Some(false);
        }
        let s = format!(
            "{}\n\n{}\n\n{}",
            sz(["Van már ilyen fájl:", "Datei existiert bereits:", "File already exists:"]),
            d.display(),
            sz([
                "Igen: a meglévőket felülírja.  Nem: a meglévők maradnak.",
                "Ja: vorhandene überschreiben.  Nein: vorhandene behalten.",
                "Yes: overwrite existing files.  No: keep existing files."
            ])
        );
        match uzen(&nev, &s, MB_YESNOCANCEL | MB_ICONQUESTION) {
            IDYES => Some(true),
            IDNO => Some(false),
            _ => None,
        }
    };
    let mut k = Kibonto { cel: cel.clone(), felulir: None, kerdez: &mut kerdez, jelez: &mut jelez, kesz: 0, hibak: vec![] };
    let r = z.for_each_entries(|e, be| {
        if e.is_anti_item {
            return Ok(true);
        }
        let ido = e.has_last_modified_date.then(|| e.last_modified_date.into());
        k.egy(&e.name, e.is_directory, ido, zon.as_deref(), be).map(|_| true)
    });
    let mut hibak = k.hibak;
    if let Some(p) = &p {
        unsafe {
            let _ = p.StopProgressDialog();
        }
    }
    match r {
        Err(Error::Other(s)) if s == "megse" => std::process::exit(1),
        Err(Error::Io(e, _)) if e.raw_os_error().is_some() => hibak.push(e.to_string()),
        Err(_) => hibak.push(
            sz(["A csomag sérült, a kicsomagolás félbeszakadt.", "Das Paket ist beschädigt, abgebrochen.", "The package is damaged, extraction stopped."])
                .into(),
        ),
        Ok(()) => {}
    }
    if !hibak.is_empty() {
        let n = hibak.len();
        hibak.truncate(12);
        hibaval(&format!("{} ({n}):\n\n{}", sz(["Hibák", "Fehler", "Errors"]), hibak.join("\n")));
    }
    if csendes.is_none() {
        let m = felso.map_or(cel.clone(), |f| cel.join(f));
        unsafe { ShellExecuteW(None, PCWSTR::null(), &HSTRING::from(m.as_os_str()), PCWSTR::null(), PCWSTR::null(), SW_SHOWNORMAL) };
    }
}
