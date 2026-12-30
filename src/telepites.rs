//! Telepítés és eltávolítás. A telepítő maga a program, `Discovery_telepito.exe` néven.
//! Csak a felhasználó saját beállításaihoz nyúl; rendszergazdai jog csak védett mappához kell.

use crate::{beall::Beall, muvelet::hiba_szoveg, win, zipek::adatfolyam};
use eframe::egui::{self, Button, RichText, TextEdit};
use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

const NEV: &str = "Discovery.exe";
const REGI: &str = "Discovery_regi.exe";
pub const VERZIO: &str = env!("CARGO_PKG_VERSION");

#[derive(Clone, Debug)]
pub struct Terv {
    pub cel: PathBuf,
    pub asztal: bool,
    pub startmenu: bool,
}

/// Írható-e a mappa (Program Files: csak rendszergazdának).
pub fn irhato(m: &Path) -> bool {
    let t = m.join(format!("~discovery-{}.proba", std::process::id()));
    let jo = fs::write(&t, "").is_ok();
    let _ = fs::remove_file(&t);
    jo
}

/// A beállítások az exe mellett, vagy ha oda nem lehet írni, a felhasználó saját mappájában.
pub fn beallitas_helye() -> PathBuf {
    let en = std::env::current_exe().unwrap_or_default();
    let m = en.parent().unwrap_or(Path::new("."));
    if irhato(m) {
        return m.join("Discovery.json");
    }
    let s = sajat_beallitas();
    if let Some(p) = s.parent() {
        let _ = fs::create_dir_all(p);
    }
    s
}

fn sajat_beallitas() -> PathBuf {
    PathBuf::from(std::env::var_os("APPDATA").unwrap_or_default()).join(r"Discovery\Discovery.json")
}

pub fn alap_hely() -> PathBuf {
    win::telepitve()
        .map(|t| t.0)
        .unwrap_or_else(|| PathBuf::from(std::env::var_os("LOCALAPPDATA").unwrap_or_default()).join(r"Programs\Discovery"))
}

/// Az exe a helyére. Futó példányt nem állít le: félreteszi, a következő indulás törli.
pub fn exet_masol(en: &Path, cel: &Path) -> Result<(), String> {
    let h = |e: std::io::Error| hiba_szoveg(&e);
    fs::create_dir_all(cel).map_err(h)?;
    let (uj, tmp, regi) = (cel.join(NEV), cel.join("Discovery.uj"), cel.join(REGI));
    if fs::canonicalize(en).ok().zip(fs::canonicalize(&uj).ok()).is_some_and(|(a, b)| a == b) {
        return Err("a telepítő és a telepített program ugyanaz a fájl".into());
    }
    let r = (|| {
        fs::copy(en, &tmp).map_err(h)?;
        let _ = fs::remove_file(adatfolyam(&tmp));
        if fs::read(en).map_err(h)? != fs::read(&tmp).map_err(h)? {
            return Err("a másolat hibás".to_string());
        }
        let _ = fs::remove_file(&regi);
        if uj.exists() {
            win::atnevez(&uj, &regi, true).map_err(h)?;
        }
        if let Err(e) = win::atnevez(&tmp, &uj, false) {
            let _ = win::atnevez(&regi, &uj, false);
            return Err(h(e));
        }
        Ok(())
    })();
    let _ = fs::remove_file(&tmp);
    let _ = fs::remove_file(&regi);
    r
}

pub fn telepit(t: &Terv) -> Result<(), String> {
    let en = std::env::current_exe().map_err(|e| hiba_szoveg(&e))?;
    exet_masol(&en, &t.cel)?;
    let cel = win::rovid(&fs::canonicalize(&t.cel).unwrap_or(t.cel.clone()));
    let exe = cel.join(NEV);
    for (kell, m) in [(t.asztal, win::asztal()), (t.startmenu, win::startmenu())] {
        if kell && let Some(m) = m {
            win::parancsikon(&m.join("Discovery.lnk"), &exe)?;
        }
    }
    win::telepitest_bejegyez(&cel, &exe, VERZIO)
}

/// Összehasonlításhoz: a mappa valódi, hosszú neve (a STENZI~1 is), kisbetűvel.
pub fn valodi(p: &Path) -> String {
    let (m, n) = (p.parent().unwrap_or(p), p.file_name().unwrap_or_default());
    win::rovid(&fs::canonicalize(m).unwrap_or(m.into())).join(n).to_string_lossy().to_lowercase()
}

/// Eltávolítás: csak a saját fájljai mennek, a mappa akkor, ha kiürült.
fn eltavolit(m: &Path, beallitas: bool) -> Result<(), String> {
    let exe = m.join(NEV);
    // A kilépő program még fél másodpercig foghatja a fájlt.
    for i in 0..40 {
        match fs::remove_file(&exe) {
            Ok(()) => break,
            Err(_) if !exe.exists() => break,
            Err(_) if i < 39 => std::thread::sleep(Duration::from_millis(250)),
            Err(_) => return Err("A Discovery még fut. Zárd be, és próbáld újra.".into()),
        }
    }
    let _ = fs::remove_file(m.join(REGI));
    for h in [win::asztal(), win::startmenu()].into_iter().flatten() {
        let l = h.join("Discovery.lnk");
        if win::parancsikon_celja(&l).is_some_and(|c| valodi(&c) == valodi(&exe)) {
            let _ = fs::remove_file(l);
        }
    }
    if win::telepitve().is_some_and(|t| valodi(&t.0.join(NEV)) == valodi(&exe)) {
        win::telepitest_torol();
    }
    if beallitas {
        let _ = fs::remove_file(m.join("Discovery.json"));
        let _ = fs::remove_file(sajat_beallitas());
        if let Some(p) = sajat_beallitas().parent() {
            let _ = fs::remove_dir(p);
        }
        win::titok_torol(crate::github::HITELES);
    }
    let _ = fs::remove_dir(m);
    Ok(())
}

/// A parancssori módok. `Some`: a program ezzel végzett, ez a kilépési kód.
pub fn parancs(a: &[OsString]) -> Option<i32> {
    let igen = |i: usize| a.get(i).is_some_and(|x| x == "1");
    match a.first()?.to_str()? {
        // Rendszergazdaként újraindítva, vagy ablak nélküli telepítéshez: <mappa> <asztal 0/1> <start menü 0/1>
        "--telepites" => {
            let t = Terv { cel: a.get(1)?.into(), asztal: igen(2), startmenu: igen(3) };
            Some(match telepit(&t) {
                Ok(()) => 0,
                Err(e) => {
                    win::uzen("Discovery telepítő", &format!("A telepítés nem sikerült: {e}"), false);
                    1
                }
            })
        }
        "--eltavolit" => {
            let en = std::env::current_exe().ok()?;
            let m = en.parent()?;
            let s = format!("Eltávolítod a Discoveryt innen?\n\n{}\n\nIgen: a beállításokkal és a belépésekkel együtt.\nNem: a beállítások megmaradnak.", m.display());
            let Some(b) = win::kerdez("Discovery eltávolítása", &s) else { return Some(1) };
            // Futó program nem törölheti magát: egy másolata végzi el.
            let t = std::env::temp_dir().join("Discovery_eltavolito.exe");
            let jo = fs::copy(&en, &t).is_ok() && win::indit(&t, &["--eltavolit-most", &m.display().to_string(), if b { "1" } else { "0" }], !irhato(m), false).is_some();
            Some(!jo as i32)
        }
        // <mappa> <beállítások is 0/1> [csend]
        "--eltavolit-most" => {
            let r = eltavolit(Path::new(a.get(1)?), igen(2));
            if a.len() < 4 {
                win::uzen("Discovery eltávolítása", r.as_ref().map_or_else(|e| e.as_str(), |_| "A Discovery eltávolítva."), r.is_ok());
            }
            Some(r.is_err() as i32)
        }
        _ => None,
    }
}

/// A telepítő-e ez a példány.
pub fn telepito() -> bool {
    std::env::current_exe().ok().and_then(|e| Some(e.file_stem()?.to_string_lossy().to_lowercase())).is_some_and(|n| n.contains("telepito"))
}

pub struct Ablak {
    ut: String,
    terv: Terv,
    indit: bool,
    kesz: bool,
    hiba: Option<String>,
}

impl Ablak {
    pub fn uj(ctx: &egui::Context) -> Ablak {
        crate::rajz::betuk(ctx, &Beall::default());
        let cel = alap_hely();
        Ablak { ut: cel.display().to_string(), terv: Terv { cel, asztal: true, startmenu: true }, indit: true, kesz: false, hiba: None }
    }

    fn telepit(&mut self) {
        let u = PathBuf::from(self.ut.trim().trim_matches('"').trim_end_matches('\\'));
        self.hiba = None;
        if !u.is_absolute() || u.file_name().is_none() || u.is_file() {
            self.hiba = Some("Adj meg egy teljes mappautat, például D:\\Programok\\Discovery.".into());
            return;
        }
        self.terv.cel = u.clone();
        // A legközelebbi meglévő mappa dönti el, kell-e rendszergazdai jog.
        let van = u.ancestors().find(|p| p.is_dir());
        let Some(van) = van else {
            self.hiba = Some("Ez a meghajtó nem érhető el.".into());
            return;
        };
        let r = if irhato(van) {
            telepit(&self.terv)
        } else {
            let b = |x| if x { "1" } else { "0" };
            let en = std::env::current_exe().unwrap_or_default();
            match win::indit(&en, &["--telepites", &u.display().to_string(), b(self.terv.asztal), b(self.terv.startmenu)], true, true) {
                Some(0) => Ok(()),
                Some(_) => Err("a rendszergazdaként futó telepítő hibát jelzett".into()),
                None => Err("ehhez a mappához rendszergazdai engedély kell, és nem kaptuk meg".into()),
            }
        };
        match r {
            Ok(()) => self.kesz = true,
            Err(e) => self.hiba = Some(format!("Nem sikerült: {e}.")),
        }
    }
}

impl eframe::App for Ablak {
    fn ui(&mut self, ui: &mut egui::Ui, _: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        egui::CentralPanel::default().show(ui, |ui| {
            ui.add_space(6.0);
            ui.heading(format!("Discovery {VERZIO} telepítése"));
            ui.add_space(8.0);
            if self.kesz {
                ui.label("Kész, a program a helyén van:");
                ui.strong(self.terv.cel.display().to_string());
                ui.add_space(8.0);
                ui.checkbox(&mut self.indit, "Indítsa el most");
                ui.add_space(12.0);
                if ui.button(RichText::new("Befejezés").strong()).clicked() || ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                    if self.indit {
                        win::indit(&self.terv.cel.join(NEV), &[], false, false);
                    }
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                }
                return;
            }
            ui.label("Hova kerüljön? Bármelyik mappa és meghajtó jó.");
            ui.horizontal(|ui| {
                ui.add_sized([ui.available_width() - 110.0, 26.0], TextEdit::singleline(&mut self.ut));
                if ui.add_sized([100.0, 26.0], Button::new("Tallózás…")).clicked()
                    && let Some(m) = win::mappat_valaszt(Path::new(&self.ut))
                {
                    // Idegen fájlok közé ne szórja: ott saját mappát kap.
                    let sajat = m.join(NEV).exists() || (fs::read_dir(&m).is_ok_and(|mut l| l.next().is_none()) && m.file_name().is_some());
                    self.ut = if sajat { m } else { m.join("Discovery") }.display().to_string();
                }
            });
            ui.add_space(8.0);
            ui.checkbox(&mut self.terv.asztal, "Parancsikon az asztalon");
            ui.checkbox(&mut self.terv.startmenu, "Parancsikon a Start menüben");
            ui.add_space(4.0);
            if let Some((h, v)) = win::telepitve() {
                ui.weak(format!("Már telepítve: {v}, {}. Ugyanoda telepítve frissít, a beállítások megmaradnak.", h.display()));
            } else {
                ui.weak("Eltávolítani a Windows Gépház → Alkalmazások listájából lehet.");
            }
            if let Some(h) = &self.hiba {
                ui.colored_label(ui.visuals().error_fg_color, h);
            }
            ui.add_space(12.0);
            ui.horizontal(|ui| {
                if ui.button(RichText::new("Telepítés").strong()).clicked() {
                    self.telepit();
                }
                if ui.button("Mégse").clicked() {
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                }
            });
        });
    }
}

/// Induláskor: a frissítéskor félretett régi példány törlése.
pub fn takarit() {
    if let Some(m) = std::env::current_exe().ok().as_deref().and_then(Path::parent) {
        let _ = fs::remove_file(m.join(REGI));
    }
}