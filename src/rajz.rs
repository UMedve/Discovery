//! A felület kirajzolása.

use crate::app::{Ablak, App, Ful, Hely, Jobb};
use crate::beall::{Beall, Ikonok, Tema};
use crate::beall_ablak;
use crate::fajl::{self, Rend};
use crate::muvelet::Valasz;
use crate::win;
use eframe::egui::{
    self, Align, Align2, Button, Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Key, Layout, Modal, Rect,
    RichText, ScrollArea, Sense, Stroke, StrokeKind, TextEdit, Ui, UiBuilder, pos2, vec2,
};
use std::path::PathBuf;
use std::sync::atomic::Ordering::Relaxed;
use std::time::Duration;

const NEV: &str = concat!("Discovery ", env!("CARGO_PKG_VERSION"));

struct Szinek {
    hatter: Color32,
    szoveg: Color32,
    kurzor: Color32,
    kijelolt: Color32,
    halvany: Color32,
    cim: Color32,
    cim_tetlen: Color32,
    cim_szoveg: Color32,
}

fn szinek(sotet: bool, b: &Beall) -> Szinek {
    let c = Color32::from_rgb;
    let (cim, cim_tetlen, cim_szoveg) = if sotet {
        (c(38, 84, 128), c(52, 58, 66), Color32::WHITE)
    } else {
        (c(153, 180, 209), c(200, 210, 221), Color32::BLACK)
    };
    let (hatter, szoveg, kurzor, kijelolt, halvany) = if b.sajat_szin {
        let s = b.szin.map(|s| c(s[0], s[1], s[2]));
        (s[0], s[1], s[2], s[3], s[1].lerp_to_gamma(s[0], 0.35))
    } else if b.zold {
        (c(0, 64, 60), Color32::WHITE, c(0, 82, 112), c(255, 208, 64), c(160, 190, 187))
    } else if sotet {
        (c(27, 29, 32), c(225, 227, 230), c(40, 72, 108), c(255, 200, 70), c(135, 140, 147))
    } else {
        (Color32::WHITE, Color32::BLACK, c(204, 228, 247), c(190, 20, 20), c(110, 115, 122))
    };
    Szinek { hatter, szoveg, kurzor, kijelolt, halvany, cim, cim_tetlen, cim_szoveg }
}

/// A fájllista külön betűcsaládja.
fn lista_csalad() -> FontFamily {
    FontFamily::Name("lista".into())
}

pub fn betuk(ctx: &egui::Context, b: &Beall) {
    let mut f = FontDefinitions::default();
    let mut tesz = |nev: &str, cs: FontFamily, alap: Vec<String>| {
        let l = f.families.entry(cs).or_insert(alap);
        let Some((_, ut)) = win::betutipusok().iter().find(|x| x.0 == nev) else { return };
        // Hibás betűfájltól a kirajzolás leállna, ezért csak az ismert fejlécű jöhet.
        if let Ok(b) = std::fs::read(ut)
            && [&[0u8, 1, 0, 0][..], b"true", b"OTTO", b"ttcf"].iter().any(|j| b.starts_with(j))
        {
            f.font_data.insert(nev.into(), FontData::from_owned(b).into());
            l.insert(0, nev.into());
        }
    };
    let alap = FontDefinitions::default().families[&FontFamily::Proportional].clone();
    tesz(&b.fo_betu, FontFamily::Proportional, vec![]);
    tesz("Consolas", FontFamily::Monospace, vec![]);
    tesz(&b.lista_betu, lista_csalad(), alap);
    ctx.set_fonts(f);
    let m = b.fo_meret;
    // Egy képkocka egyszer fusson: másodszorra ugyanaz a kattintás visszavonná a kijelölést.
    ctx.options_mut(|o| o.max_passes = std::num::NonZeroUsize::MIN);
    ctx.all_styles_mut(|s| {
        for (k, t) in s.text_styles.iter_mut() {
            t.size = if *k == egui::TextStyle::Heading { m * 1.4 } else { m };
        }
        s.spacing.item_spacing = vec2(6.0, 4.0);
        s.spacing.button_padding = vec2(7.0, 3.0);
        s.interaction.selectable_labels = false;
    });
}

enum Tett {
    Aktiv(usize),
    Kurzor(usize, usize),
    Belep,
    Jelol(usize, String),
    Tartomany(usize, usize),
    Lep(usize, Hely),
    Resz(usize, String),
    Gyoker(usize),
    Fel(usize),
    Ugras(usize),
    Rendez(usize, Rend),
    Ful(usize, usize),
    FulBezar(usize, usize),
    UjFul(usize),
    Kedvenc(usize),
    Bill(Key, egui::Modifiers),
    Utat,
    Intezo,
}

impl eframe::App for App {
    fn raw_input_hook(&mut self, ctx: &egui::Context, raw: &mut egui::RawInput) {
        self.bemenet(ctx, raw);
    }

    fn ui(&mut self, ui: &mut Ui, _: &mut eframe::Frame) {
        self.kep(ui);
    }

    fn on_exit(&mut self, _: Option<&eframe::glow::Context>) {
        self.ment();
    }
}

impl App {
    pub fn kep(&mut self, ui: &mut Ui) {
        self.uzenetek();
        self.billentyuk();
        let ctx = ui.ctx().clone();
        ui.painter().rect_filled(ui.max_rect(), 0.0, ui.visuals().panel_fill);
        let tema = match self.b.tema {
            Tema::Rendszer => egui::ThemePreference::System,
            Tema::Vilagos => egui::ThemePreference::Light,
            Tema::Sotet => egui::ThemePreference::Dark,
        };
        if ctx.options(|o| o.theme_preference) != tema {
            ctx.set_theme(tema);
        }
        ctx.input(|i| {
            let v = i.viewport();
            self.b.teljes = v.maximized.unwrap_or(false);
            if !self.b.teljes && v.minimized != Some(true)
                && let Some(r) = v.inner_rect
                && r.width() > 300.0
            {
                self.b.meret = [r.width().round(), r.height().round()];
            }
        });
        if ctx.input(|i| i.viewport().close_requested()) && self.sor.fut() && !self.kilephet {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            self.nyit(Ablak::Kilepes);
        }
        self.bedobott(&ctx);
        if self.sor.fut() {
            ctx.request_repaint_after(Duration::from_millis(100));
        }
        if let Some(mut n) = self.nezo.take() {
            let cim = format!("{} – {NEV}", win::rovid(&n.ut).display());
            self.cimet_ad(&ctx, cim);
            if n.ui(ui, self.hwnd, self.ablak.is_some() || self.kerdes.is_some()) {
                self.nezo = Some(n);
            }
        } else {
            self.cimet_ad(&ctx, NEV.into());
            self.fo(ui);
        }
        self.ablakok(&ctx);
    }

    /// Csak változáskor: az ablakparancs mindig új képkockát kér.
    fn cimet_ad(&mut self, ctx: &egui::Context, cim: String) {
        if self.ablakcim != cim {
            ctx.send_viewport_cmd(egui::ViewportCommand::Title(cim.clone()));
            self.ablakcim = cim;
        }
    }

    /// Az Intézőből idehúzott fájlok: ugyanaz a kérdés, mint az F5-nél.
    fn bedobott(&mut self, ctx: &egui::Context) {
        let v: Vec<PathBuf> = ctx.input(|i| i.raw.dropped_files.iter().map(|f| f.path().to_path_buf()).filter(|p| p.is_absolute()).collect());
        if v.is_empty() || self.ablak.is_some() || self.kerdes.is_some() || self.nezo.is_some() {
            return;
        }
        if let Hely::Mappa(cel) = self.panelek[self.aktiv].ful().hely.clone() {
            let alap = v[0].parent().unwrap_or(&v[0]).to_path_buf();
            self.masol_ablak(v, alap, cel, false);
        }
    }

    fn fo(&mut self, ui: &mut Ui) {
        let mut t: Vec<Tett> = vec![];
        let nincs = egui::Modifiers::NONE;
        egui::Panel::top("menu").show(ui, |ui| {
            egui::MenuBar::new().ui(ui, |ui| {
                self.menu(ui, &mut t);
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| ui.weak(NEV));
            });
        });
        if self.b.fgombok {
        egui::Panel::bottom("fsor").show(ui, |ui| {
            let sz = (ui.available_width() - 6.0 * ui.spacing().item_spacing.x) / 7.0;
            ui.horizontal(|ui| {
                // Az egérrel megnyomott gombra is hat a Ctrl, a Shift és az Alt, mint a billentyűre.
                let mo = ui.input(|i| i.modifiers);
                let n = |sima, ctrl| if mo.ctrl { ctrl } else { sima };
                for (k, n) in [
                    (Key::F3, "F3 Nézőke"), (Key::F4, "F4 Szerkesztés"), (Key::F5, n("F5 Másolás", "F5 Tömörít, másol")), (Key::F6, n("F6 Áthelyezés", "F6 Tömörít, áthelyez")),
                    (Key::F7, "F7 Új mappa"), (Key::F8, n("F8 Törlés", "F8 Végleges törlés")),
                ] {
                    if ui.add_sized([sz, 24.0], Button::new(n).frame_when_inactive(false)).clicked() {
                        t.push(Tett::Bill(k, if matches!(k, Key::F5 | Key::F6 | Key::F8) { mo } else { nincs }));
                    }
                }
                if ui.add_sized([sz, 24.0], Button::new("Alt+F4 Kilépés").frame_when_inactive(false)).clicked() {
                    t.push(Tett::Bill(Key::F4, egui::Modifiers::ALT));
                }
            });
        });
        }
        if self.b.parancssor || self.parancs_kell || self.parancs_fokusz || !self.parancs.is_empty() {
            egui::Panel::bottom("parancs").show(ui, |ui| self.parancssor(ui));
        }
        let most = self.sor.most.lock().unwrap().clone();
        if let Some((cim, h)) = most {
            egui::Panel::bottom("haladas").show(ui, |ui| {
                ui.horizontal(|ui| {
                    let (b, o) = (h.bajt.load(Relaxed), h.ossz_bajt.load(Relaxed));
                    let hatra = self.sor.hatra.load(Relaxed).saturating_sub(1);
                    ui.strong(cim);
                    if ui.button("Megszakítás").clicked() {
                        h.megse.store(true, Relaxed);
                    }
                    let mut s = if o > 0 { format!("{} / {}", fajl::meret(b.min(o)), fajl::meret(o)) } else { fajl::meret(b) };
                    if h.ossz_db.load(Relaxed) > 0 {
                        s += &format!(" · {} / {} fájl", h.db.load(Relaxed), h.ossz_db.load(Relaxed));
                    }
                    if hatra > 0 {
                        s += &format!(" · még {hatra} művelet vár");
                    }
                    ui.add(egui::ProgressBar::new(if o > 0 { b as f32 / o as f32 } else { 0.0 }).desired_width(200.0).show_percentage());
                    ui.label(s);
                    let m = h.most.lock().unwrap().clone();
                    ui.add(egui::Label::new(RichText::new(m).weak()).truncate());
                });
            });
        } else if !self.uzenet.is_empty() {
            egui::Panel::bottom("uzenet").show(ui, |ui| {
                ui.horizontal(|ui| {
                    if ui.small_button("×").clicked() {
                        self.uzenet.clear();
                    }
                    ui.add(egui::Label::new(self.uzenet.as_str()).truncate());
                });
            });
        }

        let r = ui.available_rect_before_wrap();
        let x = (r.left() + r.width() * self.b.arany).round();
        let koz = Rect::from_x_y_ranges(x - 3.0..=x + 3.0, r.y_range());
        let h = ui.interact(koz, ui.scope_id().with("elvalaszto"), Sense::click_and_drag());
        if h.hovered() || h.dragged() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
        }
        if h.double_clicked() {
            self.b.arany = 0.5;
        } else if h.dragged()
            && let Some(p) = h.interact_pointer_pos()
        {
            self.b.arany = ((p.x - r.left()) / r.width()).clamp(0.15, 0.85);
        }
        for (i, r) in [Rect::from_min_max(r.min, pos2(x - 3.0, r.bottom())), Rect::from_min_max(pos2(x + 3.0, r.top()), r.max)].into_iter().enumerate() {
            ui.scope_builder(UiBuilder::new().max_rect(r).id_salt(("panel", i)), |ui| {
                ui.set_clip_rect(r);
                // Bárhová kattintva a panelen, az lesz az aktív; a fejlécre és a gombokra is.
                if ui.rect_contains_pointer(r) && ui.input(|i| i.pointer.any_pressed()) {
                    t.push(Tett::Aktiv(i));
                }
                self.panel(ui, i, &mut t);
            });
        }
        for t in t {
            self.tett(t);
        }
    }

    fn tett(&mut self, t: Tett) {
        match t {
            Tett::Aktiv(i) => {
                if self.aktiv != i {
                    self.valt();
                }
            }
            Tett::Kurzor(i, k) => {
                self.gyors.clear();
                self.aktiv = i;
                self.panelek[i].ful_mut().kurzor = k;
            }
            Tett::Belep => self.belep(),
            Tett::Jelol(i, n) => {
                let f = self.panelek[i].ful_mut();
                if !f.kijelolt.remove(&n) {
                    f.kijelolt.insert(n);
                }
            }
            Tett::Tartomany(i, k) => {
                let f = self.panelek[i].ful_mut();
                let (a, b) = (f.kurzor.min(k), f.kurzor.max(k));
                let v: Vec<String> = f.elemek[a..=b].iter().filter(|e| !e.szulo()).map(|e| e.nev.clone()).collect();
                f.kijelolt.extend(v);
                f.kurzor = k;
                self.aktiv = i;
            }
            Tett::Lep(i, h) => {
                self.aktiv = i;
                self.megy(i, h, None);
            }
            Tett::Resz(i, u) => self.reszre(i, &u),
            Tett::Gyoker(i) => self.gyokerbe(i),
            Tett::Fel(i) => self.fel(i),
            Tett::Ugras(i) => {
                self.aktiv = i;
                self.bill(Key::L, egui::Modifiers::CTRL);
            }
            Tett::Rendez(i, r) => self.rendez(i, r),
            Tett::Ful(i, f) => {
                self.aktiv = i;
                self.fulre(i, f);
            }
            Tett::FulBezar(i, f) => self.ful_bezar(i, f),
            Tett::UjFul(i) => {
                self.aktiv = i;
                self.uj_ful(i);
            }
            Tett::Kedvenc(i) => {
                self.aktiv = i;
                self.nyit(Ablak::Kedvencek { ix: 0 });
            }
            Tett::Bill(k, m) => self.bill(k, m),
            Tett::Utat => self.utat_masol(),
            Tett::Intezo => {
                let f = self.panelek[self.aktiv].ful();
                match (&f.hely, f.akt()) {
                    (Hely::Mappa(p), Some(e)) if !e.szulo() => win::intezoben(&p.join(&e.nev)),
                    (h, _) => {
                        let _ = win::megnyit(&h.mappa(), None);
                    }
                }
            }
        }
    }

    fn menu(&mut self, ui: &mut Ui, t: &mut Vec<Tett>) {
        const N: egui::Modifiers = egui::Modifiers::NONE;
        const C: egui::Modifiers = egui::Modifiers::CTRL;
        const A: egui::Modifiers = egui::Modifiers::ALT;
        const S: egui::Modifiers = egui::Modifiers::SHIFT;
        type Pont = (&'static str, &'static str, Key, egui::Modifiers);
        let mut lista = |ui: &mut Ui, cim: &str, p: &[Pont]| {
            ui.menu_button(cim, |ui| {
                for (n, b, k, m) in p {
                    if ui.add(Button::new(*n).shortcut_text(*b)).clicked() {
                        t.push(Tett::Bill(*k, *m));
                        ui.close();
                    }
                }
            });
        };
        lista(ui, "Fájl", &[
            ("Átnevezés…", "Shift+F6", Key::F6, S), ("Becsomagolás…", "Alt+F5", Key::F5, A), ("Tömörítve áthelyezés…", "Ctrl+F6", Key::F6, C), ("Kicsomagolás…", "Alt+F9", Key::F9, A),
            ("Végleges törlés…", "Ctrl+F8", Key::F8, C),
            ("Mappa mérete", "Szóköz", Key::Space, N), ("Tulajdonságok", "Alt+Enter", Key::Enter, A), ("Kilépés", "Alt+F4", Key::F4, A),
        ]);
        ui.menu_button("Kijelölés", |ui| {
            for (n, b, x) in [("Minta kijelölése…", "Num +", "+"), ("Minta levétele…", "Num -", "-"), ("Megfordítás", "Num *", "*")] {
                if ui.add(Button::new(n).shortcut_text(b)).clicked() {
                    self.minta(x);
                    ui.close();
                }
            }
            if ui.add(Button::new("Mind").shortcut_text("Ctrl+A")).clicked() {
                self.bill(Key::A, C);
                ui.close();
            }
        });
        let mut lista = |ui: &mut Ui, cim: &str, p: &[Pont]| {
            ui.menu_button(cim, |ui| {
                for (n, b, k, m) in p {
                    if ui.add(Button::new(*n).shortcut_text(*b)).clicked() {
                        t.push(Tett::Bill(*k, *m));
                        ui.close();
                    }
                }
            });
        };
        lista(ui, "Parancsok", &[
            ("GitHub…", "Ctrl+G", Key::G, C), ("Kedvenc mappák…", "Ctrl+D", Key::D, C), ("Ugrás ide…", "Ctrl+L", Key::L, C), ("Vissza", "Alt+←", Key::ArrowLeft, A),
            ("Új fül", "Ctrl+T", Key::T, C), ("Fül bezárása", "Ctrl+W", Key::W, C), ("Panelek cseréje", "Ctrl+U", Key::U, C),
            ("Frissítés", "Ctrl+R", Key::R, C),
        ]);
        ui.menu_button("Nézet", |ui| {
            for (n, v) in [("Mint a Windows", Tema::Rendszer), ("Világos", Tema::Vilagos), ("Sötét", Tema::Sotet)] {
                if ui.radio(self.b.tema == v, n).clicked() {
                    self.b.tema = v;
                    ui.close();
                }
            }
            ui.separator();
            ui.checkbox(&mut self.b.zold, "Zöld lista");
            let mut v = self.b.rejtett;
            if ui.checkbox(&mut v, "Rejtett és rendszerfájlok (Ctrl+H)").changed() {
                self.bill(Key::H, C);
            }
            ui.separator();
            ui.horizontal(|ui| {
                ui.label("Betűméret");
                if ui.button("−").clicked() {
                    self.b.betu = (self.b.betu - 1.0).max(10.0);
                }
                ui.label(format!("{:.0}", self.b.betu));
                if ui.button("+").clicked() {
                    self.b.betu = (self.b.betu + 1.0).min(24.0);
                }
            });
        });
        if ui.button("Beállítások").clicked() {
            let b = Box::new(self.b.clone());
            self.nyit(Ablak::Beallitas { lap: 0, b });
        }
        if ui.button("Súgó").clicked() {
            self.nyit(Ablak::Sugo);
        }
    }

    fn minta(&mut self, x: &str) {
        self.gyors.clear();
        self.szoveg(x);
    }

    fn parancssor(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            let h = self.panelek[self.aktiv].ful().hely.mappa().display().to_string();
            let g = ui.painter().layout_no_wrap(format!("{h}>"), FontId::proportional(13.0), ui.visuals().text_color());
            let sz = g.size().x.min(ui.available_width() * 0.45);
            ui.add_sized([sz, 20.0], egui::Label::new(format!("{h}>")).truncate());
            let r = ui.add(TextEdit::singleline(&mut self.parancs).desired_width(f32::INFINITY).hint_text("Parancs (Ctrl+E), pl. cd D:\\Mentes vagy dir"));
            if std::mem::take(&mut self.parancs_kell) {
                r.request_focus();
                self.gyors.clear();
            }
            if r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                self.parancsot_futtat();
            }
            self.parancs_fokusz = r.has_focus() || ui.memory(|m| m.has_focus(r.id));
        });
    }

    fn panel(&mut self, ui: &mut Ui, i: usize, t: &mut Vec<Tett>) {
        let sz = szinek(ui.visuals().dark_mode, &self.b);
        let aktiv = self.aktiv == i;
        ui.spacing_mut().item_spacing.y = 2.0;
        let hely = self.panelek[i].ful().hely.clone();
        let itt = win::melyik(&self.meghajtok, &hely.mappa());

        // Meghajtók
        if self.b.m_gombok {
            ui.horizontal_wrapped(|ui| {
                for (j, m) in self.meghajtok.iter().enumerate() {
                    let jel = if m.felho() { m.cimke.clone() } else { m.betu.to_lowercase().to_string() + if m.halozati { "·" } else { "" } };
                    let r = ui.add(Button::selectable(itt == Some(j), jel).min_size(vec2(26.0, 20.0)));
                    if r.on_hover_text(m.nev()).clicked() {
                        t.push(Tett::Lep(i, Hely::Mappa(m.ut.clone())));
                    }
                }
            });
        }
        ui.horizontal(|ui| {
            if self.b.m_lista {
                let nev = itt.map_or("…".into(), |j| self.meghajtok[j].nev());
                egui::ComboBox::from_id_salt(("meghajto", i)).width(130.0).height(400.0).selected_text(nev).show_ui(ui, |ui| {
                    for (j, m) in self.meghajtok.iter().enumerate() {
                        if ui.selectable_label(itt == Some(j), m.nev()).clicked() {
                            t.push(Tett::Lep(i, Hely::Mappa(m.ut.clone())));
                        }
                    }
                });
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui.button("+").on_hover_text("Új fül (Ctrl+T)").clicked() {
                    t.push(Tett::UjFul(i));
                }
                ui.menu_button("▼", |ui| {
                    let mut volt: Vec<&Hely> = vec![];
                    for h in self.panelek[i].ful().vissza.iter().rev() {
                        if volt.len() < 15 && !volt.contains(&h) {
                            volt.push(h);
                            if ui.button(h.szoveg()).clicked() {
                                t.push(Tett::Lep(i, h.clone()));
                                ui.close();
                            }
                        }
                    }
                    if volt.is_empty() {
                        ui.weak("Még nincs előzmény.");
                    }
                })
                .response
                .on_hover_text("Előzmények");
                if ui.button("*").on_hover_text("Kedvenc mappák (Ctrl+D)").clicked() {
                    t.push(Tett::Kedvenc(i));
                }
                if ui.button("..").on_hover_text("Egy szinttel feljebb (Backspace)").clicked() {
                    t.push(Tett::Fel(i));
                }
                if ui.button("\\").on_hover_text("A meghajtó gyökere (Ctrl+\\)").clicked() {
                    t.push(Tett::Gyoker(i));
                }
                if let Some((s, o)) = self.panelek[i].ful().szabad {
                    let hosszu = format!("{} k a(z) {} k-ból szabad", fajl::szam(s / 1024), fajl::szam(o / 1024));
                    let fer = ui.painter().layout_no_wrap(hosszu.clone(), FontId::proportional(self.b.fo_meret), Color32::WHITE).size().x < ui.available_width();
                    let r = ui.add(egui::Label::new(RichText::new(if fer { hosszu.clone() } else { format!("{} szabad", fajl::meret(s)) }).weak()).truncate());
                    r.on_hover_text(hosszu);
                }
            });
        });

        // Fülek
        if self.b.ful_mindig || self.panelek[i].fulek.len() > 1 {
            ui.horizontal_wrapped(|ui| {
                for (j, f) in self.panelek[i].fulek.iter().enumerate() {
                    let r = ui.selectable_label(j == self.panelek[i].aktiv, f.hely.cim()).on_hover_text(f.hely.szoveg());
                    if r.middle_clicked() {
                        t.push(Tett::FulBezar(i, j));
                    } else if r.clicked() {
                        t.push(Tett::Ful(i, j));
                    }
                }
            });
        }

        // Út
        if self.b.ut_sor {
            let (r, h) = ui.allocate_exact_size(vec2(ui.available_width(), 21.0), Sense::click());
            ui.painter().rect_filled(r, 0.0, if aktiv { sz.cim } else { sz.cim_tetlen });
            let teljes: Vec<char> = hely.szoveg().chars().collect();
            let mut ut: String = teljes.iter().collect();
            // Hosszú útnál a vége a fontos.
            let font = FontId::proportional(13.5);
            let mut kimarad = 0;
            let mut g = ui.painter().layout_no_wrap(ut.clone(), font.clone(), sz.cim_szoveg);
            while g.size().x > r.width() - 14.0 && teljes.len() > kimarad + 8 {
                kimarad += 3;
                ut = format!("…{}", teljes[kimarad..].iter().collect::<String>());
                g = ui.painter().layout_no_wrap(ut.clone(), font.clone(), sz.cim_szoveg);
            }
            let bal = pos2(r.left() + 7.0, r.center().y - g.size().y / 2.0);
            // Melyik mappa nevén áll az egér; az utolsó a mostani, oda nem kell lépni.
            let resz = h.hover_pos().filter(|p| p.x >= bal.x && p.x < bal.x + g.size().x).and_then(|p| {
                let k: usize = g.cursor_from_pos(p - bal).index.into();
                let k = if kimarad > 0 { (k + kimarad).saturating_sub(1).max(kimarad) } else { k };
                let v = (k..teljes.len()).find(|j| teljes[*j] == '\\')?;
                (v + 1 < teljes.len()).then_some(v)
            });
            if let Some(v) = resz {
                let e = teljes[..v].iter().rposition(|c| *c == '\\').map_or(0, |e| e + 1);
                let x = |k: usize| {
                    let k = if kimarad > 0 { (k + 1).saturating_sub(kimarad) } else { k };
                    bal.x + g.pos_from_cursor(egui::text::CCursor::new(k)).left()
                };
                ui.painter().hline(x(e)..=x(v), r.bottom() - 3.0, Stroke::new(1.0, sz.cim_szoveg));
                ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
            }
            ui.painter().galley(bal, g, sz.cim_szoveg);
            if h.clicked() {
                t.push(match resz {
                    Some(v) => Tett::Resz(i, teljes[..v].iter().collect()),
                    None => Tett::Ugras(i),
                });
            }
        }

        // Oszlopok: kiterjesztés, méret, dátum, attribútum; a név a maradék.
        let betu = FontId::new(self.b.betu, lista_csalad());
        let meret = |s: &str| ui.painter().layout_no_wrap(s.into(), betu.clone(), Color32::WHITE).size().x;
        let w = ui.available_width();
        const GORGO: f32 = 10.0;
        const NEV_MIN: f32 = 90.0;
        let auto = [meret("json") + 16.0, meret("13\u{a0}664\u{a0}018\u{a0}432") + 12.0, meret("2026.12.30 05:26") + 14.0, meret("-ahs") + 14.0];
        let mut o: [f32; 4] = std::array::from_fn(|j| match (self.b.oszlop_lat[j], self.b.oszlop[j]) {
            (false, _) => 0.0,
            (_, s) if s > 0.0 => s,
            _ => auto[j],
        });
        // Keskeny panelen a kevésbé fontosak maradnak el.
        for j in [3, 2, 0, 1] {
            if o.iter().sum::<f32>() + GORGO + NEV_MIN > w {
                o[j] = 0.0;
            }
        }
        let x0 = ui.cursor().left();
        // x[j]: a j. oszlop bal széle, x[4]: a jobb szél.
        let mut x = [x0 + w - GORGO; 5];
        for j in (0..4).rev() {
            x[j] = x[j + 1] - o[j];
        }
        if self.b.fejlec {
            let (r, _) = ui.allocate_exact_size(vec2(w, 21.0), Sense::hover());
            let (rend, csokk) = (self.panelek[i].rend, self.panelek[i].csokkeno);
            for (a, b, n, k) in [
                (r.left(), x[0], "Név", Some(Rend::Nev)), (x[0], x[1], "Kit.", Some(Rend::Kit)), (x[1], x[2], "Méret", Some(Rend::Meret)),
                (x[2], x[3], "Dátum", Some(Rend::Ido)), (x[3], x[4], "Attr.", None),
            ] {
                if b - a < 1.0 {
                    continue;
                }
                let c = Rect::from_min_max(pos2(a, r.top()), pos2(b, r.bottom()));
                let ez = k == Some(rend);
                let h = ui.interact(c, ui.scope_id().with(("fej", n)), Sense::click());
                if ez || (h.hovered() && k.is_some()) {
                    ui.painter().rect_filled(c, 0.0, sz.cim_tetlen);
                }
                let s = if ez { format!("{} {n}", if csokk { "↓" } else { "↑" }) } else { n.into() };
                let sc = if ez { sz.cim_szoveg } else { ui.visuals().text_color() };
                ui.painter().with_clip_rect(c).text(pos2(a + 6.0, c.center().y), Align2::LEFT_CENTER, s, FontId::proportional(13.0), sc);
                if h.clicked() && let Some(k) = k {
                    t.push(Tett::Rendez(i, k));
                }
                h.context_menu(|ui| {
                    for (j, n) in ["Kiterjesztés", "Méret", "Dátum", "Attribútum"].iter().enumerate() {
                        ui.checkbox(&mut self.b.oszlop_lat[j], *n);
                    }
                    ui.separator();
                    if ui.button("Automatikus szélesség").clicked() {
                        self.b.oszlop = [0.0; 4];
                        ui.close();
                    }
                });
            }
            // Húzható határok: a két szomszéd osztozik a helyen, a többi nem mozdul.
            let latszo: Vec<usize> = (0..4).filter(|j| o[*j] > 0.0).collect();
            for (n, &j) in latszo.iter().enumerate() {
                let bal = n.checked_sub(1).map(|n| latszo[n]);
                let c = Rect::from_x_y_ranges(x[j] - 4.0..=x[j] + 4.0, r.y_range());
                let h = ui.interact(c, ui.scope_id().with(("hatar", j)), Sense::click_and_drag());
                let el = h.hovered() || h.dragged();
                if el {
                    ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
                }
                ui.painter().vline(x[j], r.y_range().shrink(if el { 0.0 } else { 4.0 }), Stroke::new(if el { 2.0 } else { 1.0 }, sz.halvany));
                if h.double_clicked() {
                    self.b.oszlop[j] = 0.0;
                    if let Some(b) = bal {
                        self.b.oszlop[b] = 0.0;
                    }
                } else if h.dragged() && let Some(p) = h.interact_pointer_pos() {
                    let also = bal.map_or(NEV_MIN - (x[0] - r.left()), |b| 24.0 - o[b]).min(0.0);
                    let d = (p.x - x[j]).round().clamp(also, (o[j] - 24.0).max(0.0));
                    if d != 0.0 {
                        self.b.oszlop[j] = o[j] - d;
                        if let Some(b) = bal {
                            self.b.oszlop[b] = o[b] + d;
                        }
                    }
                }
                if h.drag_stopped() || h.double_clicked() {
                    self.ment();
                }
            }
        }

        // Lista
        let sor = self.sormagassag();
        let also = if self.b.osszesito { 22.0 } else { 0.0 };
        let lr = Rect::from_min_max(ui.cursor().min, pos2(ui.max_rect().right(), ui.max_rect().bottom() - also));
        ui.painter().rect_filled(lr, 0.0, sz.hatter);
        let hatter = ui.interact(lr, ui.scope_id().with("hatter"), Sense::click());
        if hatter.clicked() {
            t.push(Tett::Aktiv(i));
        }
        let gyors = aktiv && !self.gyors.is_empty();
        let App { panelek, ikonok, b, ikon_ker, jobb, .. } = self;
        let f = panelek[i].ful_mut();
        f.lathato = lr.height();
        let mut a = ScrollArea::vertical().auto_shrink(false).id_salt(("lista", i)).animated(false);
        let mut hova = None;
        if std::mem::take(&mut f.kurzorhoz) {
            let y = f.kurzor as f32 * sor;
            if y < f.gorget {
                hova = Some(y);
            } else if y + sor > f.gorget + f.lathato {
                hova = Some(y + sor - f.lathato);
            }
        }
        if let Some(y) = hova {
            a = a.vertical_scroll_offset(y);
        }
        ui.scope_builder(UiBuilder::new().max_rect(lr).id_salt("lista"), |ui| {
            ui.set_clip_rect(lr);
            ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
            let ki = a.show_rows(ui, sor, f.elemek.len(), |ui, tart| {
                for k in tart {
                    let e = &f.elemek[k];
                    let (_, rr) = ui.allocate_space(vec2(ui.available_width(), sor));
                    let r = ui.interact(rr, ui.scope_id().with(("sor", k)), Sense::click());
                    let p = ui.painter();
                    if k == f.kurzor {
                        if aktiv {
                            // A keret akkor is látszik, ha a kurzor színe a háttérével egyezik.
                            p.rect_filled(rr, 0.0, sz.kurzor);
                            p.rect_stroke(rr.shrink(0.5), 0.0, Stroke::new(1.0, sz.szoveg), StrokeKind::Inside);
                        } else if b.masik_kurzor {
                            p.rect_stroke(rr.shrink(0.5), 0.0, Stroke::new(1.0, sz.halvany), StrokeKind::Inside);
                        }
                    }
                    let kij = f.kijelolt.contains(&e.nev);
                    let halvany = b.halvany && e.rejtett();
                    let szin = if kij { sz.kijelolt } else if halvany { sz.halvany } else { sz.szoveg };
                    let y = rr.center().y;
                    let mut nev_x = rr.left() + 5.0;
                    if b.ikonok != Ikonok::Nincs {
                        let m = if b.ikon_meret > 0 { b.ikon_meret as f32 } else { (sor * 0.8).round() };
                        let ik = Rect::from_center_size(pos2(rr.left() + 4.0 + m / 2.0, y), vec2(m, m));
                        nev_x = ik.right() + 5.0;
                        // Saját ikon: program, parancsikon, különleges mappa. Ami csak a felhőben van, azt ezért nem töltjük le.
                        let kulon = b.ikonok == Ikonok::Mind && !e.szulo() && !e.felhoben()
                            && if e.mappa { e.attr & 5 != 0 } else { ["exe", "lnk", "ico", "url"].iter().any(|k| e.kit().eq_ignore_ascii_case(k)) };
                        let mut tx = None;
                        if kulon && let Hely::Mappa(h) = &f.hely {
                            let u = h.join(&e.nev);
                            let kulcs = format!("{}|{:?}", u.display(), e.ido);
                            tx = match ikonok.get(&kulcs) {
                                Some(t) => t.clone(),
                                None => {
                                    if ikonok.len() > 4000 {
                                        ikonok.clear();
                                    }
                                    ikonok.insert(kulcs.clone(), None);
                                    let _ = ikon_ker.send((kulcs, u));
                                    None
                                }
                            };
                        }
                        if let Some(tx) = tx.as_ref().or_else(|| ikon(ikonok, ui.ctx(), if e.mappa { "/" } else { e.kit() })) {
                            let szurke = if halvany { Color32::from_white_alpha(130) } else { Color32::WHITE };
                            p.image(tx.id(), ik, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), szurke);
                        }
                        if b.felkialto && e.rejtett() {
                            let f = FontId::proportional((m * 0.8).max(12.0));
                            for (d, c) in [(1.0, Color32::BLACK), (0.0, Color32::from_rgb(255, 210, 0))] {
                                p.text(pos2(ik.right() - 1.0 + d, ik.bottom() + 2.0 + d), Align2::RIGHT_BOTTOM, "!", f.clone(), c);
                            }
                        }
                    }
                    let iro = |a: f32, b: f32, jobbra: bool, s: String| {
                        if b - a < 1.0 {
                            return 0.0;
                        }
                        let c = Rect::from_min_max(pos2(a, rr.top()), pos2(b, rr.bottom()));
                        let (x, al) = if jobbra { (b - 8.0, Align2::RIGHT_CENTER) } else { (a, Align2::LEFT_CENTER) };
                        p.with_clip_rect(c.intersect(p.clip_rect())).text(pos2(x, y), al, s, betu.clone(), szin).width()
                    };
                    let nev = match (e.mappa, b.zarojel) {
                        (true, true) => format!("[{}]", e.nev),
                        (false, _) if o[0] > 0.0 => e.torzs().to_string(),
                        _ => e.nev.clone(),
                    };
                    let hossz = iro(nev_x, x[0] - 4.0, false, nev);
                    if o[0] > 0.0 {
                        iro(x[0] + 6.0, x[1], false, e.kit().to_string());
                    }
                    if o[1] > 0.0 {
                        let me = match f.meretek.get(&e.nev) {
                            Some(m) if e.mappa => fajl::szam(*m),
                            _ if e.szulo() => String::new(),
                            _ if e.mappa => if e.link { "<LNK>" } else { "<DIR>" }.into(),
                            _ => fajl::szam(e.meret),
                        };
                        iro(x[1], x[2], true, me);
                    }
                    if o[2] > 0.0 {
                        iro(x[2] + 6.0, x[3], false, fajl::ido(e.ido));
                    }
                    if o[3] > 0.0 && !e.szulo() {
                        iro(x[3] + 6.0, x[4] + GORGO, false, e.attr_szoveg());
                    }
                    // A lenyomás számít, nem a kattintás: az közben elmozduló egérnél elmaradna.
                    let (mo, le) = ui.input(|i| (i.modifiers, i.pointer.primary_pressed()));
                    let le = le && r.contains_pointer();
                    if r.double_clicked() {
                        t.push(Tett::Kurzor(i, k));
                        t.push(Tett::Belep);
                    } else if le && mo.shift {
                        t.push(Tett::Tartomany(i, k));
                    } else if le || (r.secondary_clicked() && !b.jobb_kijelol) {
                        t.push(Tett::Kurzor(i, k));
                        if mo.command && le && !e.szulo() {
                            t.push(Tett::Jelol(i, e.nev.clone()));
                        }
                    }
                    let r = if b.buborek && nev_x + hossz > x[0] - 4.0 {
                        r.on_hover_ui(|ui| {
                            ui.label(&e.nev);
                            let m = if e.mappa { String::new() } else { format!("{} bájt, ", fajl::szam(e.meret)) };
                            ui.weak(m + &fajl::ido(e.ido));
                        })
                    } else {
                        r
                    };
                    if !b.jobb_kijelol {
                        r.context_menu(|ui| helyi_menu(ui, t));
                    }
                }
            });
            f.gorget = ki.state.clamped_offset().y;
        });
        if b.jobb_kijelol {
            let menu = ui.scope_id().with(("helyi", i));
            jobb_gomb(ui, i, lr, sor, menu, f, jobb, t);
            let hely = ui.data(|d| d.get_temp::<egui::Pos2>(menu)).unwrap_or(lr.min);
            egui::Popup::new(menu, ui.ctx().clone(), hely, ui.layer_id())
                .kind(egui::PopupKind::Menu)
                .open_memory(None)
                .layout(Layout::top_down_justified(Align::Min))
                .style(egui::containers::menu::menu_style)
                .show(|ui| helyi_menu(ui, t));
        }
        if let Some(h) = &f.hiba {
            ui.painter().text(lr.center(), Align2::CENTER_CENTER, h, FontId::proportional(15.0), sz.kijelolt);
        } else if f.elemek.is_empty() {
            let s = if f.tolt() { "Olvasás…" } else { "Üres" };
            ui.painter().text(lr.center(), Align2::CENTER_CENTER, s, FontId::proportional(15.0), sz.halvany);
        }

        // Összesítő
        if b.osszesito {
            let ar = Rect::from_min_max(pos2(lr.left(), lr.bottom()), pos2(lr.right(), lr.bottom() + also));
            let (mut ob, mut kb, mut of, mut kf, mut om, mut km) = (0, 0, 0, 0, 0, 0);
            for e in f.elemek.iter().filter(|e| !e.szulo()) {
                let k = f.kijelolt.contains(&e.nev);
                let m = if e.mappa { f.meretek.get(&e.nev).copied().unwrap_or(0) } else { e.meret };
                ob += m;
                if e.mappa { om += 1 } else { of += 1 }
                if k {
                    kb += m;
                    if e.mappa { km += 1 } else { kf += 1 }
                }
            }
            let k = |b: u64| fajl::szam(b.div_ceil(1024));
            let s = format!("{} k / {} k - {kf} / {of} fájl, {km} / {om} mappa", k(kb), k(ob));
            ui.painter().with_clip_rect(ar).text(pos2(ar.left() + 5.0, ar.center().y), Align2::LEFT_CENTER, s, FontId::proportional(13.0), ui.visuals().text_color());
        }
        if gyors {
            let g = ui.painter().layout_no_wrap(format!("Keresés: {}", self.gyors), FontId::proportional(15.0), Color32::BLACK);
            let b = Rect::from_min_size(pos2(lr.left() + 8.0, lr.bottom() - g.size().y - 14.0), g.size() + vec2(16.0, 8.0));
            ui.painter().rect_filled(b, CornerRadius::same(4), Color32::from_rgb(255, 214, 90));
            ui.painter().galley(b.min + vec2(8.0, 4.0), g, Color32::BLACK);
        }
    }

    // ---- párbeszédablakok ----

    fn ablakok(&mut self, ctx: &egui::Context) {
        if self.kerdes.is_some() {
            return self.utkozes(ctx);
        }
        let Some(mut a) = self.ablak.take() else { return };
        let uj = std::mem::take(&mut self.ablak_uj);
        let mut ok = false;
        let mut megse = false;
        let mut alkalmaz = false;
        // Nyitott legördülő listánál az Enter és az Esc a listának szól.
        let legordulo = egui::Popup::is_any_open(ctx);
        let hiba = self.ablak_hiba.clone();
        Modal::new(egui::Id::unique("ablak")).show(ctx, |ui| {
            ui.set_width(match a {
                Ablak::Sugo | Ablak::Eredmeny { .. } => 640.0,
                Ablak::Beallitas { .. } => 700.0,
                Ablak::Meghajto { .. } => 300.0,
                _ => 520.0f32,
            }.min(ctx.content_rect().width() - 40.0));
            let mut gomb = "Rendben";
            let mut csak_bezar = false;
            match &mut a {
                Ablak::Masol { forras, beirt, mozgat, .. } => {
                    gomb = if *mozgat { "Áthelyezés" } else { "Másolás" };
                    ui.heading(format!("{gomb}: {}", utak_leirasa(forras)));
                    ui.label("Hova:");
                    mezo(ui, beirt, uj, 0);
                    if *mozgat && let Some(f) = self.felho(forras) {
                        ui.weak(format!("Felhőmappa ({f}): ami innen elkerül, az a többi eszközödről is eltűnik."));
                    }
                    if *mozgat {
                        ui.label("Másolás, összehasonlítás bájtról bájtra, és csak ha minden egyezik, akkor törlődik az eredeti, véglegesen.");
                        ui.checkbox(&mut self.b.f6_masol, "Azonos meghajtón is így (kikapcsolva ott csak átnevez, az azonnal kész)");
                    }
                }
                Ablak::Kicsomagol { beirt, db, .. } => {
                    gomb = "Kicsomagolás";
                    ui.heading(format!("{gomb}: {db}"));
                    ui.label("Ebbe a mappába:");
                    mezo(ui, beirt, uj, 0);
                }
                Ablak::Becsomagol { utak, beirt, mod_, mozgat, .. } => {
                    gomb = if *mozgat { "Tömörítve áthelyezés" } else { "Becsomagolás" };
                    ui.heading(format!("{gomb}: {}", utak_leirasa(utak)));
                    ui.label("Az új csomag:");
                    mezo(ui, beirt, uj, 0);
                    let regi = mod_.forma;
                    beall_ablak::tomorites_ui(ui, &mut mod_.forma, &mut mod_.ero);
                    if regi != mod_.forma {
                        let k = format!(".{}", regi.kit());
                        let t = if beirt.to_lowercase().ends_with(&k) { &beirt[..beirt.len() - k.len()] } else { beirt.as_str() };
                        *beirt = format!("{t}.{}", mod_.forma.kit());
                    }
                    if *mozgat {
                        ui.label("A kész csomagot a program visszaolvassa, és bájtról bájtra összehasonlítja az eredetivel. Csak teljes egyezésnél töröl, és akkor véglegesen, nem a Lomtárba.");
                        if let Some(f) = self.felho(utak) {
                            ui.weak(format!("Felhőmappa ({f}): ami innen elkerül, az a többi eszközödről is eltűnik."));
                        }
                    }
                }
                Ablak::Torol { utak, lomtar, vegleg } => {
                    gomb = if *vegleg { "Végleges törlés" } else { "Törlés" };
                    ui.heading(format!("{gomb}: {}", utak_leirasa(utak)));
                    if *lomtar {
                        ui.label("A Lomtárba kerül, onnan visszaállítható.");
                    } else {
                        let c = if ui.visuals().dark_mode { Color32::from_rgb(255, 130, 110) } else { Color32::from_rgb(180, 20, 10) };
                        ui.colored_label(c, if *vegleg {
                            "NEM a Lomtárba kerül: a törlés végleges, nem állítható vissza. Az írásvédett fájlok is törlődnek."
                        } else {
                            "Ezen a meghajtón nincs Lomtár: a törlés VÉGLEGES, nem állítható vissza."
                        });
                    }
                    if let Some(f) = self.felho(utak) {
                        let c = if ui.visuals().dark_mode { Color32::from_rgb(255, 200, 70) } else { Color32::from_rgb(150, 85, 0) };
                        ui.colored_label(c, format!("Felhőmappa ({f}): a törlés a telefonodon és a többi eszközödön is megtörténik."));
                    }
                    for u in utak.iter().take(8) {
                        ui.add(egui::Label::new(RichText::new(win::rovid(u).display().to_string()).weak()).truncate());
                    }
                    if utak.len() > 8 {
                        ui.weak(format!("… és még {}", utak.len() - 8));
                    }
                }
                Ablak::UjMappa { beirt, .. } => {
                    gomb = "Létrehozás";
                    ui.heading("Új mappa");
                    mezo(ui, beirt, uj, 0);
                }
                Ablak::Atnevez { regi, beirt, .. } => {
                    gomb = "Átnevezés";
                    ui.heading(format!("Átnevezés: „{regi}”"));
                    // A kiterjesztés kimarad a kijelölésből.
                    let k = regi.rfind('.').filter(|i| *i > 0).map_or(0, |i| regi[i..].chars().count());
                    mezo(ui, beirt, uj, k);
                }
                Ablak::Ugras { beirt, .. } => {
                    gomb = "Ugrás";
                    ui.heading("Ugrás ide");
                    mezo(ui, beirt, uj, 0);
                }
                Ablak::Minta { be, beirt } => {
                    gomb = if *be { "Kijelölés" } else { "Levétel" };
                    ui.heading(if *be { "Kijelölés minta szerint" } else { "Kijelölés levétele minta szerint" });
                    ui.label("Több minta pontosvesszővel: *.pdf;*.dwg");
                    mezo(ui, beirt, uj, 0);
                }
                Ablak::Github { ix, szuro, kulcs } => {
                    if self.github.belepes.is_none() {
                        gomb = "Belépés";
                        ui.heading("GitHub: belépés");
                        ui.label("A belépéshez hozzáférési kulcs (token) kell, a jelszavadat a program nem kéri. A kulcsot a GitHubon készíted el; elég hozzá az olvasási jog (Repository access: All repositories, Contents: Read-only).");
                        if ui.button("Kulcs készítése a GitHubon…").clicked() {
                            win::weblap(crate::github::KULCS_LAP);
                        }
                        ui.add_space(4.0);
                        ui.label("A kulcs:");
                        let r = ui.add(TextEdit::singleline(kulcs).password(true).desired_width(f32::INFINITY));
                        if uj {
                            r.request_focus();
                        }
                        ui.weak("A Windows hitelesítőadat-kezelője őrzi meg, fájlba nem kerül.");
                    } else {
                        gomb = "Letöltés és megnyitás";
                        ui.heading(format!("GitHub: {}", self.github.nev));
                        let elozo = szuro.clone();
                        ui.label("Szűrés:");
                        mezo(ui, szuro, uj, 0);
                        if *szuro != elozo {
                            *ix = 0;
                        }
                        let v = self.github.szurt(szuro);
                        valaszt(ui, ix, v.len());
                        ScrollArea::vertical().max_height(300.0).auto_shrink([false, true]).show(ui, |ui| {
                            for (j, t) in v.iter().enumerate() {
                                let s = format!("{}{}   {}", t.full_name, if t.private { "  (privát)" } else { "" }, fajl::ido(t.ido()));
                                let r = ui.add(Button::selectable(j == *ix, s).truncate());
                                if r.clicked() {
                                    *ix = j;
                                }
                                if r.double_clicked() {
                                    ok = true;
                                }
                                if j == *ix && ui.input(|i| i.key_pressed(Key::ArrowUp) || i.key_pressed(Key::ArrowDown)) {
                                    r.scroll_to_me(None);
                                }
                            }
                            if v.is_empty() {
                                ui.weak("Nincs ilyen tároló, vagy a kulcsnak nincs joga hozzá.");
                            }
                        });
                        ui.weak("Csak olvasás: a letöltött másolat nyílik meg, onnan F5-tel másolható ki.");
                    }
                    ui.horizontal(|ui| {
                        if self.github.tolt {
                            ui.spinner();
                            ui.label("Csatlakozás…");
                        } else if self.github.belepes.is_some() {
                            if ui.button("Frissítés").clicked() {
                                self.github_frissit();
                            }
                            if ui.button("Kijelentkezés").clicked() {
                                self.github_kilep();
                            }
                        }
                    });
                }
                Ablak::Kedvencek { ix } => {
                    ui.heading("Kedvenc mappák");
                    let n = self.b.kedvencek.len();
                    valaszt(ui, ix, n);
                    for (j, p) in self.b.kedvencek.iter().enumerate() {
                        let s = format!("{}  {}", if j < 9 { (j + 1).to_string() } else { " ".into() }, p.display());
                        if ui.add(Button::selectable(j == *ix, s).truncate()).clicked() {
                            *ix = j;
                            ok = true;
                        }
                    }
                    for (j, k) in [Key::Num1, Key::Num2, Key::Num3, Key::Num4, Key::Num5, Key::Num6, Key::Num7, Key::Num8, Key::Num9].into_iter().enumerate() {
                        if j < n && ui.input(|i| i.key_pressed(k)) {
                            *ix = j;
                            ok = true;
                        }
                    }
                    if n == 0 {
                        ui.weak("Még nincs kedvenc.");
                    }
                    ui.separator();
                    ui.horizontal(|ui| {
                        let itt = self.panelek[self.aktiv].ful().hely.mappa();
                        let van = self.b.kedvencek.contains(&itt);
                        if ui.add_enabled(!van, Button::new("A mostani mappa hozzáadása")).clicked() {
                            self.b.kedvencek.push(itt);
                        }
                        if ui.add_enabled(*ix < n, Button::new("A kijelölt levétele")).clicked() {
                            self.b.kedvencek.remove(*ix);
                            *ix = ix.saturating_sub(1);
                        }
                    });
                    gomb = "Ugrás";
                }
                Ablak::Meghajto { ix, .. } => {
                    ui.heading("Meghajtó");
                    valaszt(ui, ix, self.meghajtok.len());
                    let irt = ui.input(|i| i.events.iter().find_map(|e| if let egui::Event::Text(t) = e { t.to_uppercase().chars().next() } else { None }));
                    for (j, m) in self.meghajtok.iter().enumerate() {
                        if ui.selectable_label(j == *ix, m.nev()).clicked() || (!m.felho() && irt == Some(m.betu)) {
                            *ix = j;
                            ok = true;
                        }
                    }
                }
                Ablak::Beallitas { lap, b } => {
                    gomb = "OK";
                    beall_ablak::ui(ui, lap, b);
                }
                Ablak::Eredmeny { cim, sorok } => {
                    csak_bezar = true;
                    ui.heading(cim.as_str());
                    ScrollArea::vertical().max_height(340.0).show(ui, |ui| {
                        for s in sorok.iter().take(500) {
                            ui.label(s);
                        }
                        if sorok.len() > 500 {
                            ui.weak(format!("… és még {}", sorok.len() - 500));
                        }
                    });
                    if ui.button("Másolás vágólapra").clicked() {
                        ctx.copy_text(sorok.join("\r\n"));
                    }
                }
                Ablak::Sugo => {
                    csak_bezar = true;
                    ui.heading(concat!("Discovery ", env!("CARGO_PKG_VERSION")));
                    ScrollArea::vertical().max_height(480.0).show(ui, |ui| {
                        egui::Grid::new("sugo").num_columns(2).spacing([18.0, 4.0]).striped(true).show(ui, |ui| {
                            for (k, l) in SUGO {
                                ui.strong(*k);
                                ui.label(*l);
                                ui.end_row();
                            }
                        });
                    });
                }
                Ablak::Kilepes => {
                    gomb = "Megszakítás és kilépés";
                    ui.heading("Még fut egy művelet");
                    ui.label("Kilépéskor félbeszakad. A már kész fájlok megmaradnak, félkész fájl nem marad.");
                }
            }
            if let Some(h) = &hiba {
                let c = if ui.visuals().dark_mode { Color32::from_rgb(255, 130, 110) } else { Color32::from_rgb(180, 20, 10) };
                ui.colored_label(c, h);
            }
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                let mut m_fok = false;
                if csak_bezar {
                    megse |= ui.button("Bezárás").clicked();
                } else {
                    ok |= ui.button(RichText::new(gomb).strong()).clicked();
                    let r = ui.button("Mégse");
                    if matches!(a, Ablak::Beallitas { .. }) {
                        alkalmaz = ui.button("Alkalmaz").clicked();
                    }
                    megse |= r.clicked();
                    m_fok = r.has_focus();
                }
                let (e, x) = ui.input(|i| (!legordulo && i.key_pressed(Key::Enter), !legordulo && i.key_pressed(Key::Escape)));
                megse |= x || (e && (csak_bezar || m_fok));
                ok |= e && !csak_bezar && !m_fok;
            });
        });
        // Az első képkockában még a megnyitó leütés is itt lehet: az nem jóváhagyás.
        if uj {
            ok = false;
        }
        if megse {
            self.ablak_hiba = None;
            self.ment();
        } else {
            if alkalmaz && let Ablak::Beallitas { b, .. } = &a {
                self.alkalmaz((**b).clone());
            }
            self.ablak = Some(a);
            if ok {
                self.jovahagy();
            }
        }
    }

    fn utkozes(&mut self, ctx: &egui::Context) {
        let uj = std::mem::take(&mut self.ablak_uj);
        let u = self.kerdes.as_ref().unwrap().0.clone();
        let mut v = None;
        Modal::new(egui::Id::unique("utkozes")).show(ctx, |ui| {
            ui.set_width(560.0f32.min(ctx.content_rect().width() - 40.0));
            ui.heading("Ez a fájl már létezik");
            ui.label(u.cel.display().to_string());
            ui.add_space(4.0);
            egui::Grid::new("ketto").num_columns(3).spacing([20.0, 4.0]).show(ui, |ui| {
                let ujabb = |a: Option<std::time::SystemTime>, b: Option<std::time::SystemTime>| if a > b { "  (újabb)" } else { "" };
                ui.label("Meglévő:");
                ui.label(format!("{} bájt", fajl::szam(u.regi_meret)));
                ui.label(fajl::ido(u.regi_ido) + ujabb(u.regi_ido, u.uj_ido));
                ui.end_row();
                ui.label("Új:");
                ui.label(if u.uj_meret == 0 && u.cel.extension().is_some_and(|k| ["zip", "7z", "exe"].iter().any(|x| k.eq_ignore_ascii_case(x))) { "most készül".into() } else { format!("{} bájt", fajl::szam(u.uj_meret)) });
                ui.label(fajl::ido(u.uj_ido) + ujabb(u.uj_ido, u.regi_ido));
                ui.end_row();
            });
            ui.add_space(8.0);
            let mut g = |ui: &mut Ui, n: &str, x: Valasz| {
                let r = ui.add_sized([176.0, 26.0], Button::new(n));
                if r.clicked() {
                    v = Some(x);
                }
                r
            };
            ui.horizontal(|ui| {
                let f = g(ui, "Felülírás", Valasz::Felulir);
                // Az Enter alapból a kihagyást jelenti: abból nem lehet baj.
                let k = g(ui, "Kihagyás", Valasz::Kihagy);
                let k = if self.b.enter_felulir { f } else { k };
                if uj {
                    k.request_focus();
                }
                g(ui, "Mindkettő maradjon", Valasz::Mindketto);
            });
            ui.horizontal(|ui| {
                g(ui, "Mindet felülírja", Valasz::FelulirMind);
                g(ui, "Mindet kihagyja", Valasz::KihagyMind);
                g(ui, "Mindenhol mindkettő", Valasz::MindkettoMind);
            });
            ui.horizontal(|ui| {
                g(ui, "Csak a régebbieket írja felül", Valasz::UjabbMind);
                g(ui, "Megszakítás (Esc)", Valasz::Megse);
            });
            if ui.input(|i| i.key_pressed(Key::Escape)) {
                v = Some(Valasz::Megse);
            }
        });
        if let Some(v) = v.filter(|_| !uj) {
            self.valaszol(v);
        }
    }
}

const SUGO: &[(&str, &str)] = &[
    ("Tab", "a másik panelre"),
    ("Enter / Backspace", "megnyitás, belépés / egy szinttel feljebb"),
    ("betűk", "gyorskeresés a listában; ↑ ↓ a többi találat, Esc vége"),
    ("Insert, Shift+↑↓", "kijelölés"),
    ("Szóköz", "kijelölés; mappánál a méretét is kiszámolja"),
    ("Num +  -  *", "kijelölés minta szerint, levétel, megfordítás"),
    ("Ctrl+A / Esc", "mind kijelölése / kijelölés törlése"),
    ("F3 / F4", "nézőke (Office, PDF, Apple, DXF képként is) / szerkesztés"),
    ("F5 / F6", "másolás / áthelyezés a másik panelbe"),
    ("Shift+F6", "átnevezés helyben"),
    ("F7 / F8, Delete", "új mappa / törlés a Lomtárba"),
    ("Ctrl+F5 / Ctrl+F6", "tömörítve másolás / áthelyezés; összehasonlítás után töröl"),
    ("Ctrl+F8", "végleges törlés, nem a Lomtárba"),
    ("Alt+F5 / Alt+F9", "becsomagolás (zip, 7z, önkicsomagoló exe) / kicsomagolás"),
    ("Alt+F1 / Alt+F2", "meghajtó a bal / jobb panelben"),
    ("Ctrl+D", "kedvenc mappák"),
    ("Ctrl+G", "GitHub: a tárolóid; a kiválasztott letöltődik és megnyílik"),
    ("Ctrl+PgDn", "belépés az önkicsomagoló exébe"),
    ("fejléc", "kattintás: rendezés; a határa húzható, duplán: automatikus; jobb gomb: oszlopok"),
    ("út sora", "egy mappa nevére kattintva odáig lép vissza; mellette kattintva beírható"),
    ("Ctrl+T / Ctrl+W / Ctrl+Tab", "új fül / fül bezárása / következő fül"),
    ("Ctrl+L", "út beírása"),
    ("Ctrl+E", "parancssor; Tab vagy Esc vissza a listába"),
    ("Ctrl+C", "a kijelöltek útvonala a vágólapra"),
    ("Ctrl+H / Ctrl+R / Ctrl+U", "rejtett fájlok / frissítés / panelek cseréje"),
    ("Alt+← / Ctrl+\\", "vissza az előző mappába / a meghajtó gyökerébe"),
    ("Alt+Enter", "tulajdonságok"),
    ("jobb egérgomb", "kijelölés, húzva többet is; nyomva tartva a helyi menü"),
    ("Ctrl, Shift + kattintás", "kijelölés egérrel"),
];

/// Jobb gomb a listában: kattintás kijelöl vagy levesz, húzás végigjelöl, nyomva tartás a helyi menü.
#[allow(clippy::too_many_arguments)]
fn jobb_gomb(ui: &Ui, i: usize, lr: Rect, sor: f32, menu: egui::Id, f: &mut Ful, jobb: &mut Option<Jobb>, t: &mut Vec<Tett>) {
    let gomb = egui::PointerButton::Secondary;
    let (le, lent, hol, most) = ui.input(|k| (k.pointer.button_pressed(gomb), k.pointer.button_down(gomb), k.pointer.interact_pos(), k.time));
    let Some(hol) = hol else { return };
    let gorget = f.gorget;
    let melyik = |y: f32| ((y - lr.top() + gorget) / sor).floor();
    if le && ui.rect_contains_pointer(lr) {
        let k = melyik(hol.y) as usize;
        let Some(e) = f.elemek.get(k) else { return };
        *jobb = Some(Jobb {
            ful: f.id, elso: k, nev: e.nev.clone(), most: k, be: !f.kijelolt.contains(&e.nev), alap: f.kijelolt.clone(), hol, mikor: most, huzas: false,
        });
        jelol_sorok(f, jobb.as_ref().unwrap());
        t.push(Tett::Kurzor(i, k));
    }
    let Some(j) = jobb.as_mut().filter(|j| j.ful == f.id) else { return };
    // Ha a lista közben megváltozott, a sorszám már mást jelent.
    if !lent || f.elemek.get(j.elso).is_none_or(|e| e.nev != j.nev) {
        *jobb = None;
        return;
    }
    if !j.huzas && hol.distance(j.hol) > 6.0 && melyik(hol.y) as i64 != j.elso as i64 {
        j.huzas = true;
    }
    if j.huzas {
        let kint = hol.y < lr.top() || hol.y > lr.bottom();
        let mut k = melyik(hol.y.clamp(lr.top(), lr.bottom() - 1.0)).max(0.0) as usize;
        if kint {
            // A lista szélén túl húzva lassan görget.
            ui.ctx().request_repaint_after(Duration::from_millis(40));
            if most - j.mikor < 0.04 {
                return;
            }
            j.mikor = most;
            k = if hol.y < lr.top() { k.saturating_sub(1) } else { k + 1 };
        }
        let k = k.min(f.elemek.len() - 1);
        if k != j.most {
            j.most = k;
            jelol_sorok(f, j);
            f.kurzor = k;
            f.kurzorhoz = true;
        }
    } else if most - j.mikor > 0.85 {
        // Nyomva tartva a menü jön, a kijelölés pedig olyan, mint előtte.
        f.kijelolt = std::mem::take(&mut j.alap);
        *jobb = None;
        ui.data_mut(|d| d.insert_temp(menu, hol));
        egui::Popup::open_id(ui.ctx(), menu);
        ui.ctx().request_repaint();
    } else {
        ui.ctx().request_repaint_after(Duration::from_millis(50));
    }
}

fn jelol_sorok(f: &mut Ful, j: &Jobb) {
    f.kijelolt = j.alap.clone();
    for e in f.elemek[j.elso.min(j.most)..=j.elso.max(j.most)].iter().filter(|e| !e.szulo()) {
        if j.be {
            f.kijelolt.insert(e.nev.clone());
        } else {
            f.kijelolt.remove(&e.nev);
        }
    }
}

fn helyi_menu(ui: &mut Ui, t: &mut Vec<Tett>) {
    let n = egui::Modifiers::NONE;
    for (s, k, m) in [
        ("Megnyitás", Key::Enter, n), ("Nézőke", Key::F3, n), ("Szerkesztés", Key::F4, n), ("Másolás…", Key::F5, n), ("Áthelyezés…", Key::F6, n),
        ("Átnevezés…", Key::F6, egui::Modifiers::SHIFT), ("Becsomagolás…", Key::F5, egui::Modifiers::ALT), ("Törlés…", Key::F8, n),
    ] {
        if ui.button(s).clicked() {
            t.push(Tett::Bill(k, m));
            ui.close();
        }
    }
    ui.separator();
    for (s, x) in [("Útvonal másolása", Tett::Utat), ("Megnyitás az Intézőben", Tett::Intezo), ("Tulajdonságok", Tett::Bill(Key::Enter, egui::Modifiers::ALT))] {
        if ui.button(s).clicked() {
            t.push(x);
            ui.close();
        }
    }
}

/// Beviteli mező; nyitáskor fókuszt kap, a tartalma kijelölve, a végéről `kihagy` betű nélkül.
fn mezo(ui: &mut Ui, s: &mut String, uj: bool, kihagy: usize) {
    let mut o = TextEdit::singleline(s).desired_width(f32::INFINITY).show(ui);
    if uj {
        o.response.response.request_focus();
        let n = s.chars().count().saturating_sub(kihagy);
        let r = egui::text::CCursorRange::two(egui::text::CCursor::new(0usize), egui::text::CCursor::new(n));
        o.state.cursor.set_char_range(Some(r));
        o.state.store(ui.ctx(), o.response.response.id);
    }
}

fn valaszt(ui: &Ui, ix: &mut usize, n: usize) {
    if n > 0 {
        ui.input(|i| {
            if i.key_pressed(Key::ArrowDown) {
                *ix = (*ix + 1) % n;
            }
            if i.key_pressed(Key::ArrowUp) {
                *ix = (*ix + n - 1) % n;
            }
        });
    }
}

fn utak_leirasa(u: &[PathBuf]) -> String {
    match u {
        [e] => format!("„{}”", e.file_name().unwrap_or_default().to_string_lossy()),
        _ => format!("{} elem", u.len()),
    }
}

fn ikon<'a>(m: &'a mut std::collections::HashMap<String, Option<egui::TextureHandle>>, ctx: &egui::Context, k: &str) -> Option<&'a egui::TextureHandle> {
    let k = k.to_lowercase();
    m.entry(k.clone())
        .or_insert_with(|| {
            let i = win::ikon(&k, k == "/")?;
            let kep = egui::ColorImage::from_rgba_unmultiplied([i.szel, i.mag], &i.rgba);
            Some(ctx.load_texture(format!("ikon.{k}"), kep, egui::TextureOptions::LINEAR))
        })
        .as_ref()
}
