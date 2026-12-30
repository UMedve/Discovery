//! A fájlműveletek motorja. Alapszabályok:
//! - meglévő fájl csak kérdés után íródik felül, és csak akkor, amikor az új már készen áll
//!   (ideiglenes néven készül, a végén kap nevet);
//! - áthelyezésnél az eredeti csak a bájtról bájtra ellenőrzött másolat (vagy csomag) után törlődik;
//! - hivatkozás (junction, symlink) mögé nem megy be.

use crate::github::{self, Belepes, Tarolo};
use crate::hetz::Tomorites;
pub use crate::kozos::nev_hiba;
use crate::win;
use std::fs::{self, File};
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, Mutex};
use std::time::SystemTime;

#[derive(Clone, Debug)]
pub enum Feladat {
    /// (forrás, pontos cél) párok; masolva: egy köteten belül is másolás és összehasonlítás, nem átnevezés.
    Masol { parok: Vec<(PathBuf, PathBuf)>, mozgat: bool, masolva: bool },
    /// egleg: nem a Lomtárba.
    Torol { utak: Vec<PathBuf>, ablak: isize, vegleg: bool },
    /// `nevek`: a zipen belüli teljes nevek; `alap`: a mappa, amelyhez képest kibontjuk.
    Kicsomagol { zip: PathBuf, nevek: Vec<String>, alap: String, cel: PathBuf },
    Becsomagol { utak: Vec<PathBuf>, zip: PathBuf, mod_: Tomorites, mozgat: bool },
    Github { belepes: Belepes, tarolo: Tarolo },
}

impl Feladat {
    pub fn cim(&self) -> &'static str {
        match self {
            Feladat::Masol { mozgat: false, .. } => "Másolás",
            Feladat::Masol { .. } => "Áthelyezés",
            Feladat::Torol { vegleg: true, .. } => "Végleges törlés",
            Feladat::Torol { .. } => "Törlés",
            Feladat::Kicsomagol { .. } => "Kicsomagolás",
            Feladat::Github { .. } => "Letöltés a GitHubról",
            Feladat::Becsomagol { mozgat: true, .. } => "Tömörítve áthelyezés",
            Feladat::Becsomagol { .. } => "Becsomagolás",
        }
    }
}

#[derive(Default)]
pub struct Haladas {
    pub bajt: Arc<AtomicU64>,
    pub ossz_bajt: AtomicU64,
    pub db: AtomicU64,
    pub ossz_db: AtomicU64,
    pub megse: Arc<AtomicBool>,
    pub most: Mutex<String>,
}

#[derive(Clone, Debug)]
pub struct Utkozes {
    pub cel: PathBuf,
    pub uj_meret: u64,
    pub uj_ido: Option<SystemTime>,
    pub regi_meret: u64,
    pub regi_ido: Option<SystemTime>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Valasz {
    Felulir,
    FelulirMind,
    Kihagy,
    KihagyMind,
    UjabbMind,
    Mindketto,
    MindkettoMind,
    Megse,
}

#[derive(Debug)]
pub struct Megse;
type Lepes = Result<bool, Megse>; // Ok(true): kész; Ok(false): kimaradt vagy hibás

pub struct Munka {
    pub h: Arc<Haladas>,
    pub kerdez: Box<dyn FnMut(Utkozes) -> Valasz + Send>,
    mind: Option<Valasz>,
    pub hibak: Vec<String>,
    pub kihagyva: usize,
    pub kesz: usize,
    pub megszakitva: bool,
    /// Letöltésnél a kész csomag, amit meg kell nyitni.
    pub eredmeny: Option<PathBuf>,
    /// Próbákhoz: úgy viselkedik, mintha a cél mindig másik köteten volna.
    pub mindig_masol: bool,
    /// Próbákhoz: a kész másolat vagy csomag és az összehasonlítás között fut le.
    pub kozben: Option<Box<dyn FnMut(&Path) + Send>>,
    szamlalo: u32,
    /// Aminek kész és ellenőrzött a másolata; csak akkor törlődik, ha az egész áthelyezés hibátlan.
    torlendo: Vec<Eredeti>,
}

/// Egy eredeti: a helye, a neve a csomagban (másolásnál üres), az adatai a másolás előtt.
pub type Eredeti = (PathBuf, String, fs::Metadata);

pub enum Dontes {
    Ir { cel: PathBuf, felulir: bool },
    Kihagy,
}

pub fn hiba_szoveg(e: &io::Error) -> String {
    match e.raw_os_error() {
        Some(5) => "nincs hozzá jogosultság, vagy írásvédett".into(),
        Some(32) | Some(33) => "egy másik program használja".into(),
        Some(39) | Some(112) => "megtelt a céllemez".into(),
        Some(80) | Some(183) => "a cél közben létrejött".into(),
        Some(2) | Some(3) => "már nem található".into(),
        Some(223) => "a fájl túl nagy a céllemez fájlrendszeréhez".into(),
        _ => {
            let s = e.to_string();
            s.split(" (os error").next().unwrap_or(&s).trim().to_string()
        }
    }
}

fn betelt(e: &io::Error) -> bool {
    matches!(e.raw_os_error(), Some(39) | Some(112))
}

pub fn letezik(p: &Path) -> bool {
    fs::symlink_metadata(win::hosszu(p)).is_ok()
}

/// A valódi hely; ha az út vége még nincs meg, a meglévő őséből számolva.
fn valodi(p: &Path) -> Option<PathBuf> {
    let p = win::hosszu(p);
    if let Ok(v) = fs::canonicalize(&p) {
        return Some(v);
    }
    Some(valodi(p.parent()?)?.join(p.file_name()?))
}

fn kisbetus(p: &Path) -> String {
    p.to_string_lossy().to_lowercase()
}

/// `b` ugyanaz, mint `a`, vagy azon belül van.
pub fn benne(a: &Path, b: &Path) -> bool {
    let (Some(a), Some(b)) = (valodi(a), valodi(b)) else { return false };
    let (a, b) = (kisbetus(&a), kisbetus(&b));
    b == a || b.starts_with(&format!("{}\\", a.trim_end_matches('\\')))
}

/// „név (2).txt”, az első szabad számmal.
pub fn szabad_nev(p: &Path) -> PathBuf {
    let to = p.file_stem().unwrap_or_default().to_string_lossy().into_owned();
    let ki = p.extension().map(|k| format!(".{}", k.to_string_lossy())).unwrap_or_default();
    (2..).map(|i| p.with_file_name(format!("{to} ({i}){ki}"))).find(|u| !letezik(u)).unwrap()
}

/// A beírt célból a pontos célok. Több forrásnál a cél mindig mappa. Egynél: ha a beírt út vége
/// a forrás neve, az a pontos cél; ha meglévő mappa vagy `\`-re végződik, abba kerül; különben új név.
pub fn celok(forras: &[PathBuf], beirt: &str, alap: &Path) -> Result<Vec<(PathBuf, PathBuf)>, String> {
    let b = beirt.trim().trim_matches('"').replace('/', "\\");
    if b.is_empty() {
        return Err("Nincs cél megadva.".into());
    }
    let mut cel = alap.join(&b);
    if b.starts_with('\\') && !b.starts_with(r"\\") {
        return Err("A célhoz add meg a meghajtót is.".into());
    }
    // „C:mappa” alak: a meghajtó aktuális mappájához képest értendő, félreérthető.
    if b.len() >= 2 && b.as_bytes()[1] == b':' && b.as_bytes().get(2) != Some(&b'\\') {
        if b.len() > 2 {
            return Err("A meghajtó betűje után \\ kell.".into());
        }
        cel = PathBuf::from(format!("{b}\\"));
    }
    for r in cel.components() {
        match r {
            std::path::Component::Normal(n) => {
                if let Some(h) = nev_hiba(&n.to_string_lossy()) {
                    return Err(h.into());
                }
            }
            std::path::Component::ParentDir => return Err("A célban nem állhat „..”.".into()),
            _ => {}
        }
    }
    let ebbe = |f: &PathBuf| f.file_name().map(|n| cel.join(n)).ok_or_else(|| "Meghajtó nem másolható.".to_string());
    if let [f] = forras {
        let azonos = f.file_name().zip(cel.file_name()).is_some_and(|(a, b)| {
            a.to_string_lossy().to_lowercase() == b.to_string_lossy().to_lowercase()
        });
        let pontos = !b.ends_with('\\') && (azonos || !cel.is_dir());
        return Ok(vec![(f.clone(), if pontos { cel } else { ebbe(f)? })]);
    }
    forras.iter().map(|f| Ok((f.clone(), ebbe(f)?))).collect()
}

/// Egy mappa teljes mérete; hivatkozás mögé nem megy be.
pub fn mappameret(p: &Path, megse: &AtomicBool) -> (u64, u64) {
    let (mut m, mut n) = (0, 0);
    let mut verem = vec![win::hosszu(p)];
    while let Some(d) = verem.pop() {
        if megse.load(Relaxed) {
            break;
        }
        for e in fs::read_dir(d).into_iter().flatten().flatten() {
            let Ok(md) = e.metadata() else { continue };
            if md.is_dir() {
                verem.push(e.path());
            } else {
                n += 1;
                if !md.is_symlink() {
                    m += md.len();
                }
            }
        }
    }
    (m, n)
}

impl Munka {
    pub fn uj(h: Arc<Haladas>, kerdez: Box<dyn FnMut(Utkozes) -> Valasz + Send>) -> Self {
        Munka { h, kerdez, mind: None, hibak: vec![], kihagyva: 0, kesz: 0, megszakitva: false, eredmeny: None, mindig_masol: false, kozben: None, szamlalo: 0, torlendo: vec![] }
    }

    pub fn futtat(&mut self, f: &Feladat) {
        let r = match f {
            Feladat::Masol { parok, mozgat, masolva } => {
                self.mindig_masol |= *masolva;
                self.masolas(parok, *mozgat)
            }
            Feladat::Torol { utak, vegleg: true, .. } => self.vegleg_torol(utak),
            Feladat::Torol { utak, ablak, .. } => {
                self.h.ossz_db.store(utak.len() as u64, Relaxed);
                *self.h.most.lock().unwrap() = "Lomtárba…".into();
                match win::lomtarba(utak, *ablak) {
                    Ok(()) => self.kesz += utak.len(),
                    Err(e) => self.hibak.push(e),
                }
                Ok(true)
            }
            Feladat::Kicsomagol { zip, nevek, alap, cel } => self.kicsomagol(zip, nevek, alap, cel),
            Feladat::Github { belepes, tarolo } => self.github(belepes, tarolo, &github::mappa()),
            Feladat::Becsomagol { utak, zip, mod_, mozgat } => self.becsomagol(utak, zip, *mod_, *mozgat),
        };
        if r.is_err() {
            self.megszakitva = true;
        }
    }

    pub fn hiba(&mut self, p: &Path, s: impl std::fmt::Display) {
        self.hibak.push(format!("{}: {s}", win::rovid(p).display()));
    }

    /// Hiba feljegyzése; megtelt lemeznél az egész munka megáll.
    pub fn io_hiba(&mut self, p: &Path, e: &io::Error) -> Lepes {
        self.hiba(p, hiba_szoveg(e));
        if betelt(e) { Err(Megse) } else { Ok(false) }
    }

    pub fn el(&self) -> Result<(), Megse> {
        if self.h.megse.load(Relaxed) { Err(Megse) } else { Ok(()) }
    }

    pub fn most(&self, p: &Path) {
        *self.h.most.lock().unwrap() = win::rovid(p).display().to_string();
    }

    fn masolas(&mut self, parok: &[(PathBuf, PathBuf)], mozgat: bool) -> Lepes {
        // Egy köteten belül az áthelyezés csak átnevezés: ezek előre, hogy ne kelljen felmérni őket.
        let mut marad = vec![];
        let hibak = self.hibak.len();
        // Áthelyezésnél az összehasonlítás még egyszer végigolvassa.
        let menet = if mozgat { 2 } else { 1 };
        for (s, d) in parok {
            self.el()?;
            if mozgat && !self.mindig_masol && !letezik(d) && !benne(s, d) && self.szulo_kesz(d) {
                match win::atnevez(s, d, false) {
                    Ok(()) => {
                        self.kesz += 1;
                        continue;
                    }
                    Err(e) if e.raw_os_error() == Some(win::MASIK_KOTET) => {}
                    Err(e) => {
                        self.io_hiba(s, &e)?;
                        continue;
                    }
                }
            }
            marad.push((s.clone(), d.clone()));
        }
        for (s, _) in &marad {
            self.el()?;
            let (m, n) = match fs::symlink_metadata(win::hosszu(s)) {
                Ok(md) if md.is_dir() => mappameret(s, &self.h.megse),
                Ok(md) => (md.len(), 1),
                _ => (0, 0),
            };
            self.h.ossz_bajt.fetch_add(menet * m, Relaxed);
            self.h.ossz_db.fetch_add(n, Relaxed);
        }
        for (s, d) in &marad {
            if !self.szulo_kesz(d) {
                self.hiba(d, "a célmappa nem hozható létre");
                continue;
            }
            self.egy(s, d, mozgat)?;
        }
        let t = std::mem::take(&mut self.torlendo);
        if !t.is_empty() {
            if self.hibak.len() > hibak {
                self.hibak.push("Hiba miatt semmi nem törlődött: a lemásolt fájlok eredetije is a helyén maradt.".into());
            } else {
                self.eredetik_torlese(&t)?;
            }
        }
        Ok(true)
    }

    fn szulo_kesz(&self, d: &Path) -> bool {
        d.parent().is_some_and(|p| {
            let p = win::hosszu(p);
            p.is_dir() || fs::create_dir_all(p).is_ok()
        })
    }

    fn egy(&mut self, s: &Path, d: &Path, mozgat: bool) -> Lepes {
        self.el()?;
        self.most(s);
        let sh = win::hosszu(s);
        let md = match fs::symlink_metadata(&sh) {
            Ok(m) => m,
            Err(e) => return self.io_hiba(s, &e),
        };
        if md.is_symlink() {
            // Magát a hivatkozást egy köteten belül át lehet tenni; a mögötte lévőt nem másoljuk.
            if mozgat && !letezik(d) && !self.mindig_masol && win::atnevez(s, d, false).is_ok() {
                self.kesz += 1;
                return Ok(true);
            }
            self.hiba(s, "hivatkozás, a program nem másolja");
            return Ok(false);
        }
        if letezik(d) && benne(s, d) && benne(d, s) {
            // Ugyanaz a fájl: csak a kis- és nagybetű átírása értelmes.
            if mozgat && s.parent() == d.parent() && s.file_name() != d.file_name() {
                return match win::atnevez(s, d, false) {
                    Ok(()) => {
                        self.kesz += 1;
                        Ok(true)
                    }
                    Err(e) => self.io_hiba(s, &e),
                };
            }
            self.hiba(s, "a forrás és a cél ugyanaz");
            return Ok(false);
        }
        if md.is_dir() { self.mappa(s, d, mozgat) } else { self.fajl(s, d, &md, mozgat) }
    }

    fn mappa(&mut self, s: &Path, d: &Path, mozgat: bool) -> Lepes {
        if benne(s, d) {
            self.hiba(s, "mappa nem tehető saját magába");
            return Ok(false);
        }
        let dh = win::hosszu(d);
        let uj = !letezik(d);
        if uj {
            if let Err(e) = fs::create_dir(&dh) {
                return self.io_hiba(d, &e);
            }
        } else if !dh.is_dir() {
            self.hiba(d, "itt már van egy ilyen nevű fájl, a mappa nem írhatja felül");
            return Ok(false);
        }
        let lista = match fs::read_dir(win::hosszu(s)) {
            Ok(l) => l,
            Err(e) => return self.io_hiba(s, &e),
        };
        let mut mind = true;
        let eddig = self.torlendo.len();
        for e in lista {
            match e {
                Ok(e) => {
                    let n = e.file_name();
                    mind &= self.egy(&s.join(&n), &d.join(&n), mozgat)?;
                }
                Err(e) => {
                    mind = false;
                    self.io_hiba(s, &e)?;
                }
            }
        }
        if uj {
            mappa_ido(s, d);
        }
        if mozgat && mind {
            // Ha van benne lemásolt fájl, a mappa is csak azzal együtt, a végén törlődhet.
            if self.torlendo.len() > eddig || self.mindig_masol {
                if let Ok(md) = fs::symlink_metadata(win::hosszu(s)) {
                    self.torlendo.push((s.to_path_buf(), String::new(), md));
                }
                return Ok(true);
            }
            // Csak üres mappát töröl; ha közben került bele valami, megmarad.
            if let Err(e) = torol_mappa(&win::hosszu(s)) {
                return self.io_hiba(s, &e);
            }
        }
        Ok(mind)
    }

    fn fajl(&mut self, s: &Path, d: &Path, md: &fs::Metadata, mozgat: bool) -> Lepes {
        let meret = md.len();
        let kezdet = self.h.bajt.load(Relaxed);
        let vege = kezdet + if mozgat { 2 * meret } else { meret };
        let Dontes::Ir { cel, felulir } = self.dont(d, meret, md.modified().ok())? else {
            self.h.bajt.store(vege, Relaxed);
            self.h.db.fetch_add(1, Relaxed);
            return Ok(false);
        };
        let r = self.fajl_belso(s, &cel, felulir, md, mozgat, kezdet);
        self.h.bajt.store(vege, Relaxed);
        self.h.db.fetch_add(1, Relaxed);
        r
    }

    fn fajl_belso(&mut self, s: &Path, d: &Path, felulir: bool, md: &fs::Metadata, mozgat: bool, kezdet: u64) -> Lepes {
        if mozgat && !self.mindig_masol {
            match win::atnevez(s, d, felulir) {
                Ok(()) => {
                    self.kesz += 1;
                    return Ok(true);
                }
                Err(e) if e.raw_os_error() == Some(win::MASIK_KOTET) => {}
                Err(e) => return self.io_hiba(s, &e),
            }
        }
        let t = self.ideiglenes(d);
        let h = self.h.clone();
        let r = win::masol(s, &t, &mut |k| {
            h.bajt.store(kezdet + k, Relaxed);
            !h.megse.load(Relaxed)
        });
        if let Err(e) = r {
            eldob(&t);
            if e.raw_os_error() == Some(win::MEGSZAKITVA) {
                return Err(Megse);
            }
            return self.io_hiba(s, &e);
        }
        if mozgat {
            if let Some(k) = &mut self.kozben {
                k(&t);
            }
            win::gyorsitotar_ki(&t);
            *self.h.most.lock().unwrap() = format!("Összehasonlítás: {}", win::rovid(s).display());
            let egyezik = File::open(win::hosszu(&t)).and_then(|mut f| self.azonos_tartalom(s, &mut f));
            let valtozott = fs::symlink_metadata(win::hosszu(s))
                .map_or(true, |m| m.len() != md.len() || m.modified().ok() != md.modified().ok());
            if self.h.megse.load(Relaxed) {
                eldob(&t);
                return Err(Megse);
            }
            if valtozott || !matches!(egyezik, Ok(true)) {
                eldob(&t);
                self.hiba(s, "a másolat nem egyezik az eredetivel, az eredeti a helyén maradt");
                return Ok(false);
            }
        }
        if !self.nevet_kap(&t, d, felulir)? {
            return Ok(false);
        }
        if mozgat {
            self.torlendo.push((s.to_path_buf(), String::new(), md.clone()));
        }
        self.kesz += 1;
        Ok(true)
    }

    /// Ideiglenes név a cél mellett.
    pub fn ideiglenes(&mut self, d: &Path) -> PathBuf {
        loop {
            self.szamlalo += 1;
            let t = d.with_file_name(format!("~discovery-{}-{}.tmp", std::process::id(), self.szamlalo));
            if !letezik(&t) {
                return t;
            }
        }
    }

    /// A kész ideiglenes fájl megkapja a végleges nevét.
    pub fn nevet_kap(&mut self, t: &Path, d: &Path, felulir: bool) -> Lepes {
        match win::atnevez(t, d, felulir) {
            Ok(()) => Ok(true),
            Err(e) => {
                eldob(t);
                self.io_hiba(d, &e)
            }
        }
    }

    /// Bájtról bájtra: a fájl és a másolata, vagy ami a csomagból kijön.
    pub fn azonos_tartalom(&self, a: &Path, mut fb: &mut dyn Read) -> io::Result<bool> {
        let mut fa = File::open(win::hosszu(a))?;
        let (mut ba, mut bb) = (vec![0u8; 1 << 20], vec![0u8; 1 << 20]);
        loop {
            let n = teljes(&mut fa, &mut ba)?;
            let m = teljes(&mut fb, &mut bb)?;
            if n != m || ba[..n] != bb[..m] {
                return Ok(false);
            }
            self.h.bajt.fetch_add(n as u64, Relaxed);
            if n == 0 || self.h.megse.load(Relaxed) {
                return Ok(n == 0);
            }
        }
    }

    fn vegleg_torol(&mut self, utak: &[PathBuf]) -> Lepes {
        for u in utak {
            self.el()?;
            let (m, n) = match fs::symlink_metadata(win::hosszu(u)) {
                Ok(md) if md.is_dir() => mappameret(u, &self.h.megse),
                Ok(md) => (md.len(), 1),
                _ => (0, 0),
            };
            self.h.ossz_bajt.fetch_add(m, Relaxed);
            self.h.ossz_db.fetch_add(n, Relaxed);
        }
        for u in utak {
            if self.vegleg_egy(u)? {
                self.kesz += 1;
            }
        }
        Ok(true)
    }

    /// Hivatkozásnál csak magát a hivatkozást törli, a mögötte lévőt soha.
    fn vegleg_egy(&mut self, p: &Path) -> Lepes {
        use std::os::windows::fs::FileTypeExt;
        self.el()?;
        self.most(p);
        let ph = win::hosszu(p);
        let md = match fs::symlink_metadata(&ph) {
            Ok(m) => m,
            Err(e) => return self.io_hiba(p, &e),
        };
        let mut mind = true;
        let r = if md.is_dir() {
            match fs::read_dir(&ph) {
                Ok(l) => {
                    for e in l {
                        match e {
                            Ok(e) => mind &= self.vegleg_egy(&p.join(e.file_name()))?,
                            Err(e) => mind = self.io_hiba(p, &e)?,
                        }
                    }
                }
                Err(e) => return self.io_hiba(p, &e),
            }
            // Ha valami bent maradt, arról már szóltunk.
            if !mind {
                return Ok(false);
            }
            torol_mappa(&ph)
        } else {
            let r = if md.file_type().is_symlink_dir() { fs::remove_dir(&ph) } else { torol_fajl(&ph) };
            self.h.db.fetch_add(1, Relaxed);
            if !md.is_symlink() {
                self.h.bajt.fetch_add(md.len(), Relaxed);
            }
            r
        };
        match r {
            Ok(()) => Ok(true),
            Err(e) => self.io_hiba(p, &e),
        }
    }

    /// Mi legyen, ha a cél már létezik.
    pub fn dont(&mut self, d: &Path, meret: u64, ido: Option<SystemTime>) -> Result<Dontes, Megse> {
        let Ok(r) = fs::symlink_metadata(win::hosszu(d)) else {
            return Ok(Dontes::Ir { cel: d.to_path_buf(), felulir: false });
        };
        if r.is_dir() {
            self.hiba(d, "itt már van egy ilyen nevű mappa, a fájl nem írhatja felül");
            return Ok(Dontes::Kihagy);
        }
        let v = match self.mind {
            Some(v) => v,
            None => (self.kerdez)(Utkozes {
                cel: win::rovid(d),
                uj_meret: meret,
                uj_ido: ido,
                regi_meret: r.len(),
                regi_ido: r.modified().ok(),
            }),
        };
        if matches!(v, Valasz::FelulirMind | Valasz::KihagyMind | Valasz::UjabbMind | Valasz::MindkettoMind) {
            self.mind = Some(v);
        }
        let ir = Dontes::Ir { cel: d.to_path_buf(), felulir: true };
        let ki = match v {
            Valasz::Felulir | Valasz::FelulirMind => ir,
            // Ismeretlen időnél nem írunk felül.
            Valasz::UjabbMind if ido.zip(r.modified().ok()).is_some_and(|(u, g)| u > g) => ir,
            Valasz::Mindketto | Valasz::MindkettoMind => Dontes::Ir { cel: szabad_nev(d), felulir: false },
            Valasz::Megse => return Err(Megse),
            _ => Dontes::Kihagy,
        };
        if matches!(ki, Dontes::Kihagy) {
            self.kihagyva += 1;
        }
        Ok(ki)
    }
}

fn teljes(f: &mut (impl Read + ?Sized), b: &mut [u8]) -> io::Result<usize> {
    let mut n = 0;
    while n < b.len() {
        match f.read(&mut b[n..])? {
            0 => break,
            k => n += k,
        }
    }
    Ok(n)
}

/// Üres mappát töröl, írásvédettet is.
pub fn torol_mappa(p: &Path) -> io::Result<()> {
    if let Err(e) = fs::remove_dir(p) {
        let mut j = fs::symlink_metadata(p)?.permissions();
        if !j.readonly() || e.raw_os_error() != Some(5) {
            return Err(e);
        }
        #[allow(clippy::permissions_set_readonly_false)]
        j.set_readonly(false);
        fs::set_permissions(p, j)?;
        fs::remove_dir(p)?;
    }
    Ok(())
}

/// Írásvédett fájlt is töröl; csak ellenőrzött másolat után, vagy kért végleges törlésnél hívjuk.
pub fn torol_fajl(p: &Path) -> io::Result<()> {
    if let Err(e) = fs::remove_file(p) {
        let mut j = fs::metadata(p)?.permissions();
        if !j.readonly() {
            return Err(e);
        }
        #[allow(clippy::permissions_set_readonly_false)]
        j.set_readonly(false);
        fs::set_permissions(p, j)?;
        fs::remove_file(p)?;
    }
    Ok(())
}

/// A saját ideiglenes fájlunk eldobása.
pub fn eldob(t: &Path) {
    let _ = torol_fajl(&win::hosszu(t));
}

fn mappa_ido(s: &Path, d: &Path) {
    use std::os::windows::fs::OpenOptionsExt;
    let Ok(m) = fs::metadata(win::hosszu(s)).and_then(|m| m.modified()) else { return };
    if let Ok(f) = fs::OpenOptions::new().write(true).custom_flags(0x0200_0000).open(win::hosszu(d)) {
        let _ = f.set_modified(m);
    }
}
