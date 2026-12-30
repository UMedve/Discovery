//! A fájlműveletek próbái; mindegyik a saját, eldobható mappájában dolgozik.

use crate::fajl::{self, Elem, Rend};
use crate::hetz::{Ero, Forma, Tomorites};
use crate::muvelet::*;
use crate::{win, zipek};
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering::Relaxed};

pub struct Mappa(pub PathBuf);
static N: AtomicU32 = AtomicU32::new(0);

impl Mappa {
    pub fn uj() -> Self {
        let p = std::env::temp_dir().join(format!("discovery_proba_{}_{}", std::process::id(), N.fetch_add(1, Relaxed)));
        fs::create_dir(&p).unwrap();
        Mappa(p)
    }
    pub fn ir(&self, n: &str, t: &str) -> PathBuf {
        let p = self.0.join(n);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(&p, t).unwrap();
        p
    }
    pub fn olvas(&self, n: &str) -> String {
        fs::read_to_string(self.0.join(n)).unwrap()
    }
    pub fn van(&self, n: &str) -> bool {
        letezik(&self.0.join(n))
    }
}
impl Drop for Mappa {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn munka(v: Valasz) -> Munka {
    Munka::uj(Default::default(), Box::new(move |_| v))
}
fn tilos() -> Munka {
    Munka::uj(Default::default(), Box::new(|u| panic!("nem kellett volna kérdezni: {u:?}")))
}
fn masol(m: &mut Munka, s: &Path, d: &Path, mozgat: bool) {
    m.futtat(&Feladat::Masol { parok: vec![(s.into(), d.into())], mozgat, masolva: false });
}
fn nincs_maradek(p: &Path) {
    for e in fs::read_dir(p).unwrap().flatten() {
        assert!(!e.file_name().to_string_lossy().starts_with("~discovery"), "ideiglenes fájl maradt: {e:?}");
        if e.file_type().unwrap().is_dir() {
            nincs_maradek(&e.path());
        }
    }
}

#[test]
fn mappa_masolasa_idovel() {
    let m = Mappa::uj();
    m.ir("a/x.txt", "egy");
    m.ir("a/b/árvíztűrő.txt", "kettő");
    fs::create_dir(m.0.join("a/üres")).unwrap();
    let mut k = tilos();
    masol(&mut k, &m.0.join("a"), &m.0.join("c"), false);
    assert!(k.hibak.is_empty(), "{:?}", k.hibak);
    assert_eq!(k.kesz, 2);
    assert_eq!(m.olvas("c/b/árvíztűrő.txt"), "kettő");
    assert!(m.van("c/üres") && m.van("a/x.txt"));
    let i = |n: &str| fs::metadata(m.0.join(n)).unwrap().modified().unwrap();
    assert_eq!(i("a/x.txt"), i("c/x.txt"));
    nincs_maradek(&m.0);
}

#[test]
fn utkozes_valaszai() {
    for (v, var, uj) in [
        (Valasz::Felulir, "új", false),
        (Valasz::Kihagy, "régi", false),
        (Valasz::Megse, "régi", false),
        (Valasz::MindkettoMind, "régi", true),
    ] {
        for mozgat in [false, true] {
            for mindig in [false, true] {
                let m = Mappa::uj();
                let s = m.ir("s/x.txt", "új");
                let d = m.ir("d/x.txt", "régi");
                let mut k = munka(v);
                k.mindig_masol = mindig;
                masol(&mut k, &s, &d, mozgat);
                assert_eq!(m.olvas("d/x.txt"), var, "{v:?} {mozgat}");
                assert_eq!(m.van("d/x (2).txt"), uj);
                let elment = mozgat && !matches!(v, Valasz::Kihagy | Valasz::Megse);
                assert_eq!(m.van("s/x.txt"), !elment, "{v:?} {mozgat}");
                assert_eq!(k.megszakitva, v == Valasz::Megse);
                nincs_maradek(&m.0);
            }
        }
    }
}

#[test]
fn csak_az_ujabb() {
    let m = Mappa::uj();
    let regi = std::time::SystemTime::now() - std::time::Duration::from_secs(9999);
    let s1 = m.ir("s/a.txt", "forrás a");
    let s2 = m.ir("s/b.txt", "forrás b");
    let d1 = m.ir("d/a.txt", "cél a");
    let d2 = m.ir("d/b.txt", "cél b");
    for p in [&s1, &d2] {
        fs::OpenOptions::new().write(true).open(p).unwrap().set_modified(regi).unwrap();
    }
    let mut k = munka(Valasz::UjabbMind);
    k.futtat(&Feladat::Masol { parok: vec![(s1, d1), (s2, d2)], mozgat: false, masolva: false });
    assert_eq!(m.olvas("d/a.txt"), "cél a");
    assert_eq!(m.olvas("d/b.txt"), "forrás b");
    assert_eq!(k.kihagyva, 1);
}

#[test]
fn athelyezes_osszefesules() {
    for mindig in [false, true] {
        let m = Mappa::uj();
        m.ir("s/a/egy.txt", "1");
        m.ir("s/a/ketto.txt", "új 2");
        m.ir("d/a/ketto.txt", "régi 2");
        m.ir("d/a/harom.txt", "3");
        let mut k = munka(Valasz::Kihagy);
        k.mindig_masol = mindig;
        masol(&mut k, &m.0.join("s/a"), &m.0.join("d/a"), true);
        // A kihagyott fájl és a mappája a forrásban marad.
        assert_eq!(m.olvas("s/a/ketto.txt"), "új 2");
        assert!(!m.van("s/a/egy.txt"));
        assert_eq!((m.olvas("d/a/egy.txt"), m.olvas("d/a/ketto.txt"), m.olvas("d/a/harom.txt")), ("1".into(), "régi 2".into(), "3".into()));
    }
}

#[test]
fn onmagaba_soha() {
    let m = Mappa::uj();
    m.ir("a/x.txt", "x");
    for mozgat in [false, true] {
        let mut k = tilos();
        masol(&mut k, &m.0.join("a"), &m.0.join("a/b/a"), mozgat);
        assert_eq!(k.hibak.len(), 1, "{:?}", k.hibak);
        let mut k = tilos();
        masol(&mut k, &m.0.join("a/x.txt"), &m.0.join("A/X.TXT"), false);
        assert_eq!(k.hibak.len(), 1);
        let mut k = tilos();
        masol(&mut k, &m.0.join("a"), &m.0.join("a"), mozgat);
        assert_eq!(k.hibak.len(), 1);
        assert_eq!(m.olvas("a/x.txt"), "x");
    }
    // Kis- és nagybetű átírása.
    let mut k = tilos();
    masol(&mut k, &m.0.join("a/x.txt"), &m.0.join("a/X.txt"), true);
    assert!(k.hibak.is_empty(), "{:?}", k.hibak);
    assert_eq!(fs::read_dir(m.0.join("a")).unwrap().filter_map(|e| e.ok()).filter(|e| e.file_name() == "X.txt").count(), 1);
}

#[test]
fn hivatkozas_moge_nem_megy() {
    let m = Mappa::uj();
    m.ir("kint/fontos.txt", "fontos");
    m.ir("a/x.txt", "x");
    let j = m.0.join("a\\link");
    let s = std::process::Command::new("cmd").args(["/c", "mklink", "/J"]).arg(&j).arg(m.0.join("kint")).output().unwrap();
    assert!(s.status.success());
    let mut k = tilos();
    k.mindig_masol = true;
    masol(&mut k, &m.0.join("a"), &m.0.join("b"), true);
    assert_eq!(k.hibak.len(), 2);
    assert_eq!(m.olvas("kint/fontos.txt"), "fontos");
    assert!(!m.van("b/link") && m.van("a/link") && m.van("b/x.txt") && m.van("a/x.txt"));
    fs::remove_dir(&j).unwrap();
}

#[test]
fn foglalt_es_irasvedett() {
    use std::os::windows::fs::OpenOptionsExt;
    let m = Mappa::uj();
    let s = m.ir("s/x.txt", "új");
    let d = m.ir("d/x.txt", "régi");
    let zar = fs::OpenOptions::new().read(true).share_mode(1).open(&d).unwrap();
    let mut k = munka(Valasz::Felulir);
    masol(&mut k, &s, &d, false);
    assert_eq!(k.hibak.len(), 1);
    drop(zar);
    assert_eq!(m.olvas("d/x.txt"), "régi");
    // Zárolt forrás áthelyezése: marad, ahol volt.
    let zar = fs::OpenOptions::new().read(true).share_mode(1).open(&s).unwrap();
    let mut k = tilos();
    k.mindig_masol = true;
    masol(&mut k, &s, &m.0.join("d/y.txt"), true);
    assert_eq!(k.hibak.len(), 1, "{:?}", k.hibak);
    drop(zar);
    assert_eq!(m.olvas("s/x.txt"), "új");
    nincs_maradek(&m.0);
    // Írásvédett fájl másik kötetre.
    let mut j = fs::metadata(&s).unwrap().permissions();
    j.set_readonly(true);
    fs::set_permissions(&s, j).unwrap();
    let mut k = tilos();
    k.mindig_masol = true;
    masol(&mut k, &s, &m.0.join("d/z.txt"), true);
    assert!(k.hibak.is_empty(), "{:?}", k.hibak);
    assert!(!m.van("s/x.txt") && m.van("d/z.txt"));
    eldob(&m.0.join("d/z.txt"));
}

#[test]
fn megszakitas_kozben() {
    let m = Mappa::uj();
    let s = m.0.join("nagy.bin");
    fs::File::create(&s).unwrap().set_len(300 << 20).unwrap();
    let d = m.ir("d/nagy.bin", "régi");
    let mut k = munka(Valasz::Felulir);
    k.mindig_masol = true;
    let h = k.h.clone();
    let t = std::thread::spawn(move || {
        while h.bajt.load(Relaxed) == 0 {
            std::thread::yield_now();
        }
        h.megse.store(true, Relaxed);
    });
    masol(&mut k, &s, &d, true);
    t.join().unwrap();
    assert!(k.megszakitva);
    assert_eq!(m.olvas("d/nagy.bin"), "régi");
    assert!(s.exists());
    nincs_maradek(&m.0);
}

#[test]
fn hosszu_ut_es_pontos_nev() {
    let m = Mappa::uj();
    let mut p = m.0.join("s");
    for _ in 0..8 {
        p = p.join("nagyon_hosszu_mappanev_a_probahoz_0123456789");
    }
    fs::create_dir_all(win::hosszu(&p)).unwrap();
    fs::write(win::hosszu(&p.join("vege.txt")), "vége").unwrap();
    // „x.txt.” és „x.txt” két külön fájl.
    fs::write(win::hosszu(&m.0.join("s/x.txt.")), "pontos").unwrap();
    fs::write(m.0.join("s/x.txt"), "sima").unwrap();
    let mut k = tilos();
    k.mindig_masol = true;
    masol(&mut k, &m.0.join("s"), &m.0.join("d"), true);
    assert!(k.hibak.is_empty(), "{:?}", k.hibak);
    assert_eq!(fs::read_to_string(win::hosszu(&m.0.join("d/x.txt."))).unwrap(), "pontos");
    assert_eq!(m.olvas("d/x.txt"), "sima");
    assert!(!m.van("s"));
    fs::remove_dir_all(win::hosszu(&m.0.join("d"))).unwrap();
}

#[test]
fn celok_ertelmezese() {
    let m = Mappa::uj();
    let f = m.ir("s/x.txt", "");
    let g = m.ir("s/y.txt", "");
    fs::create_dir(m.0.join("d")).unwrap();
    let a = m.0.join("s");
    let d = m.0.join("d");
    let egy = |s: &str| celok(&[f.clone()], s, &a).map(|v| v[0].1.clone());
    let ds = d.display().to_string();
    assert_eq!(egy(&ds).unwrap(), d.join("x.txt"));
    assert_eq!(egy(&format!("{ds}\\x.txt")).unwrap(), d.join("x.txt"));
    assert_eq!(egy(&format!("{ds}\\uj.txt")).unwrap(), d.join("uj.txt"));
    assert_eq!(egy(&format!("{ds}\\uj\\")).unwrap(), d.join("uj").join("x.txt"));
    assert_eq!(egy("masik.txt").unwrap(), a.join("masik.txt"));
    for rossz in ["", "\\x", "C:x", "a?b", "..\\x", "nul.txt", "x."] {
        assert!(egy(rossz).is_err(), "{rossz}");
    }
    let t = celok(&[f.clone(), g], &format!("{ds}\\uj"), &a).unwrap();
    assert_eq!(t[1].1, d.join("uj").join("y.txt"));
}

#[test]
fn zip_oda_vissza() {
    let m = Mappa::uj();
    m.ir("a/őszi terv.txt", "tartalom");
    m.ir("a/b/c.txt", &"ismétlés ".repeat(5000));
    fs::create_dir(m.0.join("a/üres")).unwrap();
    let z = m.0.join("ki.zip");
    let mut k = tilos();
    k.futtat(&Feladat::Becsomagol { utak: vec![m.0.join("a")], zip: z.clone(), mod_: Tomorites { forma: Forma::Zip, ero: Ero::Normal }, mozgat: false });
    assert!(k.hibak.is_empty(), "{:?}", k.hibak);
    let t = zipek::tartalom(&z).unwrap();
    assert_eq!(zipek::lista(&t, "").len(), 1);
    let b = zipek::lista(&t, "a");
    assert_eq!(b.iter().map(|e| (e.nev.as_str(), e.mappa)).collect::<Vec<_>>(), [("b", true), ("üres", true), ("őszi terv.txt", false)]);
    fs::write(format!("{}:Zone.Identifier", z.display()), "[ZoneTransfer]\r\nZoneId=3\r\n").unwrap();
    let mut k = tilos();
    k.futtat(&Feladat::Kicsomagol { zip: z.clone(), nevek: vec!["a/b".into(), "a/őszi terv.txt".into()], alap: "a".into(), cel: m.0.join("ki") });
    assert!(k.hibak.is_empty(), "{:?}", k.hibak);
    assert_eq!(m.olvas("ki/őszi terv.txt"), "tartalom");
    assert_eq!(m.olvas("ki/b/c.txt"), m.olvas("a/b/c.txt"));
    assert!(!m.van("ki/üres"));
    assert!(m.olvas("ki/b/c.txt:Zone.Identifier").contains("ZoneId=3"));
    let i = |n: &str| fs::metadata(m.0.join(n)).unwrap().modified().unwrap();
    let kul = i("ki/b/c.txt").max(i("a/b/c.txt")).duration_since(i("ki/b/c.txt").min(i("a/b/c.txt"))).unwrap();
    assert!(kul.as_secs() <= 2, "{kul:?}");
    // Meglévő: kérdez.
    m.ir("ki/őszi terv.txt", "saját");
    let mut k = munka(Valasz::KihagyMind);
    k.futtat(&Feladat::Kicsomagol { zip: z, nevek: vec!["a".into()], alap: "a".into(), cel: m.0.join("ki") });
    assert_eq!((k.kihagyva, m.olvas("ki/őszi terv.txt")), (2, "saját".into()));
    nincs_maradek(&m.0);
}

#[test]
fn veszelyes_es_serult_zip() {
    let m = Mappa::uj();
    let z = m.0.join("t/rossz.zip");
    fs::create_dir(m.0.join("t")).unwrap();
    let mut w = zip::ZipWriter::new(fs::File::create(&z).unwrap());
    let o = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
    for n in ["../kint.txt", "C:/kint2.txt", "jo.txt", "a/../../kint3.txt", "nul"] {
        w.start_file(n, o).unwrap();
        w.write_all(b"TARTALOM").unwrap();
    }
    w.finish().unwrap();
    let t = zipek::tartalom(&z).unwrap();
    let ki = |m: &Mappa, z: &Path| {
        let mut k = tilos();
        k.futtat(&Feladat::Kicsomagol { zip: z.into(), nevek: vec![String::new()], alap: String::new(), cel: m.0.join("t/ki") });
        k
    };
    assert!(t.tetelek.iter().all(|e| e.nev == "jo.txt"), "{t:?}");
    let k = ki(&m, &z);
    assert_eq!(k.hibak.len(), 1);
    assert_eq!(m.olvas("t/ki/jo.txt"), "TARTALOM");
    assert!(!m.van("kint.txt") && !m.van("t/kint.txt") && !m.van("kint3.txt"));
    // Elrontott bájt: az ellenőrzőösszeg nem egyezik, a fájl nem jön létre.
    fs::remove_file(m.0.join("t/ki/jo.txt")).unwrap();
    let mut b = fs::read(&z).unwrap();
    for i in 0..b.len() - 8 {
        if &b[i..i + 8] == b"TARTALOM" {
            b[i] = b'X';
        }
    }
    fs::write(&z, b).unwrap();
    let k = ki(&m, &z);
    assert!(k.hibak.iter().any(|h| h.contains("sérült")), "{:?}", k.hibak);
    assert!(!m.van("t/ki/jo.txt"));
    fs::write(&z, "nem zip").unwrap();
    assert!(zipek::tartalom(&z).is_err());
    nincs_maradek(&m.0);
}

#[test]
fn rendezes_es_kiiras() {
    let e = |n: &str, mappa: bool, meret: u64| Elem { nev: n.into(), mappa, meret, ..Default::default() };
    let mut v = vec![e("G-10.pdf", false, 1), e("G-2.pdf", false, 5), e("..", true, 0), e("Zöld", true, 0), e("ács", true, 0), e("Árva.txt", false, 3)];
    let nevek = |v: &[Elem]| v.iter().map(|e| e.nev.clone()).collect::<Vec<_>>();
    fajl::rendez(&mut v, Rend::Nev, false, true);
    assert_eq!(nevek(&v), ["..", "ács", "Zöld", "Árva.txt", "G-2.pdf", "G-10.pdf"]);
    fajl::rendez(&mut v, Rend::Meret, true, true);
    assert_eq!(nevek(&v), ["..", "ács", "Zöld", "G-2.pdf", "Árva.txt", "G-10.pdf"]);
    assert_eq!(fajl::szam(1234567), "1\u{a0}234\u{a0}567");
    assert_eq!((fajl::meret(999), fajl::meret(1536), fajl::meret(5 << 30)), ("999 B".into(), "1,5 KB".into(), "5,0 GB".into()));
    assert_eq!((e(".gitignore", false, 0).kit(), e("a.b.zip", false, 0).kit(), e("m.x", true, 0).kit()), ("", "zip", ""));
}

/// Valódi másik kötetre és vissza; kézzel indítandó: DISCOVERY_MASIK=D:\
/// A próbamappát maga a program hozza vissza, így a másik köteten nem marad semmi.
#[test]
#[ignore]
fn valodi_masik_kotet() {
    let ki = PathBuf::from(std::env::var("DISCOVERY_MASIK").unwrap()).join(format!("discovery_proba_{}", std::process::id()));
    assert!(!letezik(&ki));
    let m = Mappa::uj();
    m.ir("a/b/x.txt", "tartalom");
    fs::write(m.0.join("a/nagy.bin"), (0..20_000_000u32).map(|i| (i * 7) as u8).collect::<Vec<_>>()).unwrap();
    let eredeti = fs::read(m.0.join("a/nagy.bin")).unwrap();
    assert_eq!(win::atnevez(&m.0.join("a"), &ki, false).unwrap_err().raw_os_error(), Some(win::MASIK_KOTET));
    let mut k = tilos();
    masol(&mut k, &m.0.join("a"), &ki, true);
    let jo = k.hibak.is_empty() && !m.van("a") && fs::read(ki.join("nagy.bin")).unwrap() == eredeti;
    let mut v = tilos();
    masol(&mut v, &ki, &m.0.join("vissza"), true);
    assert!(jo, "{:?}", k.hibak);
    assert!(v.hibak.is_empty() && !letezik(&ki) && m.olvas("vissza/b/x.txt") == "tartalom", "{:?}", v.hibak);
}

/// Lomtár; kézzel indítandó, mert a fájl a Lomtárban marad.
#[test]
#[ignore]
fn lomtar() {
    let m = Mappa::uj();
    let f = m.ir("discovery_lomtar_proba.txt", "x");
    let mut k = tilos();
    k.futtat(&Feladat::Torol { utak: vec![f.clone()], ablak: 0, vegleg: false });
    assert!(k.hibak.is_empty(), "{:?}", k.hibak);
    assert!(!f.exists());
}
fn hetz(forma: Forma, ero: Ero) -> Tomorites {
    Tomorites { forma, ero }
}

#[test]
fn hetz_oda_vissza() {
    for ero in [Ero::Gyors, Ero::Normal, Ero::Legerosebb] {
        let m = Mappa::uj();
        m.ir("a/őszi terv.txt", "tartalom");
        m.ir("a/nulla.txt", "");
        m.ir("a/b/c.txt", &"ismétlés ".repeat(50000));
        fs::copy(std::env::current_exe().unwrap(), m.0.join("a/program.exe")).unwrap();
        fs::create_dir(m.0.join("a/üres")).unwrap();
        let z = m.0.join("ki.7z");
        let mut k = tilos();
        k.futtat(&Feladat::Becsomagol { utak: vec![m.0.join("a")], zip: z.clone(), mod_: hetz(Forma::Hetz, ero), mozgat: false });
        assert!(k.hibak.is_empty(), "{:?}", k.hibak);
        assert_eq!(k.h.bajt.load(Relaxed), k.h.ossz_bajt.load(Relaxed));
        let t = zipek::tartalom(&z).unwrap();
        assert_eq!(zipek::lista(&t, "a").len(), 5);
        // Egyetlen fájl
        let mut k = tilos();
        k.futtat(&Feladat::Kicsomagol { zip: z.clone(), nevek: vec!["a/őszi terv.txt".into()], alap: "a".into(), cel: m.0.join("egy") });
        assert!(k.hibak.is_empty() && m.olvas("egy/őszi terv.txt") == "tartalom" && !m.van("egy/nulla.txt"), "{:?}", k.hibak);
        // Minden
        let mut k = tilos();
        k.futtat(&Feladat::Kicsomagol { zip: z.clone(), nevek: vec![String::new()], alap: String::new(), cel: m.0.join("ki") });
        assert!(k.hibak.is_empty(), "{:?}", k.hibak);
        assert_eq!(k.kesz, 4);
        for f in ["őszi terv.txt", "nulla.txt", "b/c.txt", "program.exe"] {
            assert!(fs::read(m.0.join("ki/a").join(f)).unwrap() == fs::read(m.0.join("a").join(f)).unwrap(), "{f}");
        }
        assert!(m.van("ki/a/üres"));
        let i = |n: &str| fs::metadata(m.0.join(n)).unwrap().modified().unwrap();
        assert_eq!(i("ki/a/b/c.txt"), i("a/b/c.txt"));
        nincs_maradek(&m.0);
        // Sérült csomag: hibát jelez, félkész fájl nem marad.
        let mut b = fs::read(&z).unwrap();
        let k = b.len() / 2;
        b[k] ^= 0xff;
        fs::write(&z, b).unwrap();
        let mut k = tilos();
        k.futtat(&Feladat::Kicsomagol { zip: z, nevek: vec![String::new()], alap: String::new(), cel: m.0.join("ki2") });
        assert!(!k.hibak.is_empty());
        nincs_maradek(&m.0);
    }
}

#[test]
fn onkicsomagolo() {
    let m = Mappa::uj();
    m.ir("a/őszi terv.txt", "tartalom");
    m.ir("a/b/c.txt", &"ismétlés ".repeat(5000));
    fs::create_dir(m.0.join("a/üres")).unwrap();
    let z = m.0.join("csomag.exe");
    let mut k = tilos();
    k.futtat(&Feladat::Becsomagol { utak: vec![m.0.join("a")], zip: z.clone(), mod_: hetz(Forma::Exe, Ero::Normal), mozgat: false });
    assert!(k.hibak.is_empty(), "{:?}", k.hibak);
    // Csomagként is megnyitható.
    assert_eq!(zipek::lista(&zipek::tartalom(&z).unwrap(), "a").len(), 3);
    m.ir("ki/a/őszi terv.txt", "saját");
    let s = std::process::Command::new(&z).arg("/ki").arg(m.0.join("ki")).status().unwrap();
    assert!(s.success());
    assert_eq!(m.olvas("ki/a/őszi terv.txt"), "saját", "kérdés nélkül nem írhat felül");
    assert_eq!(m.olvas("ki/a/b/c.txt"), m.olvas("a/b/c.txt"));
    assert!(m.van("ki/a/üres"));
    // Csonka csomag: hibakód.
    let b = fs::read(&z).unwrap();
    fs::write(&z, &b[..b.len() - 40]).unwrap();
    assert!(!std::process::Command::new(&z).arg("/ki").arg(m.0.join("ki3")).status().unwrap().success());
    // Közönséges program nem csomag.
    assert!(zipek::tartalom(&std::env::current_exe().unwrap()).is_err());
}

#[test]
fn hetz_megszakitas() {
    let m = Mappa::uj();
    let s = m.0.join("nagy.bin");
    let mut x = 1u64;
    let b: Vec<u8> = (0..60_000_000u32).map(|_| { x = x.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407); (x >> 60) as u8 }).collect();
    fs::write(&s, b).unwrap();
    let mut k = tilos();
    let h = k.h.clone();
    let t = std::thread::spawn(move || {
        while h.bajt.load(Relaxed) == 0 {
            std::thread::yield_now();
        }
        h.megse.store(true, Relaxed);
    });
    let i = std::time::Instant::now();
    k.futtat(&Feladat::Becsomagol { utak: vec![s], zip: m.0.join("x.7z"), mod_: hetz(Forma::Hetz, Ero::Normal), mozgat: false });
    t.join().unwrap();
    assert!(k.megszakitva && !m.van("x.7z") && i.elapsed().as_secs() < 8, "{:?} {:?}", k.hibak, i.elapsed());
    nincs_maradek(&m.0);
}

/// Mérés: DISCOVERY_MERES=<mappa>; mindhárom forma és fokozat mérete, ideje.
#[test]
#[ignore]
fn meres() {
    let s = PathBuf::from(std::env::var("DISCOVERY_MERES").unwrap());
    let m = Mappa::uj();
    let (o, db) = mappameret(&s, &Default::default());
    println!("{}: {} MB, {db} fájl", s.display(), o >> 20);
    for forma in [Forma::Zip, Forma::Hetz] {
        for ero in [Ero::Gyors, Ero::Normal, Ero::Legerosebb] {
            let z = m.0.join(format!("x.{}", forma.kit()));
            let mut k = munka(Valasz::Felulir);
            let i = std::time::Instant::now();
            k.futtat(&Feladat::Becsomagol { utak: vec![s.clone()], zip: z.clone(), mod_: hetz(forma, ero), mozgat: false });
            let be = i.elapsed().as_secs_f32();
            let n = fs::metadata(&z).unwrap().len();
            let i = std::time::Instant::now();
            let mut v = munka(Valasz::Felulir);
            v.futtat(&Feladat::Kicsomagol { zip: z, nevek: vec![String::new()], alap: String::new(), cel: m.0.join("ki") });
            println!("{forma:?} {ero:?}: {:.1} MB ({:.0} %), be {be:.1} s, ki {:.1} s, hibák {} {}", n as f32 / 1048576.0, n as f32 * 100.0 / o as f32, i.elapsed().as_secs_f32(), k.hibak.len(), v.hibak.len());
        }
    }
}

/// Csomagok kézi ellenőrzéshez: DISCOVERY_BE=<mappa>, DISCOVERY_KI=<mappa>.
#[test]
#[ignore]
fn csomagot_keszit() {
    let v = |n: &str| PathBuf::from(std::env::var(n).unwrap());
    for forma in [Forma::Hetz, Forma::Exe] {
        let mut k = tilos();
        k.futtat(&Feladat::Becsomagol { utak: vec![v("DISCOVERY_BE")], zip: v("DISCOVERY_KI").join(format!("csomag.{}", forma.kit())), mod_: hetz(forma, Ero::Normal), mozgat: false });
        assert!(k.hibak.is_empty(), "{:?}", k.hibak);
    }
}

fn csomagol(k: &mut Munka, utak: Vec<PathBuf>, zip: &Path, forma: Forma) {
    k.futtat(&Feladat::Becsomagol { utak, zip: zip.into(), mod_: hetz(forma, Ero::Gyors), mozgat: true });
}
fn irasvedett(p: &Path) {
    let mut j = fs::metadata(p).unwrap().permissions();
    j.set_readonly(true);
    fs::set_permissions(p, j).unwrap();
}
fn forras() -> Mappa {
    let m = Mappa::uj();
    m.ir("a/őszi terv.txt", "tartalom");
    m.ir("a/nulla.txt", "");
    m.ir("a/b/c.txt", &"ismétlés ".repeat(5000));
    m.ir("a/b/x.dll", &"kód".repeat(3000));
    fs::create_dir(m.0.join("a/üres")).unwrap();
    m.ir("egy.txt", "egy");
    fs::create_dir(m.0.join("ki")).unwrap();
    m
}

#[test]
fn tomoritve_athelyezes() {
    for forma in [Forma::Zip, Forma::Hetz, Forma::Exe] {
        let m = forras();
        irasvedett(&m.0.join("a/b/c.txt"));
        irasvedett(&m.0.join("a/b"));
        let z = m.0.join(format!("ki/x.{}", forma.kit()));
        let mut k = tilos();
        csomagol(&mut k, vec![m.0.join("a"), m.0.join("egy.txt")], &z, forma);
        assert!(k.hibak.is_empty() && !k.megszakitva, "{forma:?} {:?}", k.hibak);
        assert!(!m.van("a") && !m.van("egy.txt") && m.van(&format!("ki/x.{}", forma.kit())));
        assert_eq!(k.h.bajt.load(Relaxed), k.h.ossz_bajt.load(Relaxed), "{forma:?}");
        let mut k = tilos();
        k.futtat(&Feladat::Kicsomagol { zip: z, nevek: vec![String::new()], alap: String::new(), cel: m.0.join("v") });
        assert_eq!((m.olvas("v/a/b/c.txt"), m.olvas("v/egy.txt"), m.olvas("v/a/nulla.txt")), ("ismétlés ".repeat(5000), "egy".into(), String::new()));
        assert!(m.van("v/a/üres"));
        nincs_maradek(&m.0);
    }
}

/// Ha az összehasonlítás bármi eltérést talál, minden eredeti marad, a régi csomag is.
#[test]
fn tomoritve_athelyezes_elteres() {
    for forma in [Forma::Zip, Forma::Hetz, Forma::Exe] {
        for eset in 0..6 {
            let m = forras();
            let z = m.0.join(format!("ki/x.{}", forma.kit()));
            fs::write(&z, "régi csomag").unwrap();
            let mut k = munka(Valasz::Felulir);
            let gy = m.0.clone();
            let megse = k.h.megse.clone();
            k.kozben = Some(Box::new(move |t| match eset {
                0 | 1 => {
                    // Egy bájt elromlik a csomagban: az adatok közt vagy a végén.
                    let mut b = fs::read(t).unwrap();
                    let eleje = if forma == Forma::Exe { b.windows(6).rposition(|w| w == b"7z\xbc\xaf\x27\x1c").unwrap() } else { 0 };
                    let adat = if forma == Forma::Zip { b.windows(9).position(|w| w == b"a/b/c.txt").unwrap() + 15 } else { eleje + 60 };
                    let i = if eset == 0 { adat } else { b.len() - 12 };
                    b[i] ^= 0xff;
                    fs::write(t, b).unwrap();
                }
                2 => {
                    let b = fs::read(t).unwrap();
                    fs::write(t, &b[..b.len() / 2]).unwrap();
                }
                // Azonos méretű, de más tartalom az eredetiben.
                3 => fs::write(gy.join("a/őszi terv.txt"), "tartalmA").unwrap(),
                4 => fs::remove_file(gy.join("a/b/c.txt")).unwrap(),
                _ => megse.store(true, Relaxed),
            }));
            csomagol(&mut k, vec![m.0.join("a"), m.0.join("egy.txt")], &z, forma);
            assert_eq!(k.megszakitva, eset == 5, "{forma:?} {eset}");
            assert!(eset == 5 || k.hibak.len() == 1, "{forma:?} {eset}: {:?}", k.hibak);
            assert!(m.van("a/őszi terv.txt") && m.van("a/nulla.txt") && m.van("a/b/x.dll") && m.van("egy.txt") && m.van("a/üres"), "{forma:?} {eset}");
            assert!(eset == 4 || m.van("a/b/c.txt"));
            assert_eq!(fs::read_to_string(&z).unwrap(), "régi csomag", "{forma:?} {eset}");
            nincs_maradek(&m.0);
        }
    }
}

#[test]
fn tomoritve_athelyezes_hatarok() {
    // Közben odakerült fájl megmarad, a mappájával együtt.
    let m = forras();
    let gy = m.0.clone();
    let mut k = tilos();
    k.kozben = Some(Box::new(move |_| fs::write(gy.join("a/b/új.txt"), "új").unwrap()));
    csomagol(&mut k, vec![m.0.join("a")], &m.0.join("ki/x.7z"), Forma::Hetz);
    assert_eq!(m.olvas("a/b/új.txt"), "új");
    assert!(!m.van("a/b/c.txt") && !m.van("a/üres") && k.hibak.len() == 2, "{:?}", k.hibak);
    // Olvashatatlan fájl: a csomag elkészül a többiből, de semmi nem törlődik.
    use std::os::windows::fs::OpenOptionsExt;
    for forma in [Forma::Zip, Forma::Hetz] {
        let m = forras();
        let zar = fs::OpenOptions::new().read(true).share_mode(0).open(m.0.join("a/b/c.txt")).unwrap();
        let mut k = tilos();
        csomagol(&mut k, vec![m.0.join("a")], &m.0.join("ki/x.zip"), forma);
        drop(zar);
        assert!(m.van("ki/x.zip") && m.van("a/b/c.txt") && m.van("a/őszi terv.txt") && m.van("a/üres"));
        assert!(k.hibak.last().unwrap().contains("helyükön maradtak"), "{:?}", k.hibak);
    }
    // A csomag nem kerülhet az áthelyezett mappába, és nem írhatja felül az áthelyezettet.
    let m = forras();
    for (u, z) in [("a", "a/b/x.zip"), ("egy.txt", "egy.txt")] {
        let mut k = tilos();
        csomagol(&mut k, vec![m.0.join(u)], &m.0.join(z), Forma::Zip);
        assert!(k.hibak.len() == 1 && m.olvas("egy.txt") == "egy" && !m.van("a/b/x.zip") && m.van("a/b/c.txt"));
    }
}

/// Az F6 másik kötetre: rontott másolat után az eredeti és a felülírandó régi is marad.
#[test]
fn athelyezes_osszehasonlitas() {
    for rossz in [true, false] {
        let m = forras();
        m.ir("ki/egy.txt", "régi");
        irasvedett(&m.0.join("a/b"));
        let mut k = munka(Valasz::Felulir);
        k.mindig_masol = true;
        if rossz {
            k.kozben = Some(Box::new(|t| {
                let mut b = fs::read(t).unwrap();
                if let Some(x) = b.last_mut() {
                    *x ^= 1;
                    fs::write(t, b).unwrap();
                }
            }));
        }
        masol(&mut k, &m.0.join("egy.txt"), &m.0.join("ki/egy.txt"), true);
        masol(&mut k, &m.0.join("a"), &m.0.join("ki/a"), true);
        assert_eq!(m.van("egy.txt"), rossz);
        assert_eq!(m.van("a/b/c.txt"), rossz);
        assert_eq!(m.van("a"), rossz, "{:?}", k.hibak);
        assert_eq!(m.olvas("ki/egy.txt"), if rossz { "régi" } else { "egy" });
        assert_eq!(k.hibak.len(), if rossz { 5 } else { 0 }, "{:?}", k.hibak);
        nincs_maradek(&m.0);
    }
}

#[test]
fn vegleges_torles() {
    use std::os::windows::fs::OpenOptionsExt;
    let m = forras();
    m.ir("kint/fontos.txt", "marad");
    // Junction: csak maga a hivatkozás törlődhet.
    let s = std::process::Command::new("cmd").args(["/c", "mklink", "/J"]).arg(m.0.join("a\\b\\link")).arg(m.0.join("kint")).output().unwrap();
    assert!(s.status.success());
    irasvedett(&m.0.join("a/b/c.txt"));
    irasvedett(&m.0.join("a/b"));
    let mut k = tilos();
    let t = |utak: Vec<PathBuf>| Feladat::Torol { utak, ablak: 0, vegleg: true };
    let zar = fs::OpenOptions::new().read(true).share_mode(0).open(m.0.join("a/őszi terv.txt")).unwrap();
    k.futtat(&t(vec![m.0.join("a"), m.0.join("egy.txt")]));
    drop(zar);
    assert_eq!((k.kesz, k.hibak.len()), (1, 1), "{:?}", k.hibak);
    assert!(m.van("a/őszi terv.txt") && !m.van("a/b") && !m.van("a/üres") && !m.van("egy.txt"));
    assert_eq!(m.olvas("kint/fontos.txt"), "marad");
    let mut k = tilos();
    k.futtat(&t(vec![m.0.join("a")]));
    assert!(k.hibak.is_empty() && !m.van("a") && m.van("ki"));
}

/// A sáv a tömörítést mutatja, nem a beolvasást.
#[test]
fn hetz_haladas() {
    let m = Mappa::uj();
    let mut x = 1u64;
    let b: Vec<u8> = (0..60_000_000u32).map(|_| { x = x.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407); (x >> 60) as u8 }).collect();
    fs::write(m.0.join("nagy.bin"), b).unwrap();
    let mut k = tilos();
    let h = k.h.clone();
    let s = m.0.join("nagy.bin");
    let z = m.0.join("x.7z");
    let t = std::thread::spawn(move || k.futtat(&Feladat::Becsomagol { utak: vec![s], zip: z, mod_: hetz(Forma::Hetz, Ero::Gyors), mozgat: false }));
    let mut kozte = 0;
    while !t.is_finished() {
        let (b, o) = (h.bajt.load(Relaxed), h.ossz_bajt.load(Relaxed));
        if h.db.load(Relaxed) == 1 && b > 0 && b < o * 9 / 10 {
            kozte += 1;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    t.join().unwrap();
    assert!(kozte > 5, "beolvasás után is haladnia kell: {kozte}");
    assert_eq!(h.bajt.load(Relaxed), 60_000_000);
}
/// Egyetlen hiba is elég, hogy az F6 semmit ne töröljön.
#[test]
fn athelyezes_mind_vagy_semmi() {
    use std::os::windows::fs::OpenOptionsExt;
    for (mindig, masolva) in [(true, false), (false, true)] {
        let m = forras();
        let zar = fs::OpenOptions::new().read(true).share_mode(0).open(m.0.join("a/b/c.txt")).unwrap();
        let f = Feladat::Masol { parok: ["a", "egy.txt"].map(|n| (m.0.join(n), m.0.join("ki").join(n))).into(), mozgat: true, masolva };
        let mut k = tilos();
        k.mindig_masol = mindig;
        k.futtat(&f);
        drop(zar);
        assert!(m.van("a/b/c.txt") && m.van("a/őszi terv.txt") && m.van("a/üres") && m.van("egy.txt") && m.van("ki/egy.txt"));
        assert!(k.hibak.len() == 2 && k.hibak[1].contains("semmi nem törlődött"), "{:?}", k.hibak);
        // Másodszorra, zár nélkül minden átér, és eltűnik az eredeti helyéről.
        let mut k = munka(Valasz::Felulir);
        k.mindig_masol = mindig;
        k.futtat(&f);
        assert!(k.hibak.is_empty() && !m.van("a") && !m.van("egy.txt") && m.van("ki/a/üres"), "{:?}", k.hibak);
        assert_eq!(k.h.bajt.load(Relaxed), k.h.ossz_bajt.load(Relaxed));
        assert_eq!(m.olvas("ki/a/b/c.txt"), "ismétlés ".repeat(5000));
        nincs_maradek(&m.0);
    }
    // Megszakítás az összehasonlítás alatt: a már kész fájl eredetije is marad.
    let m = forras();
    let mut k = tilos();
    let (megse, mut n) = (k.h.megse.clone(), 0);
    k.kozben = Some(Box::new(move |_| {
        n += 1;
        megse.store(n == 3, Relaxed);
    }));
    k.futtat(&Feladat::Masol { parok: vec![(m.0.join("a"), m.0.join("ki/a"))], mozgat: true, masolva: true });
    assert!(k.megszakitva && ["őszi terv.txt", "nulla.txt", "b/c.txt", "b/x.dll", "üres"].iter().all(|f| m.van(&format!("a/{f}"))));
    nincs_maradek(&m.0);
}
#[test]
fn telepites_reszei() {
    use crate::telepites::{exet_masol, irhato};
    let m = Mappa::uj();
    let en = m.ir("Discovery_telepito.exe", "új változat");
    fs::write(format!("{}:Zone.Identifier", en.display()), "[ZoneTransfer]\r\nZoneId=3\r\n").unwrap();
    let cel = m.0.join("Saját programok\\Discovery");
    exet_masol(&en, &cel).unwrap();
    assert_eq!(fs::read_to_string(cel.join("Discovery.exe")).unwrap(), "új változat");
    assert!(!letezik(&cel.join("Discovery.exe:Zone.Identifier")));
    // Frissítés: a beállítás marad, félretett fájl nem.
    fs::write(cel.join("Discovery.json"), "{}").unwrap();
    fs::write(&en, "még újabb").unwrap();
    exet_masol(&en, &cel).unwrap();
    assert_eq!(fs::read_to_string(cel.join("Discovery.exe")).unwrap(), "még újabb");
    assert_eq!(fs::read_dir(&cel).unwrap().count(), 2);
    assert!(exet_masol(&cel.join("Discovery.exe"), &cel).is_err(), "saját magára nem");
    assert!(irhato(&cel) && !irhato(&m.0.join("nincs")));
    let l = m.0.join("ikon.lnk");
    win::parancsikon(&l, &cel.join("Discovery.exe")).unwrap();
    let v = crate::telepites::valodi;
    assert_eq!(v(&win::parancsikon_celja(&l).unwrap()), v(&cel.join("Discovery.exe")));
    // Belépés megjegyzése a Windowsban.
    let n = format!("Discovery:proba-{}", std::process::id());
    assert!(win::titok_olvas(&n).is_none());
    win::titok_ment(&n, "ékezetes-kulcs-ő").unwrap();
    assert_eq!(win::titok_olvas(&n).unwrap(), "ékezetes-kulcs-ő");
    win::titok_torol(&n);
    assert!(win::titok_olvas(&n).is_none());
}

/// A valódi GitHub egy hibás kulccsal: a titkosított kapcsolat és a hibaüzenet.
#[test]
#[ignore]
fn github_elo() {
    let e = crate::github::Belepes::uj("nem-letezo-kulcs").tarolok().unwrap_err();
    assert!(e.contains("érvénytelen"), "{e}");
}
#[test]
fn felhok_az_intezobol() {
    let m = Mappa::uj();
    let g = format!(r"Software\Discovery_proba_{}", std::process::id());
    let ir = |k: &str, n: Option<&str>, t: &str, s: &str| {
        let mut c = std::process::Command::new("reg");
        c.args(["add", &format!(r"HKCU\{g}\{k}")]);
        match n {
            Some(n) => c.args(["/v", n]),
            None => c.arg("/ve"),
        };
        assert!(c.args(["/t", t, "/d", s, "/f"]).output().unwrap().status.success());
    };
    let a = m.0.join("Rajzok").display().to_string();
    for (id, hely, nev, ut) in [("{1}", "MEGA", "Rajzok", a.as_str()), ("{2}", "x", "Google Drive", r"%SystemDrive%\Drive"), ("{3}", "MEGA", "MEGA", r"C:\M")] {
        ir(&format!(r"hely\{id}"), None, "REG_SZ", hely);
        ir(&format!(r"oszt\{id}"), None, "REG_SZ", nev);
        ir(&format!(r"oszt\{id}\Instance\InitPropertyBag"), Some("TargetFolderPath"), "REG_EXPAND_SZ", ut);
    }
    ir(r"hely\{4}", None, "REG_SZ", "mappa nélküli bejegyzés");
    let v = win::nevter(&format!(r"{g}\hely"), &format!(r"{g}\oszt"));
    let _ = std::process::Command::new("reg").args(["delete", &format!(r"HKCU\{g}"), "/f"]).output();
    let v: Vec<_> = v.iter().map(|(n, u)| (n.as_str(), u.to_str().unwrap())).collect();
    assert_eq!(v, [("MEGA: Rajzok", a.as_str()), ("Google Drive", r"C:\Drive"), ("MEGA", r"C:\M")]);
    assert!(win::nevter(r"Software\Nincs ilyen", "x").is_empty());

    let j = |b, c: &str| win::Meghajto { betu: b, cimke: c.into(), halozati: false, ut: "G:\\".into() };
    assert!(j('G', "Google Drive").szinkron() && !j('G', "Google Drive").felho() && !j('D', "SYSTEM BACKUP").szinkron());
    // Egy mappa csak egyszer szerepelhet, akárhány helyről ismerjük fel.
    let l = win::meghajtok();
    println!("{:?}", l.iter().map(|m| m.nev()).collect::<Vec<_>>());
    let mut u: Vec<_> = l.iter().map(|m| m.ut.to_string_lossy().to_lowercase()).collect();
    u.sort();
    u.dedup();
    assert_eq!(u.len(), l.len());
}
#[test]
fn drive_val_szinkronizalt_mappak() {
    use std::path::PathBuf;
    #[link(name = "winsqlite3", kind = "raw-dylib")]
    unsafe extern "system" {
        fn sqlite3_open(ut: *const u8, db: *mut *mut std::ffi::c_void) -> i32;
        fn sqlite3_exec(db: *mut std::ffi::c_void, sql: *const u8, f: usize, a: usize, h: usize) -> i32;
        fn sqlite3_close(db: *mut std::ffi::c_void) -> i32;
    }
    let m = Mappa::uj();
    let f = m.0.join("őrök.db");
    assert_eq!(win::drive_mappak(&f), Some(vec![]), "nincs Drive");
    let mut d = std::ptr::null_mut();
    unsafe {
        assert_eq!(sqlite3_open(format!("{}\0", f.display()).as_ptr(), &mut d), 0);
        let s = "PRAGMA journal_mode=WAL; CREATE TABLE roots(last_seen_absolute_path TEXT); INSERT INTO roots VALUES('C:\\CAD'),('C:\\Users\\x\\Képek'),('');\0";
        assert_eq!(sqlite3_exec(d, s.as_ptr(), 0, 0, 0), 0);
    }
    // Közben a Drive nyitva tartja.
    let v = win::drive_mappak(&f).unwrap();
    unsafe { sqlite3_close(d) };
    assert_eq!(v, [PathBuf::from(r"C:\CAD"), r"C:\Users\x\Képek".into()]);
    let rossz = m.ir("rossz.db", "ez nem adatbázis, csak egy elég hosszú szöveg");
    assert_eq!(win::drive_mappak(&rossz), None);

    let j = |b, c: &str, u: &str| win::Meghajto { betu: b, cimke: c.into(), halozati: false, ut: u.into() };
    let g = [j('C', "", r"C:\"), j('G', "Google Drive", r"G:\"), j(' ', "MEGA", r"C:\Users\x\MEGA")];
    let k = |u: &[&str]| win::felhoben(&g, &v, &u.iter().map(PathBuf::from).collect::<Vec<_>>());
    let cad = Some(r"Google Drive: C:\CAD".to_string());
    assert_eq!(k(&[r"c:\cad\Prj\a.prj"]), cad);
    assert_eq!(k(&[r"C:\Temp", r"C:\CAD"]), cad, "nem csak az első kijelölt számít");
    assert_eq!(k(&[r"C:\CAD2\a", r"C:\Temp"]), None);
    assert_eq!(k(&[r"G:\My Drive\a"]), Some("Google Drive".into()));
    assert_eq!(k(&[r"C:\Users\x\MEGA\a"]), Some("MEGA".into()));
    assert_eq!(k(&[r"C:\Users\x"]), Some("Google Drive: C:\\Users\\x\\Képek".into()), "a szülőmappa is viszi");
    println!("ezen a gépen: {:?}", win::drive_mappak(&win::drive_adatok()));
}
/// Kód–érték párok „0 LINE 8 0 …” alakból; a szöveges értékben a szóköz helyén `_`.
fn dxf(elemek: &str) -> Vec<u8> {
    let p: Vec<&str> = elemek.split_whitespace().collect();
    p.chunks(2).map(|c| format!("  {}\r\n{}\r\n", c[0], c[1].replace('_', " "))).collect::<String>().into_bytes()
}

fn kozel(a: [f64; 2], b: [f64; 2]) -> bool {
    (a[0] - b[0]).hypot(a[1] - b[1]) < 1e-6
}

#[test]
fn dxf_elemek() {
    use crate::dxf::{aci, mtext, olvas};
    let b = dxf("0 SECTION 2 HEADER 9 $DWGCODEPAGE 3 ANSI_1250 0 ENDSEC
        0 SECTION 2 TABLES 0 TABLE 2 LAYER 0 LAYER 2 FAL 70 0 62 1 0 LAYER 2 Rejtett 70 0 62 -3 0 LAYER 2 FAGY 70 1 62 3 0 ENDTAB 0 ENDSEC
        0 SECTION 2 BLOCKS 0 BLOCK 2 AJTO 10 1 20 0 0 LINE 8 0 62 0 10 1 20 0 11 2 21 0 0 INSERT 2 AJTO 10 0 20 0 0 ENDBLK
        0 BLOCK 2 *D1 10 0 20 0 0 LINE 8 0 10 0 20 -5 11 9 21 -5 0 ENDBLK 0 ENDSEC
        0 SECTION 2 ENTITIES
        0 LINE 8 FAL 10 0 20 0 11 100 21 0
        0 LINE 8 rejtett 10 0 20 0 11 9999 21 0
        0 LINE 8 FAGY 10 0 20 0 11 9999 21 0
        0 LWPOLYLINE 8 FAL 90 2 70 1 10 0 20 0 42 1 10 10 20 0 42 0
        0 INSERT 8 FAL 62 5 2 ajto 10 50 20 20 41 2 42 2 50 90
        0 DIMENSION 8 FAL 2 *D1
        0 ARC 8 FAL 10 0 20 0 40 10 50 270 51 90 230 -1
        0 TEXT 8 FAL 10 1 20 2 11 30 21 40 40 2.5 1 %%c12_őszi 72 1 73 2 50 90
        0 SPLINE 8 FAL 71 2 40 0 40 0 40 0 40 1 40 1 40 1 10 0 20 0 10 5 20 10 10 10 20 0
        0 HATCH 8 FAL 91 2 92 2 72 0 73 1 93 3 10 0 20 0 10 4 20 0 10 0 20 3 97 0 92 1 93 1 72 1 10 7 20 7 11 8 21 7 97 0 75 0 98 1 10 999999 20 0
        0 POLYLINE 8 FAL 70 0 0 VERTEX 10 1 20 1 0 VERTEX 10 2 20 2 0 SEQEND
        0 3DSOLID 8 FAL 1 xyz
        0 LINE 67 1 10 0 20 0 11 8888 21 0
        0 ENDSEC 0 EOF");
    let d = olvas(&b).unwrap();
    let v = &d.vonalak;
    assert_eq!((v[0].p.as_slice(), v[0].szin), (&[[0.0, 0.0], [100.0, 0.0]][..], Some([255, 0, 0])));
    // Félkörív a két csúcs között: az alján (5, −5).
    assert!(v[1].p.iter().any(|p| kozel(*p, [5.0, -5.0])) && kozel(*v[1].p.last().unwrap(), [0.0, 0.0]));
    // Blokk: alappont le, kétszeres, 90°-kal fordítva, a beillesztés színével; önmagát nem rajzolja végtelenül.
    assert!(kozel(v[2].p[0], [50.0, 20.0]) && kozel(v[2].p[1], [50.0, 22.0]), "{:?}", v[2].p);
    assert_eq!(v[2].szin, aci(5));
    assert!(kozel(v[3].p[1], [9.0, -5.0]), "a méretvonal a saját blokkjából");
    // Tükrözött sík: a jobb oldali félkör a bal oldalon van.
    assert!(v[4].p.iter().any(|p| kozel(*p, [-10.0, 0.0])) && !v[4].p.iter().any(|p| p[0] > 1e-6));
    let f = &d.feliratok[0];
    assert_eq!((f.s.as_str(), f.viz, f.fug, f.p, f.mag), ("Ø12 őszi", 0.5, 2, [30.0, 40.0], 2.5));
    assert!((f.szog - std::f64::consts::FRAC_PI_2).abs() < 1e-9);
    assert!(v[5].p.iter().any(|p| kozel(*p, [5.0, 5.0])), "a görbe közepe");
    assert_eq!((v[6].p.len(), v[7].p.len(), v[8].p.len()), (4, 2, 2));
    assert_eq!(v.len(), 9);
    assert_eq!(d.kimaradt.iter().map(|(a, b)| (a.as_str(), *b)).collect::<Vec<_>>(), [("3DSOLID", 1), ("INSERT", 1)]);
    assert!(d.max[0] < 101.0, "rejtett réteg, papírtér, sraffozás magja nem számít: {:?}", d.max);

    // Régi kódlap.
    let mut r = dxf("0 SECTION 2 HEADER 9 $DWGCODEPAGE 3 ANSI_1250 0 ENDSEC 0 SECTION 2 ENTITIES 0 TEXT 10 0 20 0 40 1 1 QQ 0 ENDSEC");
    let i = r.windows(2).position(|x| x == b"QQ").unwrap();
    r[i] = 0xF5;
    assert_eq!(olvas(&r).unwrap().feliratok[0].s, "őQ");
    assert_eq!(mtext(r"{\fArial|b0;Fal} \H2.5;B\P20\S1^2; \U+00D8 a\~b\\"), "Fal B\n201/2 Ø a b\\");
    assert_eq!((aci(10), aci(11), aci(90), aci(170), aci(12), aci(7)), (Some([255, 0, 0]), Some([255, 127, 127]), Some([0, 255, 0]), Some([0, 0, 255]), Some([165, 0, 0]), None));
    for rossz in [&b"nem dxf\nx\n"[..], b"", b"AutoCAD Binary DXF\r\n\x1a\0", b"  0\nSECTION\n  2\nENTITIES\n  0\nENDSEC\n"] {
        assert!(olvas(rossz).is_err());
    }
    // Csonka fájl: ami megvan, látszik, és nem omlik össze.
    for n in 0..b.len() {
        let _ = olvas(&b[..n]);
    }
}