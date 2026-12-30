//! F3: kép (Office, PDF, Apple, DXF), szöveg és hexa nézet. Csak olvas.

use crate::elonezet::{self, Allapot, Elonezet};
use crate::vaszon::{Tartalom, Vaszon};
use crate::{dxf, fajl, muvelet, win, zipek};
use eframe::egui::{self, Color32, FontId, Key, RichText, ScrollArea};
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

const KORLAT: u64 = 16 << 20;
const SOR: usize = 400;

/// Amit a fájlból képként mutatunk.
enum Kepes {
    /// A telepített Windows-előnézet; az Apple-csomagból kivett PDF útja más, mint a fájlé.
    Windows { ut: PathBuf, id: windows::core::GUID, e: Option<Elonezet>, mehet: bool },
    Vaszon(Box<Vaszon>),
}

/// Kép a fájlból; `Ok(None)`: ennek a fájltípusnak nincs képe.
fn kepes(p: &Path) -> Result<Option<Kepes>, String> {
    let kit = p.extension().unwrap_or_default().to_string_lossy().to_lowercase();
    let windows = |ut: &Path| elonezet::kezelo(ut).map(|id| Kepes::Windows { ut: ut.into(), id, e: None, mehet: !internetes(p) });
    match kit.as_str() {
        "dxf" => {
            let h = |e: std::io::Error| muvelet::hiba_szoveg(&e);
            let u = win::hosszu(p);
            if std::fs::metadata(&u).map_err(h)?.len() > 400 << 20 {
                return Err("a DXF túl nagy (400 MB fölött)".into());
            }
            let d = dxf::olvas(&std::fs::read(u).map_err(h)?)?;
            Ok(Some(Kepes::Vaszon(Box::new(Vaszon::uj(Tartalom::Rajz(Box::new(d)))))))
        }
        "pages" | "numbers" | "key" => {
            let f = File::open(win::hosszu(p)).map_err(|e| muvelet::hiba_szoveg(&e))?;
            // A .key más programok kulcsfájlja is lehet: az marad szöveg.
            let Ok(mut z) = zip::ZipArchive::new(f) else { return Ok(None) };
            // A régi változat az egész dokumentumot PDF-ben is elteszi.
            if z.index_for_name("QuickLook/Preview.pdf").is_some()
                && let Ok(u) = zipek::megnezesre(p, "QuickLook/Preview.pdf")
                && let Some(k) = windows(&u)
            {
                return Ok(Some(k));
            }
            for n in ["preview.jpg", "QuickLook/Thumbnail.jpg", "preview-web.jpg", "preview-micro.jpg"] {
                let mut b = vec![];
                if let Ok(mut e) = z.by_name(n)
                    && (&mut e).take(64 << 20).read_to_end(&mut b).is_ok()
                    && let Some(k) = win::kepet_bont(&b)
                {
                    let k = egui::ColorImage::from_rgba_unmultiplied([k.szel, k.mag], &k.rgba);
                    return Ok(Some(Kepes::Vaszon(Box::new(Vaszon::uj(Tartalom::Kep(k, None))))));
                }
            }
            Err("nincs benne előnézeti kép".into())
        }
        _ => Ok(windows(p)),
    }
}

/// Az internetről jött fájlt az Intéző sem mutatja magától.
fn internetes(p: &Path) -> bool {
    std::fs::read(zipek::adatfolyam(&win::hosszu(p))).is_ok_and(|b| {
        let s = String::from_utf8_lossy(&b).replace(' ', "");
        s.contains("ZoneId=3") || s.contains("ZoneId=4")
    })
}

pub struct Nezo {
    kepes: Option<Kepes>,
    /// Most a kép látszik, nem a szöveg vagy a hexa.
    pub kepben: bool,
    kephiba: Option<String>,    pub ut: PathBuf,
    fajl: File,
    meret: u64,
    sorok: Vec<String>,
    kodolas: &'static str,
    csonka: bool,
    pub hexa: bool,
    felso: usize,
    ugrik: bool,
    lathato: usize,
    keres: String,
    kereso: bool,
    fokusz: bool,
    talalat: Option<usize>,
    nincs: bool,
}

fn szoveg(b: &[u8]) -> (String, &'static str) {
    let u16_ = |b: &[u8], le: bool| {
        let v: Vec<u16> = b.chunks_exact(2).map(|p| if le { u16::from_le_bytes([p[0], p[1]]) } else { u16::from_be_bytes([p[0], p[1]]) }).collect();
        String::from_utf16_lossy(&v)
    };
    match b {
        [0xFF, 0xFE, r @ ..] => return (u16_(r, true), "UTF-16"),
        [0xFE, 0xFF, r @ ..] => return (u16_(r, false), "UTF-16 BE"),
        [0xEF, 0xBB, 0xBF, r @ ..] => return (String::from_utf8_lossy(r).into(), "UTF-8"),
        _ => {}
    }
    match std::str::from_utf8(b) {
        Ok(s) => (s.into(), "UTF-8"),
        // A levágott utolsó betű nem jelent más kódolást.
        Err(e) if e.error_len().is_none() => (String::from_utf8_lossy(b).into(), "UTF-8"),
        Err(_) => (win::kodlapbol(b, 1250), "ANSI 1250"),
    }
}

impl Nezo {
    pub fn nyit(p: &Path) -> Result<Nezo, String> {
        let h = |e: std::io::Error| muvelet::hiba_szoveg(&e);
        let mut f = File::open(win::hosszu(p)).map_err(h)?;
        let meret = f.metadata().map_err(h)?.len();
        let mut b = vec![];
        (&mut f).take(KORLAT).read_to_end(&mut b).map_err(h)?;
        let bom = b.starts_with(&[0xFF, 0xFE]) || b.starts_with(&[0xFE, 0xFF]);
        let hexa = !bom && b[..b.len().min(65536)].contains(&0);
        let (s, kodolas) = szoveg(&b);
        let mut sorok = vec![];
        for l in s.lines() {
            let l = l.replace('\t', "    ").replace(|c: char| c < ' ', "·");
            if l.chars().count() <= SOR {
                sorok.push(l);
            } else {
                let c: Vec<char> = l.chars().collect();
                sorok.extend(c.chunks(SOR).map(|d| d.iter().collect::<String>()));
            }
        }
        let (kepes, kephiba) = match kepes(p) {
            Ok(k) => (k, None),
            Err(e) => (None, Some(e)),
        };
        Ok(Nezo {
            kepben: kepes.is_some(), kepes, kephiba,            ut: p.into(), fajl: f, meret, sorok, kodolas, csonka: meret > KORLAT, hexa, felso: 0, ugrik: false,
            lathato: 20, keres: String::new(), kereso: false, fokusz: false, talalat: None, nincs: false,
        })
    }

    fn sorszam(&self) -> usize {
        if self.hexa { self.meret.div_ceil(16) as usize } else { self.sorok.len() }
    }

    fn hexasor(&mut self, i: usize) -> String {
        let mut b = [0u8; 16];
        let mut n = 0;
        if self.fajl.seek(SeekFrom::Start(i as u64 * 16)).is_ok() {
            while let Ok(k) = self.fajl.read(&mut b[n..]) {
                if k == 0 {
                    break;
                }
                n += k;
            }
        }
        let h: String = (0..16).map(|j| if j < n { format!("{:02X} ", b[j]) } else { "   ".into() } + if j == 7 { " " } else { "" }).collect();
        let s: String = b[..n].iter().map(|c| if (32..127).contains(c) { *c as char } else { '.' }).collect();
        format!("{:010X}  {h} {s}", i * 16)
    }

    pub fn kereso_nyitva(&self) -> bool {
        self.kereso
    }

    fn kovetkezo(&mut self) {
        let k = self.keres.to_lowercase();
        if k.is_empty() || self.hexa {
            return;
        }
        let n = self.sorok.len();
        let elso = self.talalat.map_or(self.felso, |t| t + 1);
        let t = (0..n).map(|i| (elso + i) % n).find(|i| self.sorok[*i].to_lowercase().contains(&k));
        self.nincs = t.is_none();
        self.talalat = t;
        if let Some(t) = t {
            self.felso = t.saturating_sub(self.lathato / 3);
            self.ugrik = true;
        }
    }

    /// Hamis: be kell zárni.
    pub fn bill(&mut self, k: Key, m: egui::Modifiers) -> bool {
        if self.kepben {
            match k {
                Key::Escape | Key::Q => return false,
                Key::H => (self.hexa, self.kepben) = (true, false),
                Key::Enter => {
                    if let Some(Kepes::Windows { mehet, .. }) = &mut self.kepes {
                        *mehet = true;
                    }
                }
                _ => {
                    if let Some(Kepes::Vaszon(v)) = &mut self.kepes {
                        v.bill(k);
                    }
                }
            }
            return true;
        }
        let vege = self.sorszam().saturating_sub(self.lathato);
        let uj = match k {
            Key::K => {
                self.kepben = self.kepes.is_some();
                return true;
            }
            Key::Escape | Key::Q => return false,
            Key::H => {
                self.felso = 0;
                self.hexa = !self.hexa;
                0
            }
            Key::F if m.command => {
                self.kereso = true;
                self.fokusz = true;
                return true;
            }
            Key::F7 => {
                self.kereso = true;
                self.fokusz = true;
                return true;
            }
            Key::F3 => {
                self.kovetkezo();
                return true;
            }
            Key::ArrowUp => self.felso.saturating_sub(1),
            Key::ArrowDown => self.felso + 1,
            Key::PageUp => self.felso.saturating_sub(self.lathato),
            Key::PageDown | Key::Space => self.felso + self.lathato,
            Key::Home => 0,
            Key::End => vege,
            _ => return true,
        };
        self.felso = uj.min(vege);
        self.ugrik = true;
        true
    }

    /// Hamis: be kell zárni.
    pub fn ui(&mut self, ui: &mut egui::Ui, hwnd: isize, takar: bool) -> bool {
        let mut marad = true;
        egui::Panel::top("nezo_fej").show(ui, |ui| {
            ui.horizontal(|ui| {
                if ui.button("Bezárás (Esc)").clicked() {
                    marad = false;
                }
                if self.kepes.is_some() && ui.selectable_label(self.kepben, "Kép (K)").clicked() {
                    self.kepben = true;
                    self.kereso = false;
                }
                let kep = self.kepben;
                if ui.selectable_label(!kep && !self.hexa, "Szöveg").clicked() {
                    self.kepben = false;
                    if self.hexa {
                        self.bill(Key::H, Default::default());
                    }
                }
                if ui.selectable_label(!kep && self.hexa, "Hexa (H)").clicked() {
                    self.kepben = false;
                    if !self.hexa {
                        self.bill(Key::H, Default::default());
                    }
                }
                if self.kepben {
                    ui.label(RichText::new(self.kepes_leiras()).weak());
                    return;
                }
                if let Some(h) = &self.kephiba {
                    ui.colored_label(ui.visuals().warn_fg_color, format!("Képként nem látszik: {h}."));
                }
                if !self.hexa && ui.button("Keresés (Ctrl+F)").clicked() {
                    self.kereso = true;
                    self.fokusz = true;
                }
                if self.kereso && !self.hexa {
                    let r = ui.add(egui::TextEdit::singleline(&mut self.keres).desired_width(180.0));
                    if self.fokusz {
                        r.request_focus();
                        self.fokusz = false;
                    }
                    if r.changed() {
                        self.talalat = None;
                        self.nincs = false;
                    }
                    let (e, x) = ui.input(|i| (i.key_pressed(Key::Enter), i.key_pressed(Key::Escape)));
                    if e {
                        self.kovetkezo();
                    }
                    if e || x {
                        self.kereso = false;
                    }
                }
                if self.nincs {
                    ui.label("Nincs találat.");
                }
                let mut s = fajl::meret(self.meret);
                if !self.hexa {
                    s += &format!(" · {}", self.kodolas);
                    if self.csonka {
                        s += " · csak az első 16 MB látszik";
                    }
                }
                ui.label(RichText::new(s).weak());
            });
        });
        if self.kepben {
            return marad & self.kep_ui(ui, hwnd, takar);
        }
        if let Some(Kepes::Windows { e: Some(e), .. }) = &mut self.kepes {
            e.hely(None);
        }
        let font = FontId::monospace(14.0);
        egui::CentralPanel::default().show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            let mag = 18.0;
            self.lathato = ((ui.available_height() / mag) as usize).max(1);
            let mut a = ScrollArea::both().auto_shrink(false).id_salt(("nezo", self.hexa));
            if self.ugrik {
                a = a.vertical_scroll_offset(self.felso as f32 * mag);
                self.ugrik = false;
            }
            let szin = ui.visuals().text_color();
            let o = a.show_rows(ui, mag, self.sorszam(), |ui, r| {
                for i in r {
                    let s = if self.hexa { self.hexasor(i) } else { self.sorok[i].clone() };
                    let g = ui.painter().layout_no_wrap(s, font.clone(), szin);
                    let (h, _) = ui.allocate_exact_size(egui::vec2(g.size().x.max(50.0), mag), egui::Sense::hover());
                    if self.talalat == Some(i) && !self.hexa {
                        ui.painter().rect_filled(h, 0.0, Color32::from_rgba_unmultiplied(230, 170, 0, 90));
                    }
                    ui.painter().galley(h.min, g, szin);
                }
            });
            self.felso = (o.state.clamped_offset().y / mag).round() as usize;
        });
        marad
    }

    fn kepes_leiras(&self) -> String {
        let m = fajl::meret(self.meret);
        match &self.kepes {
            Some(Kepes::Vaszon(v)) => match &v.t {
                Tartalom::Kep(..) => format!("{m} · a fájlba mentett előnézeti kép, többnyire csak az első oldal"),
                Tartalom::Rajz(d) => {
                    let mut s = format!("{m} · görgő: nagyítás, húzás: mozgatás, dupla kattintás: egészben");
                    if d.csonka {
                        s += " · túl nagy, csak egy része látszik";
                    }
                    if !d.kimaradt.is_empty() {
                        s += &format!(" · kimaradt: {}", d.kimaradt.iter().map(|(t, n)| format!("{n} {t}")).collect::<Vec<_>>().join(", "));
                    }
                    s
                }
            },
            _ => m,
        }
    }

    /// Hamis: be kell zárni. 	akar: kérdés van a képernyőn, a beágyazott ablak nem lehet fölötte.
    fn kep_ui(&mut self, ui: &mut egui::Ui, hwnd: isize, takar: bool) -> bool {
        let mut marad = true;
        let keret = egui::Frame::NONE.fill(ui.visuals().panel_fill);
        egui::CentralPanel::default().frame(keret).show(ui, |ui| match &mut self.kepes {
            Some(Kepes::Vaszon(v)) => v.ui(ui),
            Some(Kepes::Windows { ut, id, e, mehet }) => {
                let r = ui.max_rect();
                let k = ui.ctx().pixels_per_point();
                let hely = Some(((r.left() * k).round() as i32, (r.top() * k).round() as i32, (r.width() * k).round() as i32, (r.height() * k).round() as i32));
                let uzen = |ui: &mut egui::Ui, s: String| ui.vertical_centered(|ui| {
                    ui.add_space(r.height() * 0.35);
                    ui.label(s);
                });
                if !*mehet {
                    uzen(ui, "Ez a fájl az internetről jött. Csak akkor nyisd meg, ha megbízol a forrásában.".into());
                    ui.vertical_centered(|ui| *mehet = ui.button("Megjelenítés").clicked());
                    return;
                }
                if e.is_none() && hwnd != 0 {
                    *e = Some(Elonezet::uj(ut, *id, hwnd, hely, ui.ctx().clone()));
                }
                let Some(e) = e else { return };
                let a = e.allapot.lock().unwrap().clone();
                match a {
                    Allapot::Tolt => {
                        uzen(ui, "Betöltés…".into());
                        ui.ctx().request_repaint_after(std::time::Duration::from_millis(100));
                    }
                    Allapot::Kesz => {}
                    Allapot::Bezar => marad = false,
                    Allapot::Hiba(h) => {
                        uzen(ui, format!("A Windows előnézete ezt a fájlt nem tudta megmutatni: {h}\nEnterrel a listából a saját programjában nyílik meg."));
                    }
                }
                e.hely(if takar { None } else { hely });
            }
            None => {}
        });
        marad
    }

    #[cfg(test)]
    pub fn proba(&self) -> (&[String], &'static str) {
        (&self.sorok, self.kodolas)
    }
}
