//! A felület végigkattintása ablak nélkül: valódi billentyűesemények, próbamappán.

use crate::app::{Ablak, App, Hely, illik};
use crate::beall::Beall;
use crate::nezo::Nezo;
use crate::probak::Mappa;
use eframe::egui::{self, Event, Key, Modifiers};
use std::time::{Duration, Instant};

const N: Modifiers = Modifiers::NONE;
const C: Modifiers = Modifiers { ctrl: true, command: true, alt: false, shift: false, mac_cmd: false };

struct Proba {
    ctx: egui::Context,
    a: App,
    ido: f64,
}

impl Proba {
    fn uj(bal: std::path::PathBuf, jobb: std::path::PathBuf) -> Proba {
        let mut b = Beall::default();
        b.panelek[0].fulek = vec![bal];
        b.panelek[1].fulek = vec![jobb];
        let ctx = egui::Context::default();
        crate::rajz::betuk(&ctx, &b);
        let a = App::uj(ctx.clone(), b, 0);
        let mut p = Proba { ctx, a, ido: 0.0 };
        p.nyugszik();
        p
    }
    fn kocka(&mut self, ev: Vec<Event>) -> egui::CursorIcon {
        self.ido += 0.02;
        let mut raw = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1200.0, 700.0))),
            time: Some(self.ido),
            events: ev,
            focused: true,
            ..Default::default()
        };
        self.a.bemenet(&self.ctx, &mut raw);
        let a = &mut self.a;
        let mut ki = self.ctx.clone().run_ui(raw, |ui| a.kep(ui));
        ki.textures_delta.clear();
        ki.platform_output.cursor_icon
    }
    /// Amíg minden háttérmunka végez, vagy kérdés jön.
    fn nyugszik(&mut self) {
        let k = Instant::now();
        loop {
            self.kocka(vec![]);
            let tolt = self.a.panelek.iter().any(|p| p.ful().tolt());
            if (!tolt && !self.a.sor.fut()) || self.a.kerdes.is_some() {
                self.kocka(vec![]);
                if !self.a.panelek.iter().any(|p| p.ful().tolt()) || self.a.kerdes.is_some() {
                    self.kocka(vec![]);
                    return;
                }
            }
            assert!(k.elapsed() < Duration::from_secs(10), "nem nyugszik meg");
            std::thread::sleep(Duration::from_millis(5));
        }
    }
    fn b(&mut self, key: Key, modifiers: Modifiers) {
        let e = |pressed| Event::Key { key, physical_key: None, pressed, repeat: false, modifiers };
        self.kocka(vec![e(true), e(false)]);
        self.nyugszik();
    }
    fn ir(&mut self, s: &str) {
        for c in s.chars() {
            self.kocka(vec![Event::Text(c.to_string())]);
        }
    }
    fn kurzor(&self) -> String {
        self.a.panelek[self.a.aktiv].ful().akt().map(|e| e.nev.clone()).unwrap_or_default()
    }
    fn nevek(&self, i: usize) -> Vec<String> {
        self.a.panelek[i].ful().elemek.iter().map(|e| e.nev.clone()).collect()
    }
}

fn ketto() -> (Mappa, Proba) {
    let m = Mappa::uj();
    m.ir("bal/alap.txt", "alap");
    m.ir("bal/terv 2.txt", "kettő");
    m.ir("bal/terv 10.txt", "tíz");
    m.ir("bal/mappa/benne.txt", "benne");
    m.ir("jobb/alap.txt", "régi alap");
    let p = Proba::uj(m.0.join("bal"), m.0.join("jobb"));
    (m, p)
}

#[test]
fn jaras_es_gyorskereses() {
    let (_m, mut p) = ketto();
    assert_eq!(p.nevek(0), ["..", "mappa", "alap.txt", "terv 2.txt", "terv 10.txt"]);
    p.ir("te");
    assert_eq!((p.kurzor(), p.a.gyors.as_str()), ("terv 2.txt".into(), "te"));
    p.b(Key::ArrowDown, N);
    assert_eq!(p.kurzor(), "terv 10.txt");
    p.ir("x"); // nincs ilyen: nem veszi fel
    assert_eq!(p.a.gyors, "te");
    p.b(Key::Escape, N);
    p.ir("mapp");
    p.b(Key::Enter, N);
    assert_eq!(p.nevek(0), ["..", "benne.txt"]);
    p.b(Key::Backspace, N);
    assert_eq!(p.kurzor(), "mappa");
    p.b(Key::ArrowLeft, Modifiers::ALT);
    assert_eq!(p.nevek(0).len(), 2);
    p.b(Key::ArrowLeft, Modifiers::ALT);
    assert_eq!(p.nevek(0).len(), 5);
    p.b(Key::Tab, N);
    assert_eq!((p.a.aktiv, p.kurzor()), (1, "..".into()));
    // Fülek
    p.b(Key::T, C);
    assert_eq!(p.a.panelek[1].fulek.len(), 2);
    p.b(Key::Backspace, N);
    p.b(Key::Tab, C);
    assert!(matches!(&p.a.panelek[1].ful().hely, Hely::Mappa(h) if h.ends_with("jobb")));
    p.b(Key::W, C);
    assert_eq!(p.a.panelek[1].fulek.len(), 1);
}

#[test]
fn masolas_kerdessel() {
    let (m, mut p) = ketto();
    p.b(Key::A, C);
    assert_eq!(p.a.panelek[0].ful().kijelolt.len(), 4);
    p.b(Key::F5, N);
    assert!(matches!(&p.a.ablak, Some(Ablak::Masol { forras, .. }) if forras.len() == 4));
    p.b(Key::Enter, N);
    assert!(p.a.kerdes.is_some(), "az alap.txt miatt kérdeznie kell");
    assert_eq!(m.olvas("jobb/alap.txt"), "régi alap");
    p.b(Key::Enter, N); // Enter = kihagyás
    assert!(p.a.kerdes.is_none());
    assert_eq!(m.olvas("jobb/alap.txt"), "régi alap");
    assert_eq!(m.olvas("jobb/mappa/benne.txt"), "benne");
    assert_eq!(p.nevek(1), ["..", "mappa", "alap.txt", "terv 2.txt", "terv 10.txt"]);
    assert!(p.a.uzenet.contains("1 kihagyva"), "{}", p.a.uzenet);
    // Áthelyezés új névvel
    p.b(Key::Home, N);
    p.ir("alap");
    p.b(Key::F6, N);
    if let Some(Ablak::Masol { beirt, .. }) = &mut p.a.ablak {
        *beirt = beirt.replace("alap.txt", "áttett.txt");
    } else {
        panic!()
    }
    p.b(Key::Enter, N);
    assert!(!m.van("bal/alap.txt"));
    assert_eq!(m.olvas("jobb/áttett.txt"), "alap");
    // Esc: semmi nem történik
    p.b(Key::F6, N);
    p.b(Key::Escape, N);
    assert!(p.a.ablak.is_none() && m.van("bal/terv 2.txt"));
}

#[test]
fn mappa_atnevezes_minta() {
    let (m, mut p) = ketto();
    p.b(Key::F7, N);
    p.ir("új mappa");
    p.b(Key::Enter, N);
    assert!(m.van("bal/új mappa"));
    assert_eq!(p.kurzor(), "új mappa");
    p.b(Key::F7, N);
    p.ir("mappa");
    p.b(Key::Enter, N);
    assert!(p.a.ablak_hiba.is_some(), "már van ilyen");
    p.b(Key::Escape, N);
    // Átnevezéskor csak a név törzse van kijelölve, a kiterjesztés marad.
    p.ir("terv 2");
    p.b(Key::F6, Modifiers::SHIFT);
    p.ir("Q");
    p.b(Key::Enter, N);
    assert!(m.van("bal/Q.txt") && !m.van("bal/terv 2.txt"), "{:?}", p.nevek(0));
    assert_eq!(p.kurzor(), "Q.txt");
    // Meglévő névre nem nevezhető át.
    p.b(Key::F6, Modifiers::SHIFT);
    p.ir("alap");
    p.b(Key::Enter, N);
    assert!(p.a.ablak_hiba.is_some() && m.olvas("bal/alap.txt") == "alap");
    p.b(Key::Escape, N);
    p.ir("+");
    assert!(matches!(p.a.ablak, Some(Ablak::Minta { be: true, .. })));
    p.kocka(vec![]);
    p.ir("t*.txt");
    p.b(Key::Enter, N);
    assert_eq!(p.a.panelek[0].ful().kijelolt.iter().collect::<Vec<_>>(), ["terv 10.txt"]);
    assert!(illik("*.pdf", "a.b.pdf") && !illik("*.pdf", "a.pdfx") && illik("a?c*", "abcd") && illik("*.*", "nincs"));
}

#[test]
fn zipben_jaras() {
    let (m, mut p) = ketto();
    p.b(Key::A, C);
    p.b(Key::F5, Modifiers::ALT);
    if let Some(Ablak::Becsomagol { beirt, .. }) = &mut p.a.ablak {
        assert!(beirt.ends_with(r"jobb\bal.zip"), "{beirt}");
    } else {
        panic!()
    }
    p.b(Key::Enter, N);
    assert!(m.van("jobb/bal.zip"), "{}", p.a.uzenet);
    p.b(Key::Tab, N);
    p.ir("bal");
    p.b(Key::Enter, N);
    assert_eq!(p.nevek(1), ["..", "mappa", "alap.txt", "terv 2.txt", "terv 10.txt"]);
    p.b(Key::F8, N);
    assert!(p.a.ablak.is_none() && p.a.uzenet.contains("Zipen belül"));
    p.ir("mappa");
    p.b(Key::Enter, N);
    assert_eq!(p.nevek(1), ["..", "benne.txt"]);
    // A zipből a másik panelbe, ahol már törölt fájl van.
    std::fs::remove_dir_all(m.0.join("bal/mappa")).unwrap();
    p.ir("benne");
    p.b(Key::F5, N);
    p.b(Key::Enter, N);
    assert_eq!(m.olvas("bal/benne.txt"), "benne");
    // Zipbe másolni nem lehet.
    p.b(Key::Tab, N);
    p.b(Key::End, N);
    p.b(Key::F5, N);
    assert!(p.a.ablak.is_none() && p.a.uzenet.contains("nem ír"));
    p.b(Key::Tab, N);
    p.b(Key::Backspace, N);
    p.b(Key::Backspace, N);
    assert_eq!(p.kurzor(), "bal.zip");
}

#[test]
fn eltunt_mappa_es_parancssor() {
    let (m, mut p) = ketto();
    p.ir("mappa");
    p.b(Key::Enter, N);
    std::fs::remove_dir_all(m.0.join("bal/mappa")).unwrap();
    p.b(Key::R, C);
    assert_eq!(p.nevek(0), ["..", "alap.txt", "terv 2.txt", "terv 10.txt"]);
    p.b(Key::E, C);
    assert!(p.a.parancs_fokusz);
    p.ir("cd ..\\jobb");
    p.b(Key::Enter, N);
    assert_eq!(p.nevek(0), ["..", "alap.txt"]);
    assert!(!p.a.parancs_fokusz && p.a.parancs.is_empty());
    // Szóköz: mappaméret
    p.b(Key::Backspace, N);
    p.ir("bal");
    p.b(Key::Escape, N);
    p.b(Key::Space, N);
    let k = Instant::now();
    while p.a.panelek[0].ful().meretek.is_empty() && k.elapsed() < Duration::from_secs(5) {
        p.kocka(vec![]);
    }
    assert_eq!(p.a.panelek[0].ful().meretek["bal"], 4 + 6 + 4);
}

#[test]
fn nezo_kodolasok() {
    let m = Mappa::uj();
    let f = m.0.join("a.txt");
    for (b, var, k) in [
        ("őz\r\nű".as_bytes().to_vec(), "őz", "UTF-8"),
        (vec![0xF5, b'z'], "őz", "ANSI 1250"),
        (vec![0xFF, 0xFE, 0x51, 0x01, b'z', 0], "őz", "UTF-16"),
    ] {
        std::fs::write(&f, b).unwrap();
        let n = Nezo::nyit(&f).unwrap_or_else(|e| panic!("{e}"));
        assert_eq!((n.proba().0[0].as_str(), n.proba().1), (var, k));
    }
    std::fs::write(&f, [0u8, 1, 2, 255]).unwrap();
    assert!(Nezo::nyit(&f).unwrap_or_else(|e| panic!("{e}")).hexa);
    let (_m, mut p) = ketto();
    p.ir("alap");
    p.b(Key::F3, N);
    let k = Instant::now();
    while p.a.nezo.is_none() && k.elapsed() < Duration::from_secs(5) {
        p.kocka(vec![]);
    }
    p.b(Key::H, N);
    p.b(Key::PageDown, N);
    p.b(Key::Escape, N);
    assert!(p.a.nezo.is_none() && p.kurzor() == "alap.txt");
}

fn gomb(pos: egui::Pos2, pressed: bool) -> Event {
    Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed, modifiers: N }
}

#[test]
fn oszlop_huzasa() {
    let (_m, mut p) = ketto();
    // A határok ott vannak, ahol az egér alakja kétirányú nyíl.
    let mut h = vec![];
    for y in (40..120).step_by(8) {
        for x in (250..588).step_by(4) {
            let q = egui::pos2(x as f32, y as f32);
            p.kocka(vec![Event::PointerMoved(q)]);
            if p.kocka(vec![]) == egui::CursorIcon::ResizeHorizontal {
                h.push(q);
            }
        }
        if !h.is_empty() {
            break;
        }
    }
    h.dedup_by(|a, b| a.x - b.x < 12.0);
    assert_eq!(h.len(), 4, "{h:?}");
    let huz = |p: &mut Proba, a: egui::Pos2, d: f32| {
        p.kocka(vec![Event::PointerMoved(a)]);
        p.kocka(vec![gomb(a, true)]);
        for k in 1..=5 {
            p.kocka(vec![Event::PointerMoved(a + egui::vec2(d * k as f32 / 5.0, 0.0))]);
        }
        p.kocka(vec![gomb(a + egui::vec2(d, 0.0), false)]);
        p.kocka(vec![]);
    };
    // A név és a kiterjesztés határa balra: a kiterjesztés szélesebb, a többi marad.
    huz(&mut p, h[0], -40.0);
    let o = p.a.b.oszlop;
    assert!(o[0] > 60.0 && o[1..] == [0.0; 3], "{o:?}");
    // A méret és a dátum határa: a kettő összege állandó.
    huz(&mut p, h[2], -20.0);
    let e = p.a.b.oszlop;
    huz(&mut p, h[2] + egui::vec2(-20.0, 0.0), 30.0);
    let k = p.a.b.oszlop;
    assert!(e[1] > 0.0 && (k[1] - e[1] - 30.0).abs() < 5.0 && (e[1] + e[2] - k[1] - k[2]).abs() < 0.01, "{e:?} {k:?}");
    // Semeddig sem tűnhet el.
    huz(&mut p, h[2] + egui::vec2(10.0, 0.0), 500.0);
    assert!(p.a.b.oszlop[2] >= 24.0, "{:?}", p.a.b.oszlop);
}

#[test]
fn beallitoablak() {
    let (_m, mut p) = ketto();
    for lap in 0..10 {
        let b = Box::new(p.a.b.clone());
        p.a.nyit(Ablak::Beallitas { lap, b });
        for _ in 0..60 {
            p.kocka(vec![]);
        }
        let r = p.ctx.memory(|m| m.area_rect(egui::Id::unique("ablak"))).unwrap();
        assert!(r.width() < 760.0 && r.height() < 460.0, "{lap}. lap: {r:?}");
        p.b(Key::Escape, N);
        assert!(p.a.ablak.is_none());
    }
    let nyit = |p: &mut Proba, f: &dyn Fn(&mut Beall)| {
        let mut b = Box::new(p.a.b.clone());
        f(&mut b);
        p.a.nyit(Ablak::Beallitas { lap: 0, b });
        p.kocka(vec![]);
    };
    // Mégse: semmi nem változik.
    nyit(&mut p, &|b| b.mappa_nev = false);
    p.b(Key::Escape, N);
    assert!(p.a.b.mappa_nev);
    // OK: minden kapcsoló egyszerre a szokatlan állásban; a panelek maradnak.
    let elott = p.nevek(0);
    nyit(&mut p, &|b| {
        *b = Beall {
            m_gombok: true, m_lista: false, ful_mindig: true, ut_sor: false, fejlec: false, osszesito: false, parancssor: false, fgombok: false,
            mappa_nev: false, zarojel: false, lista_betu: "Consolas".into(), fo_betu: "Arial".into(), fo_meret: 16.0, ikon_meret: 32,
            oszlop_lat: [false; 4], sajat_szin: true, betu_parancs: true, ..Beall::default()
        }
    });
    p.b(Key::Enter, N);
    assert!(p.a.ablak.is_none() && !p.a.b.fgombok && p.a.b.fo_betu == "Arial");
    assert_eq!(p.nevek(0), elott);
    assert_eq!(p.a.sormagassag(), 34.0);
    p.ir("cd");
    assert_eq!(p.a.parancs, "cd", "a betű a parancssorba megy");
}

#[test]
fn hetz_a_feluletrol() {
    let (m, mut p) = ketto();
    p.b(Key::A, C);
    p.b(Key::F5, Modifiers::ALT);
    if let Some(Ablak::Becsomagol { beirt, .. }) = &mut p.a.ablak {
        *beirt = beirt.replace("bal.zip", "bal.7z");
    }
    p.b(Key::Enter, N);
    assert_eq!(&std::fs::read(m.0.join("jobb/bal.7z")).unwrap()[..2], b"7z", "a beírt kiterjesztés dönt");
    assert_eq!(p.a.b.forma, crate::hetz::Forma::Hetz);
    p.b(Key::A, C);
    p.b(Key::F5, Modifiers::ALT);
    if let Some(Ablak::Becsomagol { beirt, mod_, .. }) = &mut p.a.ablak {
        assert!(beirt.ends_with("bal.7z"), "az utolsó forma megmarad");
        *beirt = beirt.replace("bal.7z", "kuld");
        mod_.forma = crate::hetz::Forma::Exe;
    }
    p.b(Key::Enter, N);
    assert!(m.van("jobb/kuld.exe"), "{}", p.a.uzenet);
    p.b(Key::Tab, N);
    p.ir("kuld");
    p.b(Key::PageDown, C);
    assert_eq!(p.nevek(1), ["..", "mappa", "alap.txt", "terv 2.txt", "terv 10.txt"]);
    // Az út részére lépés, csomagon belül és kívül.
    p.ir("mappa");
    p.b(Key::Enter, N);
    let z = m.0.join("jobb/kuld.exe").display().to_string().replace('/', "\\");
    p.a.reszre(1, &z);
    p.nyugszik();
    assert_eq!(p.nevek(1).len(), 5);
    p.a.reszre(1, &m.0.display().to_string());
    p.nyugszik();
    assert_eq!(p.nevek(1), ["..", "bal", "jobb"]);
}

#[test]
fn melyik_meghajto() {
    use crate::win::{Meghajto, melyik};
    let j = |b, c: &str, u: &str| Meghajto { betu: b, cimke: c.into(), halozati: false, ut: u.into() };
    let m = [j('C', "", r"C:\"), j('D', "", r"D:\"), j(' ', "iCloud Drive", r"C:\Users\x\iCloudDrive")];
    let k = |u: &str| melyik(&m, std::path::Path::new(u));
    assert_eq!((k(r"C:\"), k(r"c:\users\x\icloudDrive\Rajzok"), k(r"C:\Users\x\iCloudDrive2"), k(r"E:\")), (Some(0), Some(2), Some(0), None));
}
#[test]
fn jobb_gombos_kijeloles() {
    let (_m, mut p) = ketto();
    let g = |pos: egui::Pos2, pressed: bool| Event::PointerButton { pos, button: egui::PointerButton::Secondary, pressed, modifiers: N };
    let kij = |p: &Proba| {
        let mut v: Vec<String> = p.a.panelek[0].ful().kijelolt.iter().cloned().collect();
        v.sort();
        v
    };
    // A sorok helye: az első kattintás kurzorából.
    let sor = p.a.sormagassag();
    let mut y0 = 0.0;
    for y in (60..200).step_by(4) {
        let q = egui::pos2(100.0, y as f32);
        p.kocka(vec![Event::PointerMoved(q)]);
        p.kocka(vec![g(q, true)]);
        p.kocka(vec![g(q, false)]);
        if p.kurzor() == "mappa" {
            y0 = y as f32 - sor + 2.0;
            break;
        }
    }
    assert!(y0 > 0.0);
    // A „..” soha nem jelölhető, a mappa igen; még egyszer kattintva lekerül róla.
    assert_eq!(kij(&p), ["mappa"]);
    let q = |k: f32| egui::pos2(100.0, y0 + k * sor);
    let katt = |p: &mut Proba, a: egui::Pos2| {
        p.kocka(vec![Event::PointerMoved(a)]);
        p.kocka(vec![g(a, true)]);
        p.kocka(vec![g(a, false)]);
    };
    katt(&mut p, q(1.0));
    assert!(kij(&p).is_empty());
    // Húzás a 2. sortól a 4.-ig, majd vissza a 3.-ra: a 4. lekerül.
    p.kocka(vec![Event::PointerMoved(q(2.0))]);
    p.kocka(vec![g(q(2.0), true)]);
    p.kocka(vec![Event::PointerMoved(q(4.0))]);
    assert_eq!(kij(&p), ["alap.txt", "terv 10.txt", "terv 2.txt"]);
    p.kocka(vec![Event::PointerMoved(q(3.0))]);
    p.kocka(vec![g(q(3.0), false)]);
    assert_eq!(kij(&p), ["alap.txt", "terv 2.txt"]);
    // Kijelöltről indulva a húzás levesz.
    p.kocka(vec![g(q(3.0), true)]);
    p.kocka(vec![Event::PointerMoved(q(2.0))]);
    p.kocka(vec![g(q(2.0), false)]);
    assert!(kij(&p).is_empty());
    // Nyomva tartva: menü, a kijelölés változatlan.
    katt(&mut p, q(2.0));
    p.kocka(vec![Event::PointerMoved(q(4.0))]);
    p.kocka(vec![g(q(4.0), true)]);
    for _ in 0..60 {
        p.kocka(vec![]);
    }
    p.kocka(vec![g(q(4.0), false)]);
    p.kocka(vec![]);
    assert!(egui::Popup::is_any_open(&p.ctx));
    assert_eq!((kij(&p), p.kurzor()), (vec!["alap.txt".to_string()], "terv 10.txt".into()));
    p.b(Key::Escape, N);
    assert!(!egui::Popup::is_any_open(&p.ctx) && kij(&p) == ["alap.txt"]);
    // Kikapcsolva a jobb gomb rögtön a menüt adja, és nem jelöl.
    p.a.b.jobb_kijelol = false;
    katt(&mut p, q(3.0));
    p.kocka(vec![]);
    assert!(egui::Popup::is_any_open(&p.ctx) && kij(&p) == ["alap.txt"]);
}
#[test]
fn egerrel_at() {
    let (_m, mut p) = ketto();
    let g = |pos: egui::Pos2, button, pressed: bool| Event::PointerButton { pos, button, pressed, modifiers: N };
    let mut ki = vec![];
    for (nev, dx, ido) in [("nyugodt", 0.0, 1), ("mozgó", 9.0, 2), ("hosszú", 0.0, 50)] {
        for gomb in [egui::PointerButton::Primary, egui::PointerButton::Secondary] {
            for y in [45.0, 62.0, 84.0, 110.0, 132.0, 153.0, 400.0, 600.0] {
                for (cel, x) in [(1usize, 900.0), (0, 300.0)] {
                    p.a.aktiv = 1 - cel;
                    p.a.ablak = None;
                    let a = egui::pos2(x, y);
                    p.kocka(vec![Event::PointerMoved(a)]);
                    p.kocka(vec![g(a, gomb, true)]);
                    for _ in 0..ido {
                        p.kocka(vec![Event::PointerMoved(a + egui::vec2(dx, 0.0))]);
                    }
                    p.kocka(vec![g(a + egui::vec2(dx, 0.0), gomb, false)]);
                    let rogton = p.a.aktiv;
                    for k in 0..30 {
                        p.kocka(vec![Event::PointerMoved(a + egui::vec2(k as f32, k as f32 / 2.0))]);
                    }
                    if rogton != cel || p.a.aktiv != cel {
                        ki.push(format!("{nev} {gomb:?} y={y} cel={cel}: {rogton} {}", p.a.aktiv));
                    }
                    egui::Popup::close_all(&p.ctx);
                    p.kocka(vec![]);
                    p.nyugszik();
                }
            }
        }
    }
    assert!(ki.is_empty(), "\n{}", ki.join("\n"));
}
#[test]
fn ctrl_f5_f6_f8() {
    let (m, mut p) = ketto();
    p.ir("mappa");
    p.b(Key::F5, C);
    assert!(matches!(&p.a.ablak, Some(Ablak::Becsomagol { mozgat: false, beirt, .. }) if beirt.ends_with(r"jobb\mappa.zip")));
    p.b(Key::Enter, N);
    assert!(m.van("jobb/mappa.zip") && m.van("bal/mappa/benne.txt"));
    p.ir("terv 2");
    p.b(Key::F6, C);
    assert!(matches!(&p.a.ablak, Some(Ablak::Becsomagol { mozgat: true, .. })));
    p.b(Key::Escape, N);
    assert!(m.van("bal/terv 2.txt") && !m.van("jobb/terv 2.zip"));
    p.ir("terv 2");
    p.b(Key::F6, C);
    p.b(Key::Enter, N);
    assert!(!m.van("bal/terv 2.txt") && m.van("jobb/terv 2.zip"), "{}", p.a.uzenet);
    p.ir("mappa");
    p.b(Key::F8, C);
    assert!(matches!(&p.a.ablak, Some(Ablak::Torol { vegleg: true, lomtar: false, .. })));
    p.b(Key::Escape, N);
    assert!(m.van("bal/mappa"));
    p.ir("mappa");
    p.b(Key::F8, N);
    assert!(matches!(&p.a.ablak, Some(Ablak::Torol { vegleg: false, .. })));
    p.b(Key::Escape, N);
    p.ir("mappa");
    p.b(Key::F8, C);
    p.b(Key::Enter, N);
    assert!(!m.van("bal/mappa") && m.van("bal/alap.txt"), "{}", p.a.uzenet);
}
#[test]
fn also_gombok_egerrel() {
    let (m, mut p) = ketto();
    let katt = |p: &mut Proba, i: f32, mods: Modifiers| {
        let a = egui::pos2(1200.0 / 7.0 * (i + 0.5), 684.0);
        let g = |pressed| Event::PointerButton { pos: a, button: egui::PointerButton::Primary, pressed, modifiers: mods };
        p.kocka(vec![Event::ModifiersChanged(mods), Event::PointerMoved(a)]);
        p.kocka(vec![g(true)]);
        p.kocka(vec![g(false)]);
        p.kocka(vec![Event::ModifiersChanged(N)]);
        p.nyugszik();
    };
    p.ir("mappa");
    // F5, F6, F8 a 3., 4. és 6. gomb.
    katt(&mut p, 2.0, C);
    assert!(matches!(&p.a.ablak, Some(Ablak::Becsomagol { mozgat: false, .. })));
    p.b(Key::Escape, N);
    katt(&mut p, 3.0, C);
    assert!(matches!(&p.a.ablak, Some(Ablak::Becsomagol { mozgat: true, .. })));
    p.b(Key::Escape, N);
    katt(&mut p, 5.0, C);
    assert!(matches!(&p.a.ablak, Some(Ablak::Torol { vegleg: true, .. })));
    p.b(Key::Escape, N);
    // Ctrl nélkül a régi jelentésük.
    katt(&mut p, 2.0, N);
    assert!(matches!(&p.a.ablak, Some(Ablak::Masol { mozgat: false, .. })));
    p.b(Key::Escape, N);
    katt(&mut p, 5.0, N);
    assert!(matches!(&p.a.ablak, Some(Ablak::Torol { vegleg: false, .. })));
    p.b(Key::Escape, N);
    katt(&mut p, 3.0, N);
    assert!(matches!(&p.a.ablak, Some(Ablak::Masol { mozgat: true, .. })));
    p.b(Key::Enter, N);
    assert!(!m.van("bal/mappa") && m.olvas("jobb/mappa/benne.txt") == "benne", "{}", p.a.uzenet);
}
/// Ál-GitHub: a kéréseket kulccsal együtt feljegyzi. Más kaput kap a letöltés, mint az igazinál más gépet.
fn al_github() -> (String, std::sync::Arc<std::sync::Mutex<Vec<String>>>) {
    use std::io::{BufRead, BufReader, Write};
    let naplo: std::sync::Arc<std::sync::Mutex<Vec<String>>> = Default::default();
    let mut z = zip::ZipWriter::new(std::io::Cursor::new(vec![]));
    let o = zip::write::SimpleFileOptions::default();
    z.add_directory("enyem-terv-abc123/", o).unwrap();
    z.start_file("enyem-terv-abc123/README.md", o).unwrap();
    z.write_all("szia".as_bytes()).unwrap();
    let csomag = z.finish().unwrap().into_inner();
    let (api, let_) = (std::net::TcpListener::bind("127.0.0.1:0").unwrap(), std::net::TcpListener::bind("127.0.0.1:0").unwrap());
    let (a, l) = (format!("http://{}", api.local_addr().unwrap()), format!("http://{}", let_.local_addr().unwrap()));
    for (figyel, letolto) in [(api, false), (let_, true)] {
        let (naplo, csomag, l) = (naplo.clone(), csomag.clone(), l.clone());
        std::thread::spawn(move || {
            for s in figyel.incoming().flatten() {
                let mut be = BufReader::new(s.try_clone().unwrap());
                let (mut sor, mut kulcs) = (String::new(), String::new());
                be.read_line(&mut sor).unwrap();
                loop {
                    let mut h = String::new();
                    if be.read_line(&mut h).unwrap_or(0) < 3 {
                        break;
                    }
                    if h.to_lowercase().starts_with("authorization:") {
                        kulcs = h.trim().rsplit(' ').next().unwrap().into();
                    }
                }
                let ut = sor.split(' ').nth(1).unwrap().to_string();
                naplo.lock().unwrap().push(format!("{}{ut} [{kulcs}]", if letolto { "LETÖLTŐ " } else { "" }));
                let egy = |n: String, p: bool| format!(r#"{{"full_name":"{n}","private":{p},"default_branch":"main","pushed_at":"2026-12-29T10:00:00Z"}}"#);
                let (kod, fej, test) = match ut.as_str() {
                    _ if letolto => ("200 OK", String::new(), csomag.clone()),
                    _ if kulcs != "jo-kulcs" => ("401 Unauthorized", String::new(), b"{}".to_vec()),
                    "/user" => ("200 OK", String::new(), br#"{"login":"enyem"}"#.to_vec()),
                    "/user/repos?per_page=100&sort=pushed&page=1" => ("200 OK", String::new(), format!("[{}]", (0..100).map(|i| egy(format!("ceg/tar-{i}"), false)).collect::<Vec<_>>().join(",")).into_bytes()),
                    "/user/repos?per_page=100&sort=pushed&page=2" => ("200 OK", String::new(), format!("[{}]", egy("enyem/terv".into(), true)).into_bytes()),
                    "/repos/enyem/terv/zipball/main" => ("302 Found", format!("Location: {l}/csomag\r\n"), vec![]),
                    _ => ("404 Not Found", String::new(), vec![]),
                };
                let mut s = s;
                let _ = write!(s, "HTTP/1.1 {kod}\r\n{fej}Content-Length: {}\r\nConnection: close\r\n\r\n", test.len());
                let _ = s.write_all(&test);
            }
        });
    }
    (a, naplo)
}

#[test]
fn github_bongeszes() {
    use crate::github::Belepes;
    let (cim, naplo) = al_github();
    assert!(Belepes::proba(&cim, "rossz").tarolok().unwrap_err().contains("érvénytelen"));
    assert!(!format!("{:?}", Belepes::proba(&cim, "titkos")).contains("titkos"));
    let (m, mut p) = ketto();
    p.a.ablak = Some(Ablak::Github { ix: 0, szuro: String::new(), kulcs: String::new() });
    p.nyugszik();
    p.b(Key::Enter, N);
    assert!(p.a.ablak.is_some() && p.a.ablak_hiba.is_some(), "üres kulccsal nem lép be");
    p.a.github_belep(Belepes::proba(&cim, "jo-kulcs"), false);
    let k = Instant::now();
    while p.a.github.tolt {
        assert!(k.elapsed().as_secs() < 10);
        p.kocka(vec![]);
        std::thread::sleep(Duration::from_millis(5));
    }
    p.nyugszik();
    assert_eq!((p.a.github.nev.as_str(), p.a.github.tarolok.len()), ("enyem", 101));
    p.ir("TERV");
    p.kocka(vec![]);
    assert!(matches!(&p.a.ablak, Some(Ablak::Github { szuro, .. }) if szuro == "TERV"));
    p.b(Key::Enter, N);
    assert_eq!(p.nevek(0), ["..", "README.md"], "{} {:?}", p.a.uzenet, p.a.ablak_hiba);
    // A letöltő gép nem kaphatja meg a kulcsot.
    assert_eq!(naplo.lock().unwrap().last().unwrap(), "LETÖLTŐ /csomag []");
    // Kimásolás a másik panelbe, internetes jelöléssel.
    p.ir("read");
    p.b(Key::F5, N);
    p.b(Key::Enter, N);
    assert_eq!(m.olvas("jobb/README.md"), "szia");
    assert!(m.olvas("jobb/README.md:Zone.Identifier").contains("ZoneId=3"));
    let Hely::Zip { zip, .. } = p.a.panelek[0].ful().hely.clone() else { panic!() };
    drop(p);
    std::fs::remove_file(zip).unwrap();
}
#[test]
fn nezo_kepek() {
    let (m, mut p) = ketto();
    // Egy képpontos kék BMP mint előnézet: a Windows képolvasója a tartalomból ismeri fel.
    let mut bmp = b"BM\x3a\0\0\0\0\0\0\0\x36\0\0\0\x28\0\0\0\x01\0\0\0\x01\0\0\0\x01\0\x18\0".to_vec();
    bmp.resize(54, 0);
    bmp.extend([255, 0, 0, 0]);
    let k = crate::win::kepet_bont(&bmp).unwrap();
    assert_eq!((k.szel, k.mag, &k.rgba[..]), (1, 1, &[0, 0, 255, 255][..]));
    assert!(crate::win::kepet_bont(b"nem kep").is_none());
    let csomag = |nev: &str, belso: &str| {
        use std::io::Write;
        let mut z = zip::ZipWriter::new(std::fs::File::create(m.0.join("bal").join(nev)).unwrap());
        z.start_file(belso, zip::write::SimpleFileOptions::default()).unwrap();
        z.write_all(&bmp).unwrap();
        z.finish().unwrap();
    };
    csomag("level.pages", "preview.jpg");
    csomag("ures.numbers", "Index.zip");
    m.ir("bal/server.key", "-----BEGIN");
    m.ir("bal/rajz.dxf", "0\nSECTION\n2\nENTITIES\n0\nLINE\n10\n0\n20\n0\n11\n100\n21\n50\n0\nTEXT\n10\n0\n20\n0\n40\n5\n1\nfal\n0\nENDSEC\n");
    m.ir("bal/rossz.dxf", "ez nem rajz\n");
    let kepben = |n: &str| Nezo::nyit(&m.0.join("bal").join(n)).unwrap_or_else(|e| panic!("{e}")).kepben;
    assert_eq!(["level.pages", "ures.numbers", "server.key", "rajz.dxf", "rossz.dxf", "alap.txt"].map(kepben), [true, false, false, true, false, false]);
    p.b(Key::R, Modifiers::CTRL);
    p.ir("rajz");
    p.b(Key::F3, N);
    let k = Instant::now();
    while p.a.nezo.is_none() && k.elapsed() < Duration::from_secs(5) {
        p.kocka(vec![]);
    }
    for b in [Key::Plus, Key::ArrowLeft, Key::Home, Key::Minus, Key::PageDown] {
        p.b(b, N);
    }
    p.kocka(vec![Event::PointerMoved(egui::pos2(600.0, 400.0)), Event::Zoom(1.3)]);
    p.b(Key::H, N);
    assert!(p.a.nezo.as_ref().is_some_and(|n| !n.kepben && n.hexa));
    p.b(Key::K, N);
    assert!(p.a.nezo.as_ref().is_some_and(|n| n.kepben));
    p.b(Key::Escape, N);
    assert!(p.a.nezo.is_none() && p.kurzor() == "rajz.dxf");
}