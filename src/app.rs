//! A kétpaneles felület állapota és műveletei. A kirajzolás a rajz.rs-ben van.

use crate::beall::{Beall, Ikonok};
use crate::fajl::{self, Elem, Rend};
use crate::github::{self, Belepes, Tarolo};
use crate::hetz::{Forma, Tomorites};
use crate::muvelet::{self, Feladat, Haladas, Munka, Utkozes, Valasz};
use crate::nezo::Nezo;
use crate::win::{self, Meghajto};
use crate::zipek::{self, Tartalom};
use eframe::egui::{self, Event, Key, Modifiers};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::Relaxed};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::Duration;

#[derive(Clone, Debug, PartialEq)]
pub enum Hely {
    Mappa(PathBuf),
    Zip { zip: PathBuf, belul: String },
}

impl Hely {
    pub fn szoveg(&self) -> String {
        match self {
            Hely::Mappa(p) => p.display().to_string(),
            Hely::Zip { zip, belul } => format!("{}\\{}", zip.display(), belul.replace('/', "\\")),
        }
    }
    pub fn cim(&self) -> String {
        let s = self.szoveg();
        let s = s.trim_end_matches('\\');
        s.rsplit('\\').next().unwrap_or(s).to_string()
    }
    /// A valódi mappa: zipnél az, amelyikben a zip van.
    pub fn mappa(&self) -> PathBuf {
        match self {
            Hely::Mappa(p) => p.clone(),
            Hely::Zip { zip, .. } => zip.parent().unwrap_or(zip).to_path_buf(),
        }
    }
    /// Egy szinttel feljebb, és amin ott a kurzor álljon.
    fn fel(&self) -> Option<(Hely, String)> {
        match self {
            Hely::Mappa(p) => Some((Hely::Mappa(p.parent()?.into()), p.file_name()?.to_string_lossy().into())),
            Hely::Zip { zip, belul } if belul.is_empty() => {
                Some((Hely::Mappa(zip.parent()?.into()), zip.file_name()?.to_string_lossy().into()))
            }
            Hely::Zip { zip, belul } => {
                let (a, b) = belul.rsplit_once('/').unwrap_or(("", belul));
                Some((Hely::Zip { zip: zip.clone(), belul: a.into() }, b.into()))
            }
        }
    }
}

pub struct Ful {
    pub id: u64,
    pub hely: Hely,
    pub elemek: Vec<Elem>,
    pub kijelolt: HashSet<String>,
    pub kurzor: usize,
    pub gorget: f32,
    pub lathato: f32,
    pub kurzorhoz: bool,
    pub meretek: HashMap<String, u64>,
    pub szabad: Option<(u64, u64)>,
    pub hiba: Option<String>,
    tartalom: Option<Arc<Tartalom>>,
    keres: u64,
    uj_hely: Option<Hely>,
    uj_kurzor: Option<String>,
    pub vissza: Vec<Hely>,
    /// A folyamatban lévő lépés visszalépés: nem kerül újra az előzmények közé.
    visszalep: bool,
    pub megse: Arc<AtomicBool>,
}

impl Drop for Ful {
    fn drop(&mut self) {
        self.megse.store(true, Relaxed);
    }
}

impl Ful {
    fn uj(id: u64, p: PathBuf) -> Ful {
        Ful {
            id, hely: Hely::Mappa(p), elemek: vec![], kijelolt: Default::default(), kurzor: 0, gorget: 0.0, lathato: 400.0,
            kurzorhoz: false, meretek: Default::default(), szabad: None, hiba: None, tartalom: None, keres: 0,
            uj_hely: None, uj_kurzor: None, vissza: vec![], visszalep: false, megse: Default::default(),
        }
    }
    pub fn akt(&self) -> Option<&Elem> {
        self.elemek.get(self.kurzor)
    }
    pub fn tolt(&self) -> bool {
        self.uj_hely.is_some()
    }
    /// A kijelölt elemek, vagy ha nincs, a kurzoron álló.
    pub fn valasztott(&self) -> Vec<Elem> {
        let v: Vec<Elem> = self.elemek.iter().filter(|e| self.kijelolt.contains(&e.nev)).cloned().collect();
        if v.is_empty() { self.akt().filter(|e| !e.szulo()).cloned().into_iter().collect() } else { v }
    }
}

pub struct Panel {
    pub fulek: Vec<Ful>,
    pub aktiv: usize,
    pub rend: Rend,
    pub csokkeno: bool,
}

impl Panel {
    pub fn ful(&self) -> &Ful {
        &self.fulek[self.aktiv]
    }
    pub fn ful_mut(&mut self) -> &mut Ful {
        &mut self.fulek[self.aktiv]
    }
}

pub enum Uzenet {
    Lista { ful: u64, keres: u64, eredm: Result<(Vec<Elem>, Option<Arc<Tartalom>>, Option<(u64, u64)>), String> },
    Meret { ful: u64, nev: String, meret: u64 },
    Meghajtok(Vec<Meghajto>),
    DriveMappak(Vec<PathBuf>),
    Ikon(String, Option<win::Kep>),
    Valtozott(PathBuf),
    Utkozes(Utkozes, Sender<Valasz>),
    Kesz { cim: &'static str, kesz: usize, kihagyva: usize, megszakitva: bool, hibak: Vec<String>, nyit: Option<PathBuf> },
    Github(Belepes, bool, Result<(String, Vec<Tarolo>), String>),
    Nezo(Result<Box<Nezo>, String>),
    Hiba(String),
}

/// A nyitott párbeszédablak.
pub enum Ablak {
    Masol { forras: Vec<PathBuf>, alap: PathBuf, beirt: String, mozgat: bool },
    Kicsomagol { zip: PathBuf, nevek: Vec<String>, alap: String, honnan: PathBuf, beirt: String, db: String },
    Becsomagol { utak: Vec<PathBuf>, alap: PathBuf, beirt: String, mod_: Tomorites, mozgat: bool },
    Torol { utak: Vec<PathBuf>, lomtar: bool, vegleg: bool },
    UjMappa { hol: PathBuf, beirt: String },
    Atnevez { hol: PathBuf, regi: String, beirt: String },
    Ugras { panel: usize, beirt: String },
    Minta { be: bool, beirt: String },
    Kedvencek { ix: usize },
    Github { ix: usize, szuro: String, kulcs: String },
    Meghajto { panel: usize, ix: usize },
    Beallitas { lap: usize, b: Box<Beall> },
    Eredmeny { cim: String, sorok: Vec<String> },
    Sugo,
    Kilepes,
}

/// A háttérben, egymás után futó munkák.
pub struct Sor {
    ad: Sender<Feladat>,
    pub most: Arc<Mutex<Option<(&'static str, Arc<Haladas>)>>>,
    pub hatra: Arc<AtomicUsize>,
}

impl Sor {
    fn uj(tx: Sender<Uzenet>, ctx: egui::Context) -> Sor {
        let (ad, vesz) = channel::<Feladat>();
        let most: Arc<Mutex<Option<(&'static str, Arc<Haladas>)>>> = Default::default();
        let hatra: Arc<AtomicUsize> = Default::default();
        let (m, n) = (most.clone(), hatra.clone());
        std::thread::spawn(move || {
            for f in vesz {
                let h: Arc<Haladas> = Default::default();
                *m.lock().unwrap() = Some((f.cim(), h.clone()));
                ctx.request_repaint();
                let (tx2, ctx2) = (tx.clone(), ctx.clone());
                let kerdez = Box::new(move |u| {
                    let (a, b) = channel();
                    let _ = tx2.send(Uzenet::Utkozes(u, a));
                    ctx2.request_repaint();
                    b.recv().unwrap_or(Valasz::Megse)
                });
                let mut munka = Munka::uj(h, kerdez);
                let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| munka.futtat(&f)));
                if r.is_err() {
                    munka.hibak.push("Belső hiba, a művelet félbeszakadt.".into());
                }
                *m.lock().unwrap() = None;
                n.fetch_sub(1, Relaxed);
                let _ = tx.send(Uzenet::Kesz {
                    cim: f.cim(), kesz: munka.kesz, kihagyva: munka.kihagyva, megszakitva: munka.megszakitva, hibak: munka.hibak, nyit: munka.eredmeny,
                });
                ctx.request_repaint();
            }
        });
        Sor { ad, most, hatra }
    }
    pub fn fut(&self) -> bool {
        self.hatra.load(Relaxed) > 0
    }
}

/// Jobb gombbal folyó kijelölés: az első sortól a mostaniig minden az első új állapotát kapja.
pub struct Jobb {
    pub ful: u64,
    pub elso: usize,
    pub nev: String,
    pub most: usize,
    pub be: bool,
    /// A kijelölés a lenyomás előtt: visszafelé húzva ez áll vissza.
    pub alap: HashSet<String>,
    pub hol: egui::Pos2,
    pub mikor: f64,
    pub huzas: bool,
}

/// A GitHub-belépés állapota, amíg a program fut.
#[derive(Default)]
pub struct Github {
    pub belepes: Option<Belepes>,
    pub nev: String,
    pub tarolok: Vec<Tarolo>,
    pub tolt: bool,
}

impl Github {
    pub fn szurt(&self, s: &str) -> Vec<&Tarolo> {
        let s = s.trim().to_lowercase();
        self.tarolok.iter().filter(|t| t.full_name.to_lowercase().contains(&s)).collect()
    }
}

pub struct App {
    pub github: Github,
    pub b: Beall,
    pub panelek: [Panel; 2],
    pub aktiv: usize,
    pub tx: Sender<Uzenet>,
    rx: Receiver<Uzenet>,
    pub ctx: egui::Context,
    pub sor: Sor,
    pub kerdes: Option<(Utkozes, Sender<Valasz>)>,
    pub ablak: Option<Ablak>,
    /// Az ablak most nyílt: a beviteli mező kapja a fókuszt.
    pub ablak_uj: bool,
    pub ablak_hiba: Option<String>,
    varo: Vec<Ablak>,
    pub nezo: Option<Box<Nezo>>,
    pub gyors: String,
    pub parancs: String,
    pub parancs_fokusz: bool,
    pub parancs_kell: bool,
    pub meghajtok: Vec<Meghajto>,
    /// A Google Drive-val szinkronizált helyi mappák.
    pub drive_mappak: Vec<PathBuf>,
    pub ikonok: HashMap<String, Option<egui::TextureHandle>>,
    pub uzenet: String,
    pub hwnd: isize,
    kovetkezo: u64,
    bill_sor: Vec<Event>,
    figyelt: [Arc<Mutex<Option<PathBuf>>>; 2],
    pub kilephet: bool,
    /// Próbaképhez: az első lista után megnyitandó ablak.
    pub proba: String,
    pub ablakcim: String,
    pub jobb: Option<Jobb>,
    pub ikon_ker: Sender<(String, PathBuf)>,
}

impl App {
    pub fn uj(ctx: egui::Context, b: Beall, hwnd: isize) -> App {
        let (tx, rx) = channel();
        let mut k = 0;
        let panelek = std::array::from_fn(|i| {
            let m = &b.panelek[i];
            Panel {
                fulek: m.fulek.iter().map(|p| {
                    k += 1;
                    Ful::uj(k, p.clone())
                }).collect(),
                aktiv: m.aktiv.min(m.fulek.len().saturating_sub(1)),
                rend: m.rend,
                csokkeno: m.csokkeno,
            }
        });
        let (ikon_ker, kerek) = channel::<(String, PathBuf)>();
        let (tx2, ctx2) = (tx.clone(), ctx.clone());
        std::thread::spawn(move || {
            win::com_szal();
            for (k, p) in kerek {
                if tx2.send(Uzenet::Ikon(k, win::sajat_ikon(&p))).is_err() {
                    return;
                }
                ctx2.request_repaint();
            }
        });
        let mut a = App {
            ikon_ker,
            jobb: None,
            github: Default::default(),
            aktiv: b.aktiv, panelek, sor: Sor::uj(tx.clone(), ctx.clone()), tx, rx, ctx, kerdes: None, ablak: None, ablak_uj: false,
            ablak_hiba: None, varo: vec![], nezo: None, gyors: String::new(), parancs: String::new(), parancs_fokusz: false,
            parancs_kell: false, meghajtok: vec![], drive_mappak: vec![], ikonok: Default::default(), uzenet: String::new(), hwnd, kovetkezo: k,
            bill_sor: vec![], figyelt: Default::default(), kilephet: false, proba: String::new(), ablakcim: String::new(), b,
        };
        for i in 0..2 {
            a.frissit(i);
            a.figyelo(i);
        }
        let (tx, ctx) = (a.tx.clone(), a.ctx.clone());
        std::thread::spawn(move || {
            let mut elozo = vec![];
            let mut drive = vec![];
            loop {
                if let Some(d) = win::drive_mappak(&win::drive_adatok()).filter(|d| *d != drive) {
                    drive = d.clone();
                    if tx.send(Uzenet::DriveMappak(d)).is_err() {
                        return;
                    }
                }
                let m = win::meghajtok();
                if m != elozo {
                    elozo = m.clone();
                    if tx.send(Uzenet::Meghajtok(m)).is_err() {
                        return;
                    }
                    ctx.request_repaint();
                }
                std::thread::sleep(Duration::from_secs(5));
            }
        });
        a
    }

    /// A látszó mappa változásának figyelése (a mappa módosítási ideje két másodpercenként).
    fn figyelo(&self, i: usize) {
        let (f, tx, ctx) = (self.figyelt[i].clone(), self.tx.clone(), self.ctx.clone());
        std::thread::spawn(move || {
            let mut elozo = None;
            loop {
                std::thread::sleep(Duration::from_secs(2));
                let p = f.lock().unwrap().clone();
                let Some(p) = p else { continue };
                let most = Some((p.clone(), std::fs::metadata(win::hosszu(&p)).and_then(|m| m.modified()).ok()));
                if elozo.is_some() && most != elozo && elozo.as_ref().map(|e: &(PathBuf, _)| &e.0) == Some(&p) {
                    if tx.send(Uzenet::Valtozott(p)).is_err() {
                        return;
                    }
                    ctx.request_repaint();
                }
                elozo = most;
            }
        });
    }

    pub fn nyit(&mut self, a: Ablak) {
        self.gyors.clear();
        self.ablak = Some(a);
        self.ablak_uj = true;
        self.ablak_hiba = None;
    }

    // ---- mappák ----

    pub fn megy(&mut self, i: usize, hely: Hely, kurzor: Option<String>) {
        self.gyors.clear();
        self.kovetkezo += 1;
        let keres = self.kovetkezo;
        let f = self.panelek[i].ful_mut();
        f.keres = keres;
        f.uj_hely = Some(hely.clone());
        f.uj_kurzor = kurzor;
        f.visszalep = false;
        // Ugyanazon a zipen belül nem kell újra beolvasni a tartalomjegyzéket.
        let regi = match (&f.hely, &hely) {
            (Hely::Zip { zip: a, .. }, Hely::Zip { zip: b, .. }) if a == b && f.hely != hely => f.tartalom.clone(),
            _ => None,
        };
        let (ful, tx, ctx) = (f.id, self.tx.clone(), self.ctx.clone());
        std::thread::spawn(move || {
            let eredm = match &hely {
                Hely::Mappa(p) => fajl::beolvas(p).map(|v| (v, None, win::szabad_hely(p))),
                Hely::Zip { zip, belul } => regi.map_or_else(|| zipek::tartalom(zip).map(Arc::new), Ok).and_then(|t| {
                    let l = zipek::lista(&t, belul);
                    if l.is_empty() && !belul.is_empty() && !t.tetelek.iter().any(|e| e.nev == *belul) {
                        return Err("ez a mappa már nincs a zipben".into());
                    }
                    Ok((l, Some(t), None))
                }),
            };
            let _ = tx.send(Uzenet::Lista { ful, keres, eredm });
            ctx.request_repaint();
        });
    }

    pub fn frissit(&mut self, i: usize) {
        let f = self.panelek[i].ful();
        // Folyamatban lévő lépést a frissítés nem ír felül.
        if f.uj_hely.as_ref().is_some_and(|u| *u != f.hely) {
            return;
        }
        let gy = std::mem::take(&mut self.gyors);
        let h = self.panelek[i].ful().hely.clone();
        self.megy(i, h, None);
        self.gyors = gy;
    }

    fn lista_jott(&mut self, ful: u64, keres: u64, eredm: Result<(Vec<Elem>, Option<Arc<Tartalom>>, Option<(u64, u64)>), String>) {
        let (rejtett, rendszer, mappa_nev) = (self.b.rejtett, self.b.rendszer, self.b.mappa_nev);
        let Some((pi, fi)) = (0..2).find_map(|p| self.panelek[p].fulek.iter().position(|f| f.id == ful).map(|f| (p, f))) else { return };
        let (rend, csokk) = (self.panelek[pi].rend, self.panelek[pi].csokkeno);
        let f = &mut self.panelek[pi].fulek[fi];
        if f.keres != keres {
            return;
        }
        let Some(uj) = f.uj_hely.take() else { return };
        let azonos = uj == f.hely;
        let cel = f.uj_kurzor.take();
        match eredm {
            Ok((mut v, t, szabad)) => {
                v.retain(|e| (rejtett || e.attr & 2 == 0) && (rendszer || e.attr & 4 == 0));
                if uj.fel().is_some() {
                    v.push(Elem { nev: "..".into(), mappa: true, ..Default::default() });
                }
                fajl::rendez(&mut v, rend, csokk, mappa_nev);
                let regi = f.akt().map(|e| e.nev.clone());
                if azonos {
                    let megvan: HashSet<&str> = v.iter().map(|e| e.nev.as_str()).collect();
                    f.kijelolt.retain(|n| megvan.contains(n.as_str()));
                } else {
                    f.kijelolt.clear();
                    f.meretek.clear();
                    // Az új jelző a régi mappában még futó méretszámítást leállítja.
                    f.megse.store(true, Relaxed);
                    f.megse = Default::default();
                    if !f.elemek.is_empty() && !f.visszalep {
                        f.vissza.push(f.hely.clone());
                    }
                }
                let keresett = cel.or(if azonos { regi } else { None });
                let hol = keresett.and_then(|n| {
                    let n = n.to_lowercase();
                    v.iter().position(|e| e.nev.to_lowercase() == n)
                });
                f.kurzor = hol.unwrap_or(if azonos { f.kurzor } else { 0 }).min(v.len().saturating_sub(1));
                f.kurzorhoz |= !azonos || hol.is_none();
                f.elemek = v;
                f.tartalom = t;
                f.szabad = szabad;
                f.hiba = None;
                f.hely = uj;
                if let Some(t) = &f.tartalom
                    && t.rosszak > 0
                {
                    self.uzenet = format!("A zipben {} bejegyzés neve hibás vagy veszélyes, nem látszik.", t.rosszak);
                }
            }
            Err(e) if azonos => {
                // A mostani mappa eltűnt: a legközelebbi meglévőbe lépünk.
                f.elemek.clear();
                f.kijelolt.clear();
                f.kurzor = 0;
                f.hiba = Some(format!("{}: {e}", f.hely.szoveg()));
                if let Some((fel, n)) = f.hely.fel() {
                    let most = fi == self.panelek[pi].aktiv;
                    if most {
                        self.megy(pi, fel, Some(n));
                    }
                }
            }
            Err(e) => self.uzenet = format!("{}: {e}", uj.szoveg()),
        }
        self.figyelest_allit();
        self.ment();
    }

    fn figyelest_allit(&mut self) {
        for i in 0..2 {
            *self.figyelt[i].lock().unwrap() = Some(match &self.panelek[i].ful().hely {
                Hely::Mappa(p) => p.clone(),
                Hely::Zip { zip, .. } => zip.clone(),
            });
        }
    }

    pub fn ment(&mut self) {
        for i in 0..2 {
            let p = &self.panelek[i];
            self.b.panelek[i] = crate::beall::PanelMentes {
                fulek: p.fulek.iter().map(|f| f.hely.mappa()).collect(),
                aktiv: p.aktiv,
                rend: p.rend,
                csokkeno: p.csokkeno,
            };
        }
        self.b.aktiv = self.aktiv;
        if let Err(e) = self.b.ment() {
            self.uzenet = e;
        }
    }

    pub fn fel(&mut self, i: usize) {
        if let Some((h, n)) = self.panelek[i].ful().hely.fel() {
            self.megy(i, h, Some(n));
        }
    }

    pub fn gyokerbe(&mut self, i: usize) {
        let m = self.panelek[i].ful().hely.mappa();
        if let Some(g) = m.ancestors().last() {
            self.megy(i, Hely::Mappa(g.into()), None);
        }
    }

    pub fn vissza(&mut self) {
        let i = self.aktiv;
        if let Some(h) = self.panelek[i].ful_mut().vissza.pop() {
            self.megy(i, h, None);
            self.panelek[i].ful_mut().visszalep = true;
        }
    }

    pub fn uj_ful(&mut self, i: usize) {
        self.kovetkezo += 1;
        let id = self.kovetkezo;
        let p = &mut self.panelek[i];
        let hely = p.ful().hely.mappa();
        p.fulek.insert(p.aktiv + 1, Ful::uj(id, hely));
        p.aktiv += 1;
        self.frissit(i);
    }

    pub fn fulre(&mut self, i: usize, f: usize) {
        self.gyors.clear();
        self.panelek[i].aktiv = f;
        self.frissit(i);
        self.figyelest_allit();
    }

    pub fn ful_bezar(&mut self, i: usize, f: usize) {
        let p = &mut self.panelek[i];
        if p.fulek.len() > 1 {
            p.fulek.remove(f);
            if p.aktiv > f || p.aktiv == p.fulek.len() {
                p.aktiv -= 1;
            }
            let a = p.aktiv;
            self.fulre(i, a);
            self.ment();
        }
    }

    pub fn rendez(&mut self, i: usize, r: Rend) {
        let mn = self.b.mappa_nev;
        let p = &mut self.panelek[i];
        if p.rend == r {
            p.csokkeno = !p.csokkeno;
        } else {
            p.rend = r;
            // Méretnél és dátumnál a legnagyobb, legújabb az érdekes.
            p.csokkeno = matches!(r, Rend::Meret | Rend::Ido);
        }
        let (r, c) = (p.rend, p.csokkeno);
        for f in &mut p.fulek {
            let n = f.akt().map(|e| e.nev.clone());
            fajl::rendez(&mut f.elemek, r, c, mn);
            f.kurzor = n.and_then(|n| f.elemek.iter().position(|e| e.nev == n)).unwrap_or(0);
            f.kurzorhoz = true;
        }
        self.ment();
    }

    // ---- megnyitás, nézet ----

    pub fn belep(&mut self) {
        let i = self.aktiv;
        let f = self.panelek[i].ful();
        // Töltés közben a lista még a régi mappáé.
        if f.tolt() && f.uj_hely.as_ref() != Some(&f.hely) {
            return;
        }
        let Some(e) = f.akt().cloned() else { return };
        self.gyors.clear();
        if e.szulo() {
            return self.fel(i);
        }
        match f.hely.clone() {
            Hely::Mappa(p) => {
                let u = p.join(&e.nev);
                if e.mappa {
                    self.megy(i, Hely::Mappa(u), None);
                } else if zipek::csomag(e.kit()) {
                    self.megy(i, Hely::Zip { zip: u, belul: String::new() }, None);
                } else if let Err(h) = win::megnyit(&u, None) {
                    self.uzenet = format!("{}: {h}", e.nev);
                }
            }
            Hely::Zip { zip, belul } => {
                let b = if belul.is_empty() { e.nev.clone() } else { format!("{belul}/{}", e.nev) };
                if e.mappa {
                    self.megy(i, Hely::Zip { zip, belul: b }, None);
                } else {
                    self.uzenet = "A zipben lévő fájl írásvédett másolata nyílik meg.".into();
                    let (tx, ctx) = (self.tx.clone(), self.ctx.clone());
                    std::thread::spawn(move || {
                        if let Err(h) = zipek::megnezesre(&zip, &b).and_then(|p| win::megnyit(&p, None)) {
                            let _ = tx.send(Uzenet::Hiba(h));
                            ctx.request_repaint();
                        }
                    });
                }
            }
        }
    }

    pub fn nezet(&mut self) {
        let f = self.panelek[self.aktiv].ful();
        let Some(e) = f.akt().filter(|e| !e.szulo()).cloned() else { return };
        if e.mappa {
            return self.mappa_meret();
        }
        let hely = f.hely.clone();
        if let (Hely::Mappa(p), false) = (&hely, self.b.nezoke.trim().is_empty()) {
            if let Err(h) = win::megnyit(Path::new(self.b.nezoke.trim()), Some(&p.join(&e.nev))) {
                self.uzenet = format!("{}: {h}", self.b.nezoke);
            }
            return;
        }
        let (tx, ctx) = (self.tx.clone(), self.ctx.clone());
        std::thread::spawn(move || {
            let u = match hely {
                Hely::Mappa(p) => Ok(p.join(&e.nev)),
                Hely::Zip { zip, belul } => {
                    zipek::megnezesre(&zip, &if belul.is_empty() { e.nev.clone() } else { format!("{belul}/{}", e.nev) })
                }
            };
            let r = u.and_then(|u| Nezo::nyit(&u)).map(Box::new).map_err(|h| format!("{}: {h}", e.nev));
            let _ = tx.send(Uzenet::Nezo(r));
            ctx.request_repaint();
        });
    }

    pub fn szerkeszt(&mut self) {
        let f = self.panelek[self.aktiv].ful();
        let Some(e) = f.akt().filter(|e| !e.mappa).cloned() else { return };
        self.uzenet = match &f.hely {
            Hely::Mappa(p) => match win::megnyit(Path::new(&self.b.szerkeszto), Some(&p.join(&e.nev))) {
                Ok(()) => String::new(),
                Err(h) => format!("{}: {h}", self.b.szerkeszto),
            },
            Hely::Zip { .. } => "Zipben lévő fájl nem szerkeszthető; előbb csomagold ki (F5).".into(),
        };
    }

    fn mappa_meret(&mut self) {
        let f = self.panelek[self.aktiv].ful();
        let (Some(e), Hely::Mappa(p)) = (f.akt().filter(|e| e.mappa && !e.szulo() && !e.link).cloned(), &f.hely) else { return };
        let (u, ful, m, tx, ctx) = (p.join(&e.nev), f.id, f.megse.clone(), self.tx.clone(), self.ctx.clone());
        std::thread::spawn(move || {
            let (meret, _) = muvelet::mappameret(&u, &m);
            if !m.load(Relaxed) {
                let _ = tx.send(Uzenet::Meret { ful, nev: e.nev, meret });
                ctx.request_repaint();
            }
        });
    }

    // ---- műveletek ----

    /// Az aktív panel mappája; zipben hibaüzenettel üres.
    fn itt(&mut self, mit: &str) -> Option<PathBuf> {
        match &self.panelek[self.aktiv].ful().hely {
            Hely::Mappa(p) => Some(p.clone()),
            Hely::Zip { .. } => {
                self.uzenet = format!("Zipen belül {mit} nem lehet; előbb csomagold ki (F5).");
                None
            }
        }
    }

    /// Csak a már betöltött, a képen látható listával dolgozunk.
    fn valasztott(&mut self) -> Vec<Elem> {
        let f = self.panelek[self.aktiv].ful();
        if f.uj_hely.as_ref().is_some_and(|u| *u != f.hely) {
            return vec![];
        }
        f.valasztott()
    }

    pub fn masol_kerdez(&mut self, mozgat: bool) {
        let v = self.valasztott();
        if v.is_empty() {
            return;
        }
        let tuloldal = self.panelek[1 - self.aktiv].ful().hely.clone();
        let cel = tuloldal.mappa();
        if let Hely::Zip { zip, belul } = self.panelek[self.aktiv].ful().hely.clone() {
            if mozgat {
                self.itt("áthelyezni");
                return;
            }
            let nevek = v.iter().map(|e| if belul.is_empty() { e.nev.clone() } else { format!("{belul}/{}", e.nev) }).collect();
            let honnan = zip.parent().unwrap_or(&zip).to_path_buf();
            return self.nyit(Ablak::Kicsomagol { zip, nevek, alap: belul, honnan, beirt: cel.display().to_string(), db: leiras(&v) });
        }
        if matches!(tuloldal, Hely::Zip { .. }) {
            self.uzenet = "Meglévő zipbe a program nem ír. Új zip: Alt+F5.".into();
            return;
        }
        let Some(p) = self.itt("") else { return };
        let forras: Vec<PathBuf> = v.iter().map(|e| p.join(&e.nev)).collect();
        self.masol_ablak(forras, p, cel, mozgat);
    }

    pub fn masol_ablak(&mut self, forras: Vec<PathBuf>, alap: PathBuf, cel: PathBuf, mozgat: bool) {
        let beirt = match &forras[..] {
            [f] => cel.join(f.file_name().unwrap_or_default()),
            _ => cel,
        };
        self.nyit(Ablak::Masol { forras, alap, beirt: beirt.display().to_string(), mozgat });
    }

    /// Felhőmappában lévő utaknál a felhő neve: ott a törlés a többi eszközön is megtörténik.
    pub fn felho(&self, u: &[PathBuf]) -> Option<String> {
        win::felhoben(&self.meghajtok, &self.drive_mappak, u)
    }

    pub fn torol_kerdez(&mut self, vegleg: bool) {
        let v = self.valasztott();
        let Some(p) = self.itt("törölni") else { return };
        if v.is_empty() {
            return;
        }
        let gy = p.ancestors().last().map(|g| g.display().to_string()).unwrap_or_default();
        self.nyit(Ablak::Torol { utak: v.iter().map(|e| p.join(&e.nev)).collect(), lomtar: !vegleg && win::meghajto_tipus(&gy) == 3, vegleg });
    }

    pub fn ujmappa_kerdez(&mut self) {
        if let Some(hol) = self.itt("mappát létrehozni") {
            self.nyit(Ablak::UjMappa { hol, beirt: String::new() });
        }
    }

    pub fn atnevez_kerdez(&mut self) {
        let Some(e) = self.panelek[self.aktiv].ful().akt().filter(|e| !e.szulo()).cloned() else { return };
        if self.panelek[self.aktiv].ful().tolt() {
            return;
        }
        if let Some(hol) = self.itt("átnevezni") {
            self.nyit(Ablak::Atnevez { hol, regi: e.nev.clone(), beirt: e.nev });
        }
    }

    pub fn becsomagol_kerdez(&mut self, mozgat: bool) {
        let v = self.valasztott();
        let Some(p) = self.itt("csomagolni") else { return };
        if v.is_empty() {
            return;
        }
        let nev = match &v[..] {
            [e] => e.torzs().to_string(),
            _ => self.panelek[self.aktiv].ful().hely.cim().replace(':', ""),
        };
        let cel = self.panelek[1 - self.aktiv].ful().hely.mappa().join(format!("{nev}.{}", self.b.forma.kit()));
        self.nyit(Ablak::Becsomagol { utak: v.iter().map(|e| p.join(&e.nev)).collect(), alap: p, beirt: cel.display().to_string(), mod_: Tomorites { forma: self.b.forma, ero: self.b.ero }, mozgat });
    }

    /// Ha van megjegyzett kulcs, rögtön a lista jön, különben a beléptetés.
    pub fn github_nyit(&mut self) {
        if self.github.belepes.is_none() && !self.github.tolt && let Some(k) = win::titok_olvas(github::HITELES) {
            self.github_belep(Belepes::uj(&k), false);
        }
        self.nyit(Ablak::Github { ix: 0, szuro: String::new(), kulcs: String::new() });
    }

    pub fn github_belep(&mut self, b: Belepes, uj: bool) {
        self.github.tolt = true;
        self.ablak_hiba = None;
        let (tx, ctx) = (self.tx.clone(), self.ctx.clone());
        std::thread::spawn(move || {
            let r = b.tarolok();
            let _ = tx.send(Uzenet::Github(b, uj, r));
            ctx.request_repaint();
        });
    }

    pub fn github_frissit(&mut self) {
        if let Some(b) = self.github.belepes.clone() {
            self.github_belep(b, false);
        }
    }

    pub fn github_kilep(&mut self) {
        win::titok_torol(github::HITELES);
        self.github = Default::default();
        self.ablak_uj = true;
    }

    fn github_jott(&mut self, b: Belepes, uj: bool, r: Result<(String, Vec<Tarolo>), String>) {
        // Közben kiléptek: a megkésett válasz nem léptet vissza.
        if !std::mem::take(&mut self.github.tolt) {
            return;
        }
        let nyitva = matches!(self.ablak, Some(Ablak::Github { .. }));
        match r {
            Ok((nev, tarolok)) => {
                let h = if uj { b.megjegyez().err() } else { None };
                self.github = Github { belepes: Some(b), nev, tarolok, tolt: false };
                if nyitva {
                    self.ablak_hiba = h;
                    self.ablak_uj = true;
                    if let Some(Ablak::Github { kulcs, .. }) = &mut self.ablak {
                        kulcs.clear();
                    }
                }
            }
            Err(e) if nyitva => self.ablak_hiba = Some(format!("GitHub: {e}")),
            Err(e) => self.uzenet = format!("GitHub: {e}"),
        }
    }

    pub fn kicsomagol_kerdez(&mut self) {
        let f = self.panelek[self.aktiv].ful();
        let Hely::Mappa(p) = &f.hely else { return self.masol_kerdez(false) };
        match f.akt().filter(|e| zipek::csomag(e.kit()) || e.kit().eq_ignore_ascii_case("exe")).cloned() {
            Some(e) => {
                let (zip, honnan) = (p.join(&e.nev), p.clone());
                let cel = self.panelek[1 - self.aktiv].ful().hely.mappa().join(e.torzs());
                self.nyit(Ablak::Kicsomagol { zip, nevek: vec![String::new()], alap: String::new(), honnan, beirt: cel.display().to_string(), db: format!("„{}” teljes tartalma", e.nev) });
            }
            None => self.uzenet = "Állj egy zip, 7z vagy önkicsomagoló fájlra.".into(),
        }
    }

    pub fn indit(&mut self, f: Feladat) {
        self.panelek[self.aktiv].ful_mut().kijelolt.clear();
        self.uzenet.clear();
        self.sor.hatra.fetch_add(1, Relaxed);
        let _ = self.sor.ad.send(f);
    }

    /// A nyitott ablak jóváhagyása. Hibás adatnál az ablak nyitva marad.
    pub fn jovahagy(&mut self) {
        let Some(a) = self.ablak.take() else { return };
        self.ablak_hiba = None;
        if let Err((a, h)) = self.vegrehajt(a) {
            self.ablak = Some(a);
            self.ablak_hiba = (!h.is_empty()).then_some(h);
        }
    }

    fn vegrehajt(&mut self, a: Ablak) -> Result<(), (Ablak, String)> {
        match a {
            Ablak::Masol { ref forras, ref alap, ref beirt, mozgat } => match muvelet::celok(forras, beirt, alap) {
                Ok(parok) => self.indit(Feladat::Masol { parok, mozgat, masolva: mozgat && self.b.f6_masol }),
                Err(h) => return Err((a, h)),
            },
            Ablak::Kicsomagol { ref zip, ref nevek, ref alap, ref honnan, ref beirt, .. } => {
                // A cél mindig mappa: a záró \ miatt a zip neve alá kerülne, azt vesszük le.
                match muvelet::celok(&[zip.clone()], &format!("{}\\", beirt.trim().trim_end_matches(['\\', '/'])), honnan) {
                    Ok(p) if !beirt.trim().is_empty() => {
                        let cel = p[0].1.parent().unwrap_or(honnan).to_path_buf();
                        self.indit(Feladat::Kicsomagol { zip: zip.clone(), nevek: nevek.clone(), alap: alap.clone(), cel });
                    }
                    Ok(_) => return Err((a, "Nincs cél megadva.".into())),
                    Err(h) => return Err((a, h)),
                }
            }
            Ablak::Becsomagol { ref utak, ref alap, ref beirt, mut mod_, mozgat } => {
                let mut c = beirt.trim().to_string();
                // A beírt kiterjesztés erősebb a kapcsolónál: a név és a tartalom mindig egyezik.
                let k = c.rsplit_once('.').map(|x| x.1.to_lowercase()).unwrap_or_default();
                match [Forma::Zip, Forma::Hetz, Forma::Exe].into_iter().find(|f| f.kit() == k) {
                    Some(f) => mod_.forma = f,
                    None => c = format!("{c}.{}", mod_.forma.kit()),
                }
                match muvelet::celok(&[PathBuf::from("x")], &c, alap) {
                    Ok(p) => {
                        (self.b.forma, self.b.ero) = (mod_.forma, mod_.ero);
                        self.indit(Feladat::Becsomagol { utak: utak.clone(), zip: p[0].1.clone(), mod_, mozgat })
                    }
                    Err(h) => return Err((a, h)),
                }
            }
            Ablak::Torol { utak, vegleg, .. } => self.indit(Feladat::Torol { utak, ablak: self.hwnd, vegleg }),
            Ablak::UjMappa { ref hol, ref beirt } => {
                let b = beirt.trim().replace('/', "\\");
                if let Some(h) = b.split('\\').find_map(muvelet::nev_hiba) {
                    return Err((a, h.into()));
                }
                let u = hol.join(&b);
                if muvelet::letezik(&u) {
                    return Err((a, "Ilyen nevű fájl vagy mappa már van.".into()));
                }
                if let Err(e) = std::fs::create_dir_all(win::hosszu(&u)) {
                    return Err((a, muvelet::hiba_szoveg(&e)));
                }
                let elso = b.split('\\').next().map(String::from);
                let h = Hely::Mappa(hol.clone());
                self.megy(self.aktiv, h, elso);
                self.frissit(1 - self.aktiv);
            }
            Ablak::Atnevez { ref hol, ref regi, ref beirt } => {
                if beirt == regi {
                    return Ok(());
                }
                if let Some(h) = muvelet::nev_hiba(beirt) {
                    return Err((a, h.into()));
                }
                let (s, d) = (hol.join(regi), hol.join(beirt));
                if muvelet::letezik(&d) && beirt.to_lowercase() != regi.to_lowercase() {
                    return Err((a, "Ilyen nevű fájl vagy mappa már van.".into()));
                }
                if let Err(e) = win::atnevez(&s, &d, false) {
                    return Err((a, muvelet::hiba_szoveg(&e)));
                }
                let (h, n) = (Hely::Mappa(hol.clone()), beirt.clone());
                self.megy(self.aktiv, h, Some(n));
                self.frissit(1 - self.aktiv);
            }
            Ablak::Ugras { panel, ref beirt } => {
                if let Err(h) = self.ugrik(panel, beirt) {
                    return Err((a, h));
                }
            }
            Ablak::Minta { be, beirt } => {
                let f = self.panelek[self.aktiv].ful_mut();
                let m: Vec<String> = beirt.split(';').map(|m| m.trim().to_lowercase()).filter(|m| !m.is_empty()).collect();
                for e in f.elemek.iter().filter(|e| !e.mappa && m.iter().any(|m| illik(m, &e.nev.to_lowercase()))) {
                    if be {
                        f.kijelolt.insert(e.nev.clone());
                    } else {
                        f.kijelolt.remove(&e.nev);
                    }
                }
            }
            Ablak::Github { ix, ref szuro, ref kulcs } => match self.github.belepes.clone() {
                Some(belepes) => {
                    let Some(tarolo) = self.github.szurt(szuro).get(ix).map(|t| (*t).clone()) else { return Err((a, String::new())) };
                    self.indit(Feladat::Github { belepes, tarolo });
                }
                None => {
                    if self.github.tolt {
                        return Err((a, String::new()));
                    }
                    if kulcs.trim().is_empty() {
                        return Err((a, "Illeszd be a kulcsot.".into()));
                    }
                    self.github_belep(Belepes::uj(kulcs), true);
                    return Err((a, String::new()));
                }
            },
            Ablak::Kedvencek { ix } => {
                if let Some(p) = self.b.kedvencek.get(ix).cloned() {
                    self.megy(self.aktiv, Hely::Mappa(p), None);
                }
            }
            Ablak::Meghajto { panel, ix } => {
                if let Some(m) = self.meghajtok.get(ix) {
                    let u = m.ut.clone();
                    self.aktiv = panel;
                    self.megy(panel, Hely::Mappa(u), None);
                }
            }
            Ablak::Kilepes => {
                self.kilephet = true;
                if let Some((_, h)) = &*self.sor.most.lock().unwrap() {
                    h.megse.store(true, Relaxed);
                }
                self.ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
            Ablak::Beallitas { b, .. } => self.alkalmaz(*b),
            Ablak::Eredmeny { .. } | Ablak::Sugo => {}
        }
        Ok(())
    }

    /// A beállítóablak másolatának átvétele; a panelek és az ablak közben mentett állapota marad.
    pub fn alkalmaz(&mut self, mut uj: Beall) {
        let r = &mut self.b;
        uj.panelek = r.panelek.clone();
        (uj.aktiv, uj.meret, uj.teljes) = (r.aktiv, r.meret, r.teljes);
        uj.mentett = std::mem::take(&mut r.mentett);
        let betu = uj.lista_betu != r.lista_betu || uj.fo_betu != r.fo_betu || uj.fo_meret != r.fo_meret;
        *r = uj;
        if betu {
            crate::rajz::betuk(&self.ctx, &self.b);
        }
        self.frissit_mind();
    }

    /// Az út egy részére kattintva: odáig lép vissza.
    pub fn reszre(&mut self, i: usize, ut: &str) {
        self.aktiv = i;
        let h = match &self.panelek[i].ful().hely {
            Hely::Zip { zip, .. } => {
                let z = zip.display().to_string();
                ut.strip_prefix(&z).map(|b| Hely::Zip { zip: zip.clone(), belul: b.trim_matches('\\').replace('\\', "/") })
            }
            _ => None,
        };
        let m = if ut.len() == 2 && ut.ends_with(':') { format!("{ut}\\") } else { ut.into() };
        self.megy(i, h.unwrap_or(Hely::Mappa(m.into())), None);
    }

    /// Beírt út megnyitása; fájlnál a mappája, a fájlra állva.
    pub fn ugrik(&mut self, i: usize, s: &str) -> Result<(), String> {
        let s = s.trim().trim_matches('"').replace('/', "\\");
        let s = if s.len() == 2 && s.ends_with(':') { format!("{s}\\") } else { s };
        if s.is_empty() {
            return Err("Nincs út megadva.".into());
        }
        let alap = self.panelek[i].ful().hely.mappa();
        // A „..” feloldása még a \\?\ alak előtt.
        let mut u = PathBuf::new();
        for r in alap.join(&s).components() {
            match r {
                std::path::Component::ParentDir => {
                    u.pop();
                }
                r => u.push(r),
            }
        }
        let u = win::rovid(&u);
        let Ok(m) = std::fs::metadata(win::hosszu(&u)) else { return Err("Ez az út nem érhető el.".into()) };
        self.aktiv = i;
        if m.is_dir() {
            self.megy(i, Hely::Mappa(u), None);
        } else {
            let n = u.file_name().map(|n| n.to_string_lossy().into_owned());
            self.megy(i, Hely::Mappa(u.parent().unwrap_or(&u).into()), n);
        }
        Ok(())
    }

    /// Parancssor: „cd …” vagy meghajtó helyben vált, minden más új konzolablakban fut.
    pub fn parancsot_futtat(&mut self) {
        let p = self.parancs.trim().to_string();
        if p.is_empty() {
            return;
        }
        let kis = p.to_lowercase();
        let cd = kis.strip_prefix("cd").filter(|m| m.starts_with([' ', '\\', '.'])).map(|m| p[p.len() - m.len()..].trim());
        if let Some(c) = cd.or((p.len() == 2 && p.ends_with(':')).then_some(p.as_str())) {
            let c = c.to_string();
            match self.ugrik(self.aktiv, &c) {
                Ok(()) => self.parancs.clear(),
                Err(h) => self.uzenet = format!("{c}: {h}"),
            }
            return;
        }
        use std::os::windows::process::CommandExt;
        let r = std::process::Command::new("cmd.exe")
            .raw_arg(format!("/K {p}"))
            .current_dir(self.panelek[self.aktiv].ful().hely.mappa())
            .creation_flags(0x10) // új konzolablak
            .spawn();
        match r {
            Ok(_) => self.parancs.clear(),
            Err(e) => self.uzenet = muvelet::hiba_szoveg(&e),
        }
    }

    pub fn valaszol(&mut self, v: Valasz) {
        if let Some((_, tx)) = self.kerdes.take() {
            let _ = tx.send(v);
        }
    }

    // ---- üzenetek a háttérből ----

    pub fn uzenetek(&mut self) {
        while let Ok(u) = self.rx.try_recv() {
            match u {
                Uzenet::Lista { ful, keres, eredm } => self.lista_jott(ful, keres, eredm),
                Uzenet::Meret { ful, nev, meret } => {
                    if let Some(f) = self.panelek.iter_mut().flat_map(|p| &mut p.fulek).find(|f| f.id == ful) {
                        f.meretek.insert(nev, meret);
                    }
                }
                Uzenet::Meghajtok(m) => self.meghajtok = m,
                Uzenet::DriveMappak(m) => self.drive_mappak = m,
                Uzenet::Ikon(k, kep) => {
                    if let Some(kep) = kep {
                        let c = egui::ColorImage::from_rgba_unmultiplied([kep.szel, kep.mag], &kep.rgba);
                        let t = self.ctx.load_texture(k.as_str(), c, egui::TextureOptions::LINEAR);
                        self.ikonok.insert(k, Some(t));
                    }
                }
                Uzenet::Valtozott(p) => {
                    for i in 0..2 {
                        let itt = match &self.panelek[i].ful().hely {
                            Hely::Mappa(q) => *q == p,
                            Hely::Zip { zip, .. } => *zip == p,
                        };
                        if itt {
                            self.frissit(i);
                        }
                    }
                }
                Uzenet::Utkozes(u, tx) => {
                    self.kerdes = Some((u, tx));
                    self.ablak_uj = true;
                }
                Uzenet::Github(b, uj, r) => self.github_jott(b, uj, r),
                Uzenet::Kesz { cim, kesz, kihagyva, megszakitva, hibak, nyit } => {
                    self.uzenet = format!("{cim}: {kesz} kész");
                    if kihagyva > 0 {
                        self.uzenet += &format!(", {kihagyva} kihagyva");
                    }
                    if megszakitva {
                        self.uzenet += ", megszakítva";
                    }
                    if !hibak.is_empty() {
                        self.uzenet += &format!(", {} hiba", hibak.len());
                        self.varo.push(Ablak::Eredmeny { cim: format!("{cim}: {} hiba", hibak.len()), sorok: hibak });
                    }
                    self.frissit(0);
                    self.frissit(1);
                    if let Some(zip) = nyit {
                        // A GitHub egyetlen mappába csomagol: rögtön abba lépünk.
                        let belul = zipek::tartalom(&zip).ok().and_then(|t| match &zipek::lista(&t, "")[..] {
                            [e] if e.mappa => Some(e.nev.clone()),
                            _ => None,
                        });
                        self.megy(self.aktiv, Hely::Zip { zip, belul: belul.unwrap_or_default() }, None);
                    }
                }
                Uzenet::Nezo(Ok(n)) => {
                    if self.ablak.is_none() {
                        self.nezo = Some(n);
                    }
                }
                Uzenet::Nezo(Err(h)) | Uzenet::Hiba(h) => self.uzenet = h,
            }
        }
        if !self.proba.is_empty() && !self.panelek.iter().any(|p| p.ful().tolt()) {
            let n = Modifiers::NONE;
            match std::mem::take(&mut self.proba).as_str() {
                "masol" => {
                    self.bill(Key::A, Modifiers::CTRL);
                    self.bill(Key::F5, n);
                }
                "torol" => {
                    self.bill(Key::End, n);
                    self.bill(Key::F8, n);
                }
                "kijelol" => {
                    self.bill(Key::ArrowDown, n);
                    self.bill(Key::Space, n);
                    self.bill(Key::End, n);
                    self.bill(Key::Insert, n);
                    self.szoveg("a");
                }
                "nezo" => {
                    self.bill(Key::End, n);
                    self.bill(Key::F3, n);
                }
                k @ ("cf6" | "cf8") => {
                    let k = if k == "cf8" { Key::F8 } else { Key::F6 };
                    self.bill(Key::End, n);
                    self.bill(k, Modifiers::CTRL);
                }
                "f6" => {
                    self.bill(Key::End, n);
                    self.bill(Key::F6, n);
                }
                "github" => self.nyit(Ablak::Github { ix: 0, szuro: String::new(), kulcs: String::new() }),
                "sugo" => self.bill(Key::F1, n),
                "csomag" => {
                    self.bill(Key::End, n);
                    self.bill(Key::F5, Modifiers::ALT);
                }
                s if s.starts_with("beall") => {
                    let b = Box::new(self.b.clone());
                    self.nyit(Ablak::Beallitas { lap: s[5..].parse().unwrap_or(0), b });
                }
                "utkozes" => {
                    let i = Some(std::time::SystemTime::now());
                    let u = Utkozes { cel: r"C:\próba\terv.pdf".into(), uj_meret: 123456, uj_ido: i, regi_meret: 120000, regi_ido: None };
                    self.kerdes = Some((u, channel().0));
                    self.ablak_uj = true;
                }
                _ => {}
            }
        }
        if self.ablak.is_none() && self.kerdes.is_none() && !self.varo.is_empty() {
            let a = self.varo.remove(0);
            self.nyit(a);
        }
    }

    // ---- billentyűk ----

    /// A listának szóló billentyűket kiveszi, mielőtt az egui a Tabot és a nyilakat a maga módján kezelné.
    pub fn bemenet(&mut self, ctx: &egui::Context, raw: &mut egui::RawInput) {
        let masé = self.ablak.is_some() || self.kerdes.is_some() || self.parancs_fokusz || self.parancs_kell
            || self.nezo.as_ref().is_some_and(|n| n.kereso_nyitva())
            || egui::Popup::is_any_open(ctx);
        if masé {
            return;
        }
        raw.events.retain(|e| {
            let kell = matches!(e, Event::Text(_) | Event::Key { .. } | Event::Copy | Event::Cut | Event::Paste(_));
            if kell {
                self.bill_sor.push(e.clone());
            }
            !kell
        });
    }

    pub fn billentyuk(&mut self) {
        for e in std::mem::take(&mut self.bill_sor) {
            // Ha közben ablak nyílt, a maradék leütés nem neki szólt.
            if self.ablak.is_some() || self.kerdes.is_some() {
                break;
            }
            match e {
                Event::Key { key, pressed: true, modifiers, repeat, .. } => {
                    if let Some(n) = &mut self.nezo {
                        if !n.bill(key, modifiers) {
                            self.nezo = None;
                        }
                    } else if !(repeat && matches!(key, Key::Enter | Key::Escape | Key::Backspace) && self.gyors.is_empty()) {
                        self.bill(key, modifiers);
                    }
                }
                Event::Text(t) if self.nezo.is_none() => self.szoveg(&t),
                Event::Copy if self.nezo.is_none() => self.utat_masol(),
                _ => {}
            }
        }
    }

    pub fn utat_masol(&mut self) {
        let f = self.panelek[self.aktiv].ful();
        let h = f.hely.szoveg();
        let v: Vec<String> = f.valasztott().iter().map(|e| format!("{}\\{}", h.trim_end_matches('\\'), e.nev)).collect();
        if !v.is_empty() {
            self.uzenet = format!("{} útvonal a vágólapon.", v.len());
            self.ctx.copy_text(v.join("\r\n"));
        }
    }

    pub fn szoveg(&mut self, t: &str) {
        if self.gyors.is_empty() {
            match t {
                "+" => return self.nyit(Ablak::Minta { be: true, beirt: "*.*".into() }),
                "-" => return self.nyit(Ablak::Minta { be: false, beirt: "*.*".into() }),
                "*" => return self.megfordit(),
                " " => return,
                _ => {}
            }
        }
        if self.b.betu_parancs && self.gyors.is_empty() {
            self.parancs += t;
            self.parancs_kell = true;
            return;
        }
        let uj = format!("{}{t}", self.gyors);
        // Ami nem visz sehova, azt nem vesszük fel.
        if self.keres(&uj, 0) {
            self.gyors = uj;
        }
    }

    fn megfordit(&mut self) {
        let f = self.panelek[self.aktiv].ful_mut();
        for e in f.elemek.iter().filter(|e| !e.mappa) {
            if !f.kijelolt.remove(&e.nev) {
                f.kijelolt.insert(e.nev.clone());
            }
        }
    }

    /// Ugrás a gyorskeresés találatára: előbb a névkezdet, aztán a név belseje. `ir`: 1 következő, -1 előző.
    fn keres(&mut self, k: &str, ir: i32) -> bool {
        let k = k.to_lowercase();
        let csak_eleje = self.b.nevkezdet;
        let f = self.panelek[self.aktiv].ful_mut();
        let n = f.elemek.len();
        let nevek: Vec<String> = f.elemek.iter().map(|e| if e.szulo() { String::new() } else { e.nev.to_lowercase() }).collect();
        let eleje = csak_eleje || nevek.iter().any(|s| s.starts_with(&k));
        let jo = |i: usize| if eleje { nevek[i].starts_with(&k) } else { nevek[i].contains(&k) };
        let t = match ir {
            0 => (0..n).map(|i| (f.kurzor + i) % n).find(|i| jo(*i)),
            1 => (f.kurzor + 1..n).find(|i| jo(*i)),
            _ => (0..f.kurzor).rev().find(|i| jo(*i)),
        };
        if let Some(t) = t {
            f.kurzor = t;
            f.kurzorhoz = true;
        }
        t.is_some()
    }

    pub fn valt(&mut self) {
        self.gyors.clear();
        self.aktiv = 1 - self.aktiv;
    }

    fn lep(&mut self, uj: usize) {
        let f = self.panelek[self.aktiv].ful_mut();
        f.kurzor = uj.min(f.elemek.len().saturating_sub(1));
        f.kurzorhoz = true;
    }

    fn jelol(&mut self) {
        let f = self.panelek[self.aktiv].ful_mut();
        if let Some(n) = f.akt().filter(|e| !e.szulo()).map(|e| e.nev.clone())
            && !f.kijelolt.remove(&n)
        {
            f.kijelolt.insert(n);
        }
    }

    pub fn bill(&mut self, k: Key, m: Modifiers) {
        let i = self.aktiv;
        let f = self.panelek[i].ful();
        let (kur, n) = (f.kurzor, f.elemek.len());
        let oldal = ((f.lathato / self.sormagassag()) as usize).saturating_sub(1).max(1);
        let gyors = !self.gyors.is_empty();
        match k {
            Key::Tab if m.ctrl => {
                let p = &self.panelek[i];
                let l = p.fulek.len();
                let u = (p.aktiv + if m.shift { l - 1 } else { 1 }) % l;
                self.fulre(i, u);
            }
            Key::Tab => self.valt(),
            Key::ArrowUp | Key::ArrowDown if gyors => {
                let g = self.gyors.clone();
                self.keres(&g, if k == Key::ArrowDown { 1 } else { -1 });
            }
            Key::ArrowLeft if m.alt => self.vissza(),
            Key::ArrowUp | Key::ArrowDown => {
                if m.shift {
                    self.jelol();
                }
                self.lep(if k == Key::ArrowUp { kur.saturating_sub(1) } else { kur + 1 });
            }
            Key::PageUp if m.ctrl => self.fel(i),
            Key::PageDown if m.ctrl => {
                let f = self.panelek[i].ful();
                match (&f.hely, f.akt()) {
                    (Hely::Mappa(p), Some(e)) if !f.tolt() && e.kit().eq_ignore_ascii_case("exe") => {
                        let zip = p.join(&e.nev);
                        self.megy(i, Hely::Zip { zip, belul: String::new() }, None)
                    }
                    _ => self.belep(),
                }
            }
            Key::PageUp => self.lep(kur.saturating_sub(oldal)),
            Key::PageDown => self.lep(kur + oldal),
            Key::Home => self.lep(0),
            Key::End => self.lep(n),
            Key::Enter if m.alt => self.tulajdonsag(),
            Key::Enter => self.belep(),
            Key::Backspace if gyors => {
                self.gyors.pop();
            }
            Key::Backspace => self.fel(i),
            Key::Escape => {
                if gyors {
                    self.gyors.clear();
                } else {
                    self.uzenet.clear();
                    self.panelek[i].ful_mut().kijelolt.clear();
                }
            }
            Key::Insert => {
                self.jelol();
                self.lep(kur + 1);
            }
            Key::Space if !gyors => {
                self.jelol();
                self.mappa_meret();
            }
            Key::F1 if m.alt => self.nyit_meghajto(0),
            Key::F2 if m.alt => self.nyit_meghajto(1),
            Key::F4 if m.alt => self.ctx.send_viewport_cmd(egui::ViewportCommand::Close),
            Key::F5 if m.alt || m.ctrl => self.becsomagol_kerdez(false),
            Key::F6 if m.ctrl => self.becsomagol_kerdez(true),
            Key::F9 if m.alt => self.kicsomagol_kerdez(),
            Key::F1 => self.nyit(Ablak::Sugo),
            Key::F2 => self.frissit_mind(),
            Key::F3 => self.nezet(),
            Key::F4 => self.szerkeszt(),
            Key::F5 => self.masol_kerdez(false),
            Key::F6 if m.shift => self.atnevez_kerdez(),
            Key::F6 => self.masol_kerdez(true),
            Key::F7 => self.ujmappa_kerdez(),
            Key::F8 if m.ctrl => self.torol_kerdez(true),
            Key::F8 | Key::Delete => self.torol_kerdez(false),
            Key::A if m.ctrl => {
                let f = self.panelek[i].ful_mut();
                f.kijelolt = f.elemek.iter().filter(|e| !e.szulo()).map(|e| e.nev.clone()).collect();
            }
            Key::D if m.ctrl => self.nyit(Ablak::Kedvencek { ix: 0 }),
            Key::E if m.ctrl => self.parancs_kell = true,
            Key::G if m.ctrl => self.github_nyit(),
            Key::H if m.ctrl => {
                self.b.rejtett = !self.b.rejtett;
                self.b.rendszer = self.b.rejtett;
                self.frissit_mind();
            }
            Key::L if m.ctrl => {
                let beirt = self.panelek[i].ful().hely.mappa().display().to_string();
                self.nyit(Ablak::Ugras { panel: i, beirt });
            }
            Key::R if m.ctrl => self.frissit_mind(),
            Key::T if m.ctrl => self.uj_ful(i),
            Key::W if m.ctrl => self.ful_bezar(i, self.panelek[i].aktiv),
            Key::U if m.ctrl => {
                self.panelek.swap(0, 1);
                self.valt();
                self.figyelest_allit();
                self.ment();
            }
            Key::Backslash if m.ctrl => self.gyokerbe(i),
            _ => {}
        }
    }

    pub fn frissit_mind(&mut self) {
        self.frissit(0);
        self.frissit(1);
        self.ment();
    }

    pub fn nyit_meghajto(&mut self, panel: usize) {
        let ix = win::melyik(&self.meghajtok, &self.panelek[panel].ful().hely.mappa()).unwrap_or(0);
        self.nyit(Ablak::Meghajto { panel, ix });
    }

    pub fn tulajdonsag(&mut self) {
        let f = self.panelek[self.aktiv].ful();
        if let (Hely::Mappa(p), Some(e)) = (&f.hely, f.akt().filter(|e| !e.szulo())) {
            win::tulajdonsagok(&p.join(&e.nev), self.hwnd);
        }
    }

    pub fn sormagassag(&self) -> f32 {
        (self.b.betu * 1.6).round().max(if self.b.ikonok == Ikonok::Nincs { 0.0 } else { self.b.ikon_meret as f32 + 2.0 })
    }
}

/// „3 fájl, 2 mappa” vagy egyetlen elemnél a neve.
pub fn leiras(v: &[Elem]) -> String {
    if let [e] = v {
        return format!("„{}”", e.nev);
    }
    let m = v.iter().filter(|e| e.mappa).count();
    match (v.len() - m, m) {
        (f, 0) => format!("{f} fájl"),
        (0, m) => format!("{m} mappa"),
        (f, m) => format!("{f} fájl és {m} mappa"),
    }
}

/// `*` és `?` minta; a `*.*` mindenre illik.
pub fn illik(m: &str, n: &str) -> bool {
    if m == "*.*" {
        return true;
    }
    let (m, n): (Vec<char>, Vec<char>) = (m.chars().collect(), n.chars().collect());
    let (mut i, mut j, mut cs, mut jel) = (0, 0, None, 0);
    while j < n.len() {
        if i < m.len() && (m[i] == '?' || m[i] == n[j]) && m[i] != '*' {
            i += 1;
            j += 1;
        } else if i < m.len() && m[i] == '*' {
            cs = Some(i);
            jel = j;
            i += 1;
        } else if let Some(c) = cs {
            i = c + 1;
            jel += 1;
            j = jel;
        } else {
            return false;
        }
    }
    m[i..].iter().all(|c| *c == '*')
}
