//! Zip és 7z: megnézés mappaként, kicsomagolás, becsomagolás. Meglévő zip tartalmát nem módosítja.

use crate::fajl::Elem;
use crate::hetz::{self, Ero, Forma, Tomorites};
use crate::kozos::biztonsagos;
use crate::muvelet::{Dontes, Eredeti, Megse, Munka, benne, eldob, hiba_szoveg, letezik, torol_fajl, torol_mappa};
use crate::win;
use chrono::{DateTime, Local, NaiveDateTime, TimeZone};
use std::collections::{BTreeMap, HashMap};
use std::fs::{self, File};
use std::io::{self, BufReader, BufWriter, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering::Relaxed;
use std::time::SystemTime;
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipArchive, ZipWriter};

#[derive(Clone, Debug)]
pub struct Tetel {
    pub ix: usize,
    /// `/`-rel tagolt név, a végén `/` nélkül.
    pub nev: String,
    pub mappa: bool,
    pub meret: u64,
    pub ido: Option<SystemTime>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Tipus {
    #[default]
    Zip,
    Hetz,
}

#[derive(Debug, Default)]
pub struct Tartalom {
    pub tipus: Tipus,
    pub tetelek: Vec<Tetel>,
    /// Veszélyes vagy a Windowson nem létező nevek (`..\`, `C:`): nem jelennek meg, és nem bonthatók ki.
    pub rosszak: usize,
}

/// A jelzés nélküli nevet a Windows magyar zipelője 852-es kódlappal írta.
fn nev(nyers: &[u8]) -> String {
    match std::str::from_utf8(nyers) {
        Ok(s) => s.to_string(),
        Err(_) => win::kodlapbol(nyers, 852),
    }
}

fn zip_hiba(e: &zip::result::ZipError) -> String {
    match e {
        zip::result::ZipError::Io(e) => hiba_szoveg(e),
        zip::result::ZipError::UnsupportedArchive(s) if s.to_lowercase().contains("password") => {
            "jelszóval védett, ezt a program nem bontja ki".into()
        }
        zip::result::ZipError::UnsupportedArchive(_) => "nem támogatott tömörítés".into(),
        _ => format!("sérült vagy nem zip ({e})"),
    }
}

fn megnyit(p: &Path) -> Result<ZipArchive<BufReader<File>>, String> {
    let f = File::open(win::hosszu(p)).map_err(|e| hiba_szoveg(&e))?;
    ZipArchive::new(BufReader::new(f)).map_err(|e| zip_hiba(&e))
}

/// Ezekbe Enterrel is be lehet lépni; exébe csak Ctrl+PgDn-nel.
pub fn csomag(kit: &str) -> bool {
    ["zip", "7z"].iter().any(|k| kit.eq_ignore_ascii_case(k))
}

/// A tartalomjegyzék; a fajtát a fájl eleje dönti el, nem a neve.
pub fn tartalom(p: &Path) -> Result<Tartalom, String> {
    let mut f = File::open(win::hosszu(p)).map_err(|e| hiba_szoveg(&e))?;
    if crate::kozos::hetz_kezdet(&mut f).map_err(|e| hiba_szoveg(&e))?.is_some() {
        return hetz::tartalom(p);
    }
    let mut z = megnyit(p)?;
    let mut t = Tartalom::default();
    for ix in 0..z.len() {
        let f = z.by_index_raw(ix).map_err(|e| zip_hiba(&e))?;
        let n = nev(f.name_raw());
        match biztonsagos(&n) {
            Some(b) => t.tetelek.push(Tetel {
                ix,
                nev: b,
                mappa: n.ends_with('/') || n.ends_with('\\'),
                meret: f.size(),
                ido: f.last_modified().and_then(|d| {
                    let n = NaiveDateTime::try_from(d).ok()?;
                    Local.from_local_datetime(&n).earliest().map(SystemTime::from)
                }),
            }),
            None => t.rosszak += 1,
        }
    }
    Ok(t)
}

/// Egy zipen belüli mappa tartalma. A `belul` üres a gyökérnél, különben `a/b`.
pub fn lista(t: &Tartalom, belul: &str) -> Vec<Elem> {
    let elo = if belul.is_empty() { String::new() } else { format!("{belul}/") };
    let mut m: BTreeMap<String, Elem> = BTreeMap::new();
    for e in &t.tetelek {
        let Some(r) = e.nev.strip_prefix(&elo) else { continue };
        if r.is_empty() {
            continue;
        }
        let (n, mappa, sajat) = match r.split_once('/') {
            Some((a, _)) => (a, true, false),
            None => (r, e.mappa, true),
        };
        let u = m.entry(n.to_string()).or_insert_with(|| Elem {
            nev: n.to_string(),
            mappa,
            ..Default::default()
        });
        if sajat {
            u.ido = e.ido;
            if !e.mappa {
                u.meret = e.meret;
            }
        }
    }
    m.into_values().collect()
}

impl Munka {
    pub(crate) fn kicsomagol(&mut self, zip: &Path, nevek: &[String], alap: &str, cel: &Path) -> Result<bool, Megse> {
        let t = match tartalom(zip) {
            Ok(x) => x,
            Err(e) => {
                self.hiba(zip, e);
                return Ok(false);
            }
        };
        let elo = if alap.is_empty() { String::new() } else { format!("{alap}/") };
        let kell: Vec<&Tetel> = t
            .tetelek
            .iter()
            .filter(|e| nevek.iter().any(|n| e.nev == *n || e.nev.starts_with(&format!("{n}/")) || n.is_empty()))
            .collect();
        self.h.ossz_db.store(kell.len() as u64, Relaxed);
        self.h.ossz_bajt.store(kell.iter().map(|e| e.meret).sum(), Relaxed);
        // Az internetről letöltött zip jelzését a kibontott fájlok is megkapják.
        let zona = fs::read(adatfolyam(zip)).ok();
        if let Err(e) = fs::create_dir_all(win::hosszu(cel)) {
            return self.io_hiba(cel, &e);
        }
        if t.tipus == Tipus::Hetz {
            self.hetz_kibont(zip, &kell, &elo, cel, zona.as_deref())?;
            return self.rosszak(zip, t.rosszak);
        }
        let mut z = match megnyit(zip) {
            Ok(z) => z,
            Err(e) => {
                self.hiba(zip, e);
                return Ok(false);
            }
        };
        for e in kell {
            self.el()?;
            let bel = e.nev.strip_prefix(&elo).unwrap_or(&e.nev);
            let d = cel.join(bel.replace('/', "\\"));
            self.most(&d);
            let szulo = if e.mappa { d.as_path() } else { d.parent().unwrap_or(cel) };
            if let Err(h) = fs::create_dir_all(win::hosszu(szulo)) {
                self.io_hiba(szulo, &h)?;
                continue;
            }
            if e.mappa {
                continue;
            }
            let kezdet = self.h.bajt.load(Relaxed);
            if let Dontes::Ir { cel: d, felulir } = self.dont(&d, e.meret, e.ido)? {
                let tmp = self.ideiglenes(&d);
                match self.kibont(&mut z, e, &tmp, zona.as_deref()) {
                    Ok(()) => {
                        if self.nevet_kap(&tmp, &d, felulir)? {
                            self.kesz += 1;
                        }
                    }
                    Err(h) => {
                        eldob(&tmp);
                        self.el()?;
                        match h {
                            Hiba::Io(h) => {
                                self.io_hiba(&d, &h)?;
                            }
                            Hiba::Zip(h) => self.hiba(&d, h),
                        }
                    }
                }
            }
            self.h.bajt.store(kezdet + e.meret, Relaxed);
            self.h.db.fetch_add(1, Relaxed);
        }
        self.rosszak(zip, t.rosszak)
    }

    fn rosszak(&mut self, zip: &Path, n: usize) -> Result<bool, Megse> {
        if n > 0 {
            self.hiba(zip, format!("{n} bejegyzés neve hibás vagy veszélyes, kimaradt"));
        }
        Ok(true)
    }

    fn kibont(&mut self, z: &mut ZipArchive<BufReader<File>>, e: &Tetel, tmp: &Path, zona: Option<&[u8]>) -> Result<(), Hiba> {
        let mut be = z.by_index(e.ix).map_err(|h| Hiba::Zip(zip_hiba(&h)))?;
        let mut ki = File::create_new(win::hosszu(tmp)).map_err(Hiba::Io)?;
        self.atir(&mut be, &mut ki, Some(e.meret))?;
        if let Some(z) = zona {
            let _ = fs::write(adatfolyam(tmp), z);
        }
        if let Some(i) = e.ido {
            let _ = ki.set_modified(i);
        }
        Ok(())
    }

    /// Átírás haladással. `var`: a várt méret; ennél több adat hibás (vagy bomba) zipre vall.
    pub(crate) fn atir(&self, be: &mut impl Read, ki: &mut impl Write, var: Option<u64>) -> Result<(), Hiba> {
        let mut b = vec![0u8; 256 * 1024];
        let mut n = 0u64;
        loop {
            if self.h.megse.load(Relaxed) {
                return Err(Hiba::Zip("megszakítva".into()));
            }
            let k = be.read(&mut b).map_err(|e| match e.raw_os_error() {
                Some(_) => Hiba::Io(e),
                None => Hiba::Zip("sérült adat a csomagban".into()),
            })?;
            if k == 0 {
                break;
            }
            n += k as u64;
            if var.is_some_and(|v| n > v) {
                return Err(Hiba::Zip("nagyobb, mint amit a csomag állít róla".into()));
            }
            ki.write_all(&b[..k]).map_err(Hiba::Io)?;
            self.h.bajt.fetch_add(k as u64, Relaxed);
        }
        if var.is_some_and(|v| n != v) {
            return Err(Hiba::Zip("hiányos adat a csomagban".into()));
        }
        Ok(())
    }

    pub(crate) fn becsomagol(&mut self, utak: &[PathBuf], zip: &Path, m: Tomorites, mozgat: bool) -> Result<bool, Megse> {
        if mozgat && utak.iter().any(|u| benne(u, zip)) {
            self.hiba(zip, "a csomag nem kerülhet abba, amit áthelyezel");
            return Ok(false);
        }
        let hibak = self.hibak.len();
        let mut lista: Vec<(PathBuf, String, fs::Metadata)> = vec![];
        for u in utak {
            let Some(n) = u.file_name() else { continue };
            self.gyujt(u, &n.to_string_lossy(), &mut lista)?;
        }
        self.h.ossz_db.store(lista.len() as u64, Relaxed);
        // Áthelyezésnél az összehasonlítás még egyszer végigolvassa.
        let menet = if mozgat { 2 } else { 1 };
        self.h.ossz_bajt.store(menet * lista.iter().filter(|l| l.2.is_file()).map(|l| l.2.len()).sum::<u64>(), Relaxed);
        let Dontes::Ir { cel, felulir } = self.dont(zip, 0, Some(SystemTime::now()))? else { return Ok(false) };
        // A felülírandó régi zip ne kerüljön bele az újba.
        lista.retain(|l| win::rovid(&l.0).to_string_lossy().to_lowercase() != cel.to_string_lossy().to_lowercase());
        if let Some(p) = cel.parent()
            && let Err(e) = fs::create_dir_all(win::hosszu(p))
        {
            return self.io_hiba(p, &e);
        }
        let tmp = self.ideiglenes(&cel);
        let r = if m.forma == Forma::Zip { self.zipet_ir(&lista, &tmp, m.ero) } else { self.hetz_ir(&lista, &tmp, m) };
        match r {
            Ok(n) => {
                let teljes = self.hibak.len() == hibak;
                if mozgat && teljes {
                    if let Some(k) = &mut self.kozben {
                        k(&tmp);
                    }
                    let baj = self.csomag_egyezik(&lista, &tmp);
                    if !matches!(baj, Ok(None)) {
                        eldob(&tmp);
                    }
                    if let Some(b) = baj? {
                        self.hiba(&cel, format!("a csomag nem egyezik az eredetivel ({b}); a csomag nem készült el, és semmi nem törlődött"));
                        return Ok(false);
                    }
                }
                if !self.nevet_kap(&tmp, &cel, felulir)? {
                    return Ok(false);
                }
                self.kesz += n;
                if mozgat && !teljes {
                    self.hiba(&cel, "nem minden került a csomagba, ezért az eredetik mind a helyükön maradtak");
                } else if mozgat {
                    self.eredetik_torlese(&lista)?;
                }
                Ok(true)
            }
            Err(h) => {
                eldob(&tmp);
                self.el()?;
                match h {
                    Hiba::Io(e) => self.io_hiba(&cel, &e),
                    Hiba::Zip(e) => {
                        self.hiba(&cel, e);
                        Ok(false)
                    }
                }
            }
        }
    }

    /// A kész csomag visszaolvasva, bájtról bájtra az eredetikkel. `None`: minden egyezik.
    fn csomag_egyezik(&mut self, lista: &[Eredeti], tmp: &Path) -> Result<Option<String>, Megse> {
        win::gyorsitotar_ki(tmp);
        let t = match tartalom(tmp) {
            Ok(t) => t,
            Err(e) => return Ok(Some(e)),
        };
        let kell: HashMap<&str, &Eredeti> = lista.iter().map(|l| (l.1.as_str(), l)).collect();
        if let Some(l) = lista.iter().find(|l| l.0.to_str().is_none()) {
            return Ok(Some(format!("{}: a neve nem tárolható pontosan", l.1)));
        }
        let mut kesz: HashMap<&str, bool> = HashMap::new();
        for e in &t.tetelek {
            match kell.get(e.nev.as_str()) {
                Some(l) if l.2.is_dir() == e.mappa && (e.mappa || l.2.len() == e.meret) => {
                    kesz.insert(l.1.as_str(), e.mappa);
                }
                _ => return Ok(Some(format!("{}: eltér a mérete", e.nev))),
            }
        }
        if let Some(l) = lista.iter().find(|l| !kesz.contains_key(l.1.as_str())) {
            return Ok(Some(format!("{}: hiányzik, vagy ilyen név nem bontható ki", l.1)));
        }
        let mut baj = None;
        let mut egy = |nev: &str, be: &mut dyn Read| -> io::Result<bool> {
            let Some(l) = kell.get(nev) else { return Ok(true) };
            *self.h.most.lock().unwrap() = format!("Összehasonlítás: {}", win::rovid(&l.0).display());
            let r = self.azonos_tartalom(&l.0, be);
            if self.h.megse.load(Relaxed) {
                return Ok(false);
            }
            match r {
                Ok(true) if valtozatlan(l) => {
                    kesz.insert(l.1.as_str(), true);
                    return Ok(true);
                }
                Ok(true) => baj = Some(format!("{nev}: közben megváltozott")),
                Ok(false) => baj = Some(format!("{nev}: más a tartalma")),
                Err(e) => baj = Some(format!("{nev}: {}", hiba_szoveg(&e))),
            }
            Ok(false)
        };
        let r = if t.tipus == Tipus::Hetz {
            hetz::bejar(tmp, |n, be| egy(&n.replace('\\', "/"), be)).map_err(|h| h.szoveg())
        } else {
            megnyit(tmp).and_then(|mut z| {
                for e in t.tetelek.iter().filter(|e| !e.mappa) {
                    let mut be = z.by_index(e.ix).map_err(|h| zip_hiba(&h))?;
                    if !egy(&e.nev, &mut be).map_err(|h| hiba_szoveg(&h))? {
                        break;
                    }
                }
                Ok(())
            })
        };
        self.el()?;
        Ok(baj.or(r.err()).or_else(|| kesz.iter().find(|k| !k.1).map(|k| format!("{}: nem olvasható vissza", k.0))))
    }

    /// Csak a sikeres összehasonlítás után. Ami közben megváltozott vagy odakerült, megmarad.
    pub(crate) fn eredetik_torlese(&mut self, lista: &[Eredeti]) -> Result<(), Megse> {
        for l in lista.iter().filter(|l| !l.2.is_dir()) {
            self.el()?;
            self.most(&l.0);
            if !valtozatlan(l) {
                self.hiba(&l.0, "közben megváltozott, a helyén maradt");
            } else if let Err(e) = torol_fajl(&win::hosszu(&l.0)) {
                self.hiba(&l.0, format!("a másolata kész, de az eredeti nem törölhető: {}", hiba_szoveg(&e)));
            }
        }
        // Belülről kifelé: a hosszabb út van beljebb.
        let mut mappak: Vec<&Eredeti> = lista.iter().filter(|l| l.2.is_dir()).collect();
        mappak.sort_by_key(|l| std::cmp::Reverse(l.0.components().count()));
        for l in mappak {
            if let Err(e) = torol_mappa(&win::hosszu(&l.0)) {
                self.hiba(&l.0, format!("a mappa a helyén maradt: {}", hiba_szoveg(&e)));
            }
        }
        Ok(())
    }

    fn gyujt(&mut self, p: &Path, n: &str, l: &mut Vec<(PathBuf, String, fs::Metadata)>) -> Result<(), Megse> {
        self.el()?;
        let md = match fs::symlink_metadata(win::hosszu(p)) {
            Ok(m) => m,
            Err(e) => {
                self.io_hiba(p, &e)?;
                return Ok(());
            }
        };
        if md.is_symlink() {
            self.hiba(p, "hivatkozás, kimaradt");
            return Ok(());
        }
        let mappa = md.is_dir();
        l.push((p.to_path_buf(), n.to_string(), md));
        if mappa {
            match fs::read_dir(win::hosszu(p)) {
                Ok(d) => {
                    for e in d {
                        let nn = match e {
                            Ok(e) => e.file_name(),
                            Err(e) => {
                                self.io_hiba(p, &e)?;
                                continue;
                            }
                        };
                        self.gyujt(&p.join(&nn), &format!("{n}/{}", nn.to_string_lossy()), l)?;
                    }
                }
                Err(e) => {
                    self.io_hiba(p, &e)?;
                }
            }
        }
        Ok(())
    }

    fn zipet_ir(&mut self, lista: &[(PathBuf, String, fs::Metadata)], tmp: &Path, ero: Ero) -> Result<usize, Hiba> {
        let zh = |e: zip::result::ZipError| match e {
            zip::result::ZipError::Io(e) => Hiba::Io(e),
            e => Hiba::Zip(zip_hiba(&e)),
        };
        let f = File::create_new(win::hosszu(tmp)).map_err(Hiba::Io)?;
        let mut z = ZipWriter::new(BufWriter::new(f));
        let mut db = 0;
        for (p, n, md) in lista {
            self.most(p);
            let mut o = SimpleFileOptions::default()
                .compression_method(CompressionMethod::Deflated)
                .compression_level(Some(match ero {
                    Ero::Gyors => 1,
                    Ero::Normal => 6,
                    Ero::Legerosebb => 9,
                }))
                .large_file(md.len() >= 0xF000_0000);
            if let Ok(i) = md.modified()
                && let Ok(d) = zip::DateTime::try_from(DateTime::<Local>::from(i).naive_local())
            {
                o = o.last_modified_time(d);
            }
            if md.is_dir() {
                z.add_directory(n.as_str(), o).map_err(zh)?;
            } else {
                // Előbb nyitjuk: ami nem olvasható, az ne kerüljön be üresen.
                let mut be = match File::open(win::hosszu(p)) {
                    Ok(b) => b,
                    Err(e) => {
                        self.hiba(p, hiba_szoveg(&e));
                        continue;
                    }
                };
                z.start_file(n.as_str(), o).map_err(zh)?;
                self.atir(&mut be, &mut z, None).map_err(|e| match e {
                    Hiba::Io(e) => Hiba::Zip(format!("{}: {}; a zip nem készült el", p.display(), hiba_szoveg(&e))),
                    e => e,
                })?;
            }
            db += 1;
            self.h.db.fetch_add(1, Relaxed);
        }
        let mut b = z.finish().map_err(zh)?;
        b.flush().map_err(Hiba::Io)?;
        b.get_ref().sync_all().map_err(Hiba::Io)?;
        Ok(db)
    }
}

fn valtozatlan(l: &Eredeti) -> bool {
    fs::symlink_metadata(win::hosszu(&l.0)).is_ok_and(|m| m.len() == l.2.len() && m.modified().ok() == l.2.modified().ok())
}

pub(crate) enum Hiba {
    Io(io::Error),
    Zip(String),
}

impl Hiba {
    pub fn szoveg(&self) -> String {
        match self {
            Hiba::Io(e) => hiba_szoveg(e),
            Hiba::Zip(s) => s.clone(),
        }
    }
}

pub(crate) fn adatfolyam(p: &Path) -> PathBuf {
    let mut o = win::hosszu(p).into_os_string();
    o.push(":Zone.Identifier");
    o.into()
}

/// Egy fájl kibontása megnézéshez, írásvédetten, a saját ideiglenes mappánkba.
pub fn megnezesre(zip: &Path, belso: &str) -> Result<PathBuf, String> {
    let gy = ideiglenes_mappa();
    let cel = (1..)
        .map(|i| gy.join(format!("{}-{i}", std::process::id())))
        .find(|p| !letezik(p))
        .unwrap();
    let alap = belso.rsplit_once('/').map_or("", |x| x.0);
    let mut m = Munka::uj(Default::default(), Box::new(|_| crate::muvelet::Valasz::Megse));
    let _ = m.kicsomagol(zip, &[belso.to_string()], alap, &cel);
    let f = cel.join(belso.rsplit('/').next().unwrap_or(belso));
    if !letezik(&f) {
        return Err(m.hibak.first().cloned().unwrap_or_else(|| "nem bontható ki".into()));
    }
    if let Ok(md) = fs::metadata(&f) {
        let mut j = md.permissions();
        j.set_readonly(true);
        let _ = fs::set_permissions(&f, j);
    }
    Ok(f)
}

pub fn ideiglenes_mappa() -> PathBuf {
    std::env::temp_dir().join("Discovery_megnezes")
}

/// Induláskor: a saját, egy hétnél régebbi megnézett példányok törlése.
pub fn takarit() {
    for e in fs::read_dir(ideiglenes_mappa()).into_iter().flatten().flatten() {
        let regi = e.metadata().and_then(|m| m.modified()).is_ok_and(|i| {
            i.elapsed().is_ok_and(|d| d.as_secs() > 7 * 86400)
        });
        if regi && e.file_type().is_ok_and(|t| t.is_dir()) {
            for f in fs::read_dir(e.path()).into_iter().flatten().flatten() {
                eldob(&f.path());
            }
            let _ = fs::remove_dir(e.path());
        }
    }
}
