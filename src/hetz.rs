//! 7z (LZMA2) és önkicsomagoló exe.

use crate::kozos::{Eltolt, biztonsagos, hetz_kezdet};
use crate::muvelet::{Dontes, Haladas, Megse, Munka, eldob, hiba_szoveg};
use crate::win;
use crate::zipek::{Hiba, Tartalom, Tetel, Tipus, adatfolyam};
use serde::{Deserialize, Serialize};
use sevenz_rust2::encoder_options::Lzma2Options;
use sevenz_rust2::{ArchiveEntry, ArchiveReader, ArchiveWriter, EncoderConfiguration, EncoderMethod, Error, NtTime, Password, SourceReader};
use std::collections::HashMap;
use std::fs::{self, File};
use std::io::{self, BufReader, BufWriter, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering::Relaxed;
use std::sync::{Arc, Mutex};

/// Az önkicsomagoló program; a build.rs fordítja le a kicsomagolo mappából.
const KICSOMAGOLO: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/kicsomagolo.exe"));
/// Ennél nagyobb exét a Windows nem indít el.
const EXE_KORLAT: u64 = (4 << 30) - (1 << 20);

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub enum Forma {
    Zip,
    Hetz,
    Exe,
}

impl Forma {
    pub fn kit(self) -> &'static str {
        match self {
            Forma::Zip => "zip",
            Forma::Hetz => "7z",
            Forma::Exe => "exe",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub enum Ero {
    Gyors,
    Normal,
    Legerosebb,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Tomorites {
    pub forma: Forma,
    pub ero: Ero,
}

fn hiba(e: Error) -> Hiba {
    match e {
        Error::Io(e, _) | Error::FileOpen(e, _) if e.raw_os_error().is_some() => Hiba::Io(e),
        Error::PasswordRequired | Error::MaybeBadPassword(_) => Hiba::Zip("jelszóval védett, ezt a program nem bontja ki".into()),
        Error::UnsupportedCompressionMethod(m) => Hiba::Zip(format!("nem támogatott tömörítés ({m})")),
        Error::BadSignature(_) => Hiba::Zip("nem 7z fájl".into()),
        _ => Hiba::Zip("sérült 7z".into()),
    }
}

type Olvaso = ArchiveReader<Eltolt<BufReader<File>>>;

fn nyit(p: &Path) -> Result<Olvaso, Hiba> {
    let mut f = BufReader::with_capacity(1 << 20, File::open(win::hosszu(p)).map_err(Hiba::Io)?);
    let k = hetz_kezdet(&mut f).map_err(Hiba::Io)?.ok_or(Hiba::Zip("nem 7z fájl".into()))?;
    ArchiveReader::new(Eltolt::uj(f, k).map_err(Hiba::Io)?, Password::empty()).map_err(hiba)
}

pub fn tartalom(p: &Path) -> Result<Tartalom, String> {
    let z = nyit(p).map_err(|h| h.szoveg())?;
    let mut t = Tartalom { tipus: Tipus::Hetz, ..Default::default() };
    for (ix, f) in z.archive().files.iter().enumerate().filter(|f| !f.1.is_anti_item) {
        match biztonsagos(&f.name) {
            Some(nev) => t.tetelek.push(Tetel {
                ix,
                nev,
                mappa: f.is_directory,
                meret: f.size,
                ido: f.has_last_modified_date.then(|| f.last_modified_date.into()),
            }),
            None => t.rosszak += 1,
        }
    }
    Ok(t)
}

/// A fájlok sorban, a tartalmukkal. A `fv` hamis értékére a bejárás megáll.
pub fn bejar(p: &Path, mut fv: impl FnMut(&str, &mut dyn Read) -> io::Result<bool>) -> Result<(), Hiba> {
    nyit(p)?
        .for_each_entries(|e, be| {
            if e.is_directory || e.is_anti_item {
                return Ok(true);
            }
            fv(&e.name, be).map_err(|h| Error::Io(h, "".into()))
        })
        .map_err(hiba)
}

/// A becsomagolandó fájl csak akkor nyílik meg, amikor sorra kerül.
struct Lusta {
    ut: PathBuf,
    f: Option<File>,
    kesz: bool,
    h: Arc<Haladas>,
    baj: Arc<Mutex<Option<String>>>,
}

impl Lusta {
    fn belso(&mut self, b: &mut [u8]) -> io::Result<usize> {
        if self.f.is_none() {
            *self.h.most.lock().unwrap() = self.ut.display().to_string();
            self.f = Some(File::open(win::hosszu(&self.ut))?);
        }
        self.f.as_mut().unwrap().read(b)
    }
}

impl Read for Lusta {
    fn read(&mut self, b: &mut [u8]) -> io::Result<usize> {
        if self.kesz || b.is_empty() {
            return Ok(0);
        }
        if self.h.megse.load(Relaxed) {
            return Err(io::Error::other("megszakítva"));
        }
        match self.belso(b) {
            Ok(0) => {
                self.kesz = true;
                self.f = None;
                if self.h.db.fetch_add(1, Relaxed) + 1 >= self.h.ossz_db.load(Relaxed) {
                    *self.h.most.lock().unwrap() = "minden beolvasva, a tömörítés még tart…".into();
                }
                Ok(0)
            }
            Ok(n) => Ok(n),
            Err(e) => {
                *self.baj.lock().unwrap() = Some(format!("{}: {}", self.ut.display(), hiba_szoveg(&e)));
                Err(e)
            }
        }
    }
}

/// Ezek gépi kódot tartalmaznak; a 7z erre való szűrőjével jobban tömöríthetők.
const PROGRAMOK: [&str; 5] = ["exe", "dll", "sys", "ocx", "pyd"];

fn kit(p: &str) -> String {
    p.rsplit('/').next().unwrap_or(p).rsplit_once('.').map(|x| x.1.to_lowercase()).unwrap_or_default()
}

/// A memóriaigény szálanként kb. a szótár tízszerese, ezért erősebb fokozathoz kevesebb szál jár.
fn beallitas(ero: Ero, ossz: u64, h: &Haladas) -> Lzma2Options {
    const M: u64 = 1 << 20;
    let mag = std::thread::available_parallelism().map_or(4, |n| n.get() as u64);
    let (szint, szotar, darab, szal) = match ero {
        Ero::Gyors => (3, 4 * M, 16 * M, 16),
        Ero::Normal => (6, 32 * M, 96 * M, 8),
        Ero::Legerosebb => (9, 128 * M, 512 * M, 3),
    };
    let szotar = szotar.min(ossz.max(M).next_power_of_two());
    let mut o = Lzma2Options::from_level_mt(szint, szal.min(mag).min(ossz / darab + 1) as u32, darab);
    o.set_dictionary_size(szotar as u32);
    if ero == Ero::Legerosebb {
        o.set_nice_len(273);
    }
    o.set_cancellation(h.megse.clone());
    // A beolvasás jóval a tömörítés előtt jár: a sáv a ténylegesen tömörítettet mutassa.
    o.set_progress(h.bajt.clone());
    o
}

impl Munka {
    pub(crate) fn hetz_ir(&mut self, lista: &[(PathBuf, String, fs::Metadata)], tmp: &Path, m: Tomorites) -> Result<usize, Hiba> {
        let mut f = BufWriter::with_capacity(1 << 20, File::create_new(win::hosszu(tmp)).map_err(Hiba::Io)?);
        let mut alap = 0;
        if m.forma == Forma::Exe {
            f.write_all(KICSOMAGOLO).map_err(Hiba::Io)?;
            alap = KICSOMAGOLO.len() as u64;
        }
        let mut w = ArchiveWriter::new(Eltolt::uj(f, alap).map_err(Hiba::Io)?).map_err(hiba)?;
        let bejegyzes = |n: &str, md: &fs::Metadata| {
            let mut e = if md.is_dir() { ArchiveEntry::new_directory(n) } else { ArchiveEntry::new_file(n) };
            if let Some(i) = md.modified().ok().and_then(|i| NtTime::try_from(i).ok()) {
                e.last_modified_date = i;
                e.has_last_modified_date = true;
            }
            e
        };
        let mut db = 0;
        let mut fajlok = vec![];
        for l in lista {
            if l.2.is_dir() {
                w.push_archive_entry::<&[u8]>(bejegyzes(&l.1, &l.2), None).map_err(hiba)?;
                db += 1;
                self.h.db.fetch_add(1, Relaxed);
            } else if let Err(e) = File::open(win::hosszu(&l.0)) {
                self.hiba(&l.0, hiba_szoveg(&e));
            } else {
                let k = kit(&l.1);
                fajlok.push((!PROGRAMOK.contains(&k.as_str()), k, l));
            }
        }
        // Az egyforma fajták egymás mellett tömörödnek jól.
        fajlok.sort_by(|a, b| (a.0, &a.1, &a.2.1).cmp(&(b.0, &b.1, &b.2.1)));
        let baj: Arc<Mutex<Option<String>>> = Default::default();
        let mut i = 0;
        while i < fajlok.len() {
            // Egy tömb legfeljebb 2 GB: egyetlen fájl kibontásához ne kelljen az egészet végigolvasni.
            let (mut j, mut meret) = (i, 0u64);
            while j < fajlok.len() && fajlok[j].0 == fajlok[i].0 && (j == i || meret + fajlok[j].2.2.len() <= 2 << 30) {
                meret += fajlok[j].2.2.len();
                j += 1;
            }
            let mut modszer = vec![EncoderConfiguration::new(EncoderMethod::LZMA2).with_options(beallitas(m.ero, meret, &self.h).into())];
            if !fajlok[i].0 {
                modszer.push(EncoderConfiguration::new(EncoderMethod::BCJ_X86_FILTER));
            }
            w.set_content_methods(modszer);
            let resz = &fajlok[i..j];
            let e = resz.iter().map(|x| bejegyzes(&x.2.1, &x.2.2)).collect();
            let o = resz
                .iter()
                .map(|x| SourceReader::new(Lusta { ut: x.2.0.clone(), f: None, kesz: false, h: self.h.clone(), baj: baj.clone() }))
                .collect();
            let r = w.push_archive_entries(e, o).map(|_| ());
            if let Some(b) = baj.lock().unwrap().take() {
                return Err(Hiba::Zip(format!("{b}; a csomag nem készült el")));
            }
            r.map_err(hiba)?;
            db += j - i;
            i = j;
        }
        let mut f = w.finish().map_err(Hiba::Io)?.f;
        f.flush().map_err(Hiba::Io)?;
        let f = f.into_inner().map_err(|e| Hiba::Io(e.into_error()))?;
        f.sync_all().map_err(Hiba::Io)?;
        if m.forma == Forma::Exe && f.metadata().map_err(Hiba::Io)?.len() > EXE_KORLAT {
            return Err(Hiba::Zip("4 GB-nál nagyobb exét a Windows nem indít el; válaszd a 7z formát".into()));
        }
        Ok(db)
    }

    pub(crate) fn hetz_kibont(&mut self, p: &Path, kell: &[&Tetel], elo: &str, cel: &Path, zona: Option<&[u8]>) -> Result<(), Megse> {
        let mut z = match nyit(p) {
            Ok(z) => z,
            Err(h) => {
                self.hiba(p, h.szoveg());
                return Ok(());
            }
        };
        let mut terkep: HashMap<usize, &Tetel> = HashMap::new();
        for t in kell {
            // Előbb a mappák, az üresek is.
            if t.mappa {
                let d = cel.join(t.nev.strip_prefix(elo).unwrap_or(&t.nev).replace('/', "\\"));
                if let Err(e) = fs::create_dir_all(win::hosszu(&d)) {
                    self.io_hiba(&d, &e)?;
                }
            } else {
                terkep.insert(t.ix, t);
            }
        }
        // A bejárás sorrendje eltér a jegyzékétől, ezért név szerint keressük vissza (azonos névből az elsőt).
        let mut nevek: HashMap<String, Vec<usize>> = HashMap::new();
        for (ix, t) in &terkep {
            nevek.entry(t.nev.clone()).or_default().push(*ix);
        }
        nevek.values_mut().for_each(|v| v.sort_by(|a, b| b.cmp(a)));
        let mut hatra = terkep.len();
        let mut megse = false;
        let r = z.for_each_entries(|e, be| {
            if hatra == 0 {
                return Ok(false);
            }
            if self.h.megse.load(Relaxed) {
                megse = true;
                return Err(Error::Other("megse".into()));
            }
            if e.is_directory || e.is_anti_item {
                return Ok(true);
            }
            let Some(ix) = biztonsagos(&e.name).and_then(|n| nevek.get_mut(&n)?.pop()) else { return Ok(true) };
            hatra -= 1;
            match self.hetz_egy(terkep[&ix], elo, cel, zona, be) {
                Ok(()) => Ok(true),
                Err(Megse) => {
                    megse = true;
                    Err(Error::Other("megse".into()))
                }
            }
        });
        if megse {
            return Err(Megse);
        }
        if let Err(e) = r {
            self.hiba(p, format!("{}; a kibontás félbeszakadt, {hatra} fájl kimaradt", hiba(e).szoveg()));
        }
        Ok(())
    }

    fn hetz_egy(&mut self, t: &Tetel, elo: &str, cel: &Path, zona: Option<&[u8]>, mut be: &mut dyn Read) -> Result<(), Megse> {
        let d = cel.join(t.nev.strip_prefix(elo).unwrap_or(&t.nev).replace('/', "\\"));
        self.most(&d);
        let szulo = d.parent().unwrap_or(cel);
        if let Err(h) = fs::create_dir_all(win::hosszu(szulo)) {
            self.io_hiba(szulo, &h)?;
            return Ok(());
        }
        let kezdet = self.h.bajt.load(Relaxed);
        if let Dontes::Ir { cel: d, felulir } = self.dont(&d, t.meret, t.ido)? {
            let tmp = self.ideiglenes(&d);
            let r = File::create_new(win::hosszu(&tmp)).map_err(Hiba::Io).and_then(|mut ki| {
                self.atir(&mut be, &mut ki, Some(t.meret))?;
                if let Some(z) = zona {
                    let _ = fs::write(adatfolyam(&tmp), z);
                }
                if let Some(i) = t.ido {
                    let _ = ki.set_modified(i);
                }
                Ok(())
            });
            match r {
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
                        h => self.hiba(&d, h.szoveg()),
                    }
                }
            }
        }
        self.h.bajt.store(kezdet + t.meret, Relaxed);
        self.h.db.fetch_add(1, Relaxed);
        Ok(())
    }
}
