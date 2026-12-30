//! A beállítóablak: bal oldalt a lapok, jobbra a tartalmuk. A beállítások másolatán dolgozik.

use crate::beall::{Beall, Ikonok, Tema};
use crate::hetz::{Ero, Forma};
use crate::win;
use eframe::egui::{self, Align, ComboBox, Layout, RichText, ScrollArea, TextEdit, Ui, vec2};

const LAPOK: [&str; 10] =
    ["Megjelenítés", "Képernyő", "Oszlopok", "Ikonok", "Betű", "Szín", "Szerkesztés, nézőke", "Másolás", "Gyorskeresés", "Tömörítő"];

pub fn ero_nev(e: Ero) -> &'static str {
    match e {
        Ero::Gyors => "Gyors",
        Ero::Normal => "Normál",
        Ero::Legerosebb => "Legerősebb (lassú)",
    }
}

pub fn forma_nev(f: Forma) -> &'static str {
    match f {
        Forma::Zip => "zip",
        Forma::Hetz => "7z",
        Forma::Exe => "önkicsomagoló exe",
    }
}

pub fn tomorites_ui(ui: &mut Ui, forma: &mut Forma, ero: &mut Ero) {
    ui.horizontal(|ui| {
        for f in [Forma::Zip, Forma::Hetz, Forma::Exe] {
            ui.radio_value(forma, f, forma_nev(f));
        }
        ui.add_space(12.0);
        ui.label("Erősség:");
        ComboBox::from_id_salt("ero").selected_text(ero_nev(*ero)).show_ui(ui, |ui| {
            for e in [Ero::Gyors, Ero::Normal, Ero::Legerosebb] {
                ui.selectable_value(ero, e, ero_nev(e));
            }
        });
    });
    ui.weak(match forma {
        Forma::Zip => "Bárhol megnyílik, régi gépen is.",
        Forma::Hetz => "Általában jóval kisebb, mint a zip. A Windows 11 magától megnyitja, régebbi Windowshoz 7-Zip kell.",
        Forma::Exe => "7z, amely magát csomagolja ki, program nem kell hozzá. Levelezők és vírusirtók az exét gyakran letiltják.",
    });
}

fn betu_valaszto(ui: &mut Ui, id: &str, nev: &mut String, meret: &mut f32) {
    ui.horizontal(|ui| {
        ComboBox::from_id_salt(id).width(260.0).height(320.0).selected_text(nev.as_str()).show_ui(ui, |ui| {
            for (n, _) in win::betutipusok() {
                ui.selectable_value(nev, n.clone(), n);
            }
        });
        ui.label("Méret:");
        ui.add(egui::DragValue::new(meret).range(10.0..=24.0).speed(0.1).max_decimals(0));
    });
}

pub fn ui(ui: &mut Ui, lap: &mut usize, b: &mut Beall) {
    ui.heading("Beállítások");
    let mag = (ui.ctx().content_rect().height() - 170.0).clamp(160.0, 320.0);
    let sz = ui.available_width();
    // Rögzített magasság: az elválasztó különben képkockánként tovább nyújtaná az ablakot.
    ui.allocate_ui_with_layout(vec2(sz, mag), Layout::left_to_right(Align::TOP), |ui| {
        ui.set_max_height(mag);
        ui.allocate_ui_with_layout(vec2(165.0, mag), Layout::top_down_justified(Align::LEFT), |ui| {
            ui.set_min_size(vec2(165.0, mag));
            for (i, n) in LAPOK.iter().enumerate() {
                if ui.selectable_label(*lap == i, *n).clicked() {
                    *lap = i;
                }
            }
        });
        ui.separator();
        let jobb = sz - 165.0 - 24.0;
        ui.allocate_ui_with_layout(vec2(jobb, mag), Layout::top_down(Align::LEFT), |ui| {
            ui.set_width(jobb);
            ScrollArea::vertical().id_salt(("lap", *lap)).max_height(mag).auto_shrink(false).show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 7.0;
                ui.label(RichText::new(LAPOK[*lap]).strong().size(15.0));
                egy_lap(ui, *lap, b);
            });
        });
    });
}

fn egy_lap(ui: &mut Ui, lap: usize, b: &mut Beall) {
    match lap {
        0 => {
            ui.checkbox(&mut b.m_lista, "Meghajtók legördülő listában");
            ui.checkbox(&mut b.m_gombok, "Meghajtók gombsora");
            ui.checkbox(&mut b.ful_mindig, "Fülek akkor is, ha csak egy van");
            ui.checkbox(&mut b.ut_sor, "Aktuális mappa sora");
            ui.checkbox(&mut b.fejlec, "Oszlopok fejléce");
            ui.checkbox(&mut b.osszesito, "Összesítő a lista alatt");
            ui.checkbox(&mut b.parancssor, "Parancssor");
            ui.checkbox(&mut b.fgombok, "Funkcióbillentyűk gombsora");
        }
        1 => {
            ui.checkbox(&mut b.rejtett, "Rejtett fájlok mutatása");
            ui.checkbox(&mut b.rendszer, "Rendszerfájlok mutatása");
            ui.checkbox(&mut b.zarojel, "Mappák neve szögletes zárójelben");
            ui.checkbox(&mut b.masik_kurzor, "Halvány kurzorkeret a nem aktív panelen is");
            ui.checkbox(&mut b.buborek, "A teljes név és az adatok buborékban, ha a név nem fér ki");
            ui.add_space(4.0);
            ui.label("Jobb egérgomb a listában:");
            ui.radio_value(&mut b.jobb_kijelol, true, "Kijelöl, húzva többet is; nyomva tartva a helyi menü");
            ui.radio_value(&mut b.jobb_kijelol, false, "A helyi menü");
            ui.add_space(4.0);
            ui.label("Mappák rendezése:");
            ui.radio_value(&mut b.mappa_nev, true, "Mindig név szerint");
            ui.radio_value(&mut b.mappa_nev, false, "Mint a fájlok (például dátum szerint)");
        }
        2 => {
            ui.label("A határok a fejlécen egérrel húzhatók, dupla kattintásra visszaáll az automatikus szélesség.");
            for (i, n) in ["Kiterjesztés", "Méret", "Dátum", "Attribútum"].iter().enumerate() {
                ui.horizontal(|ui| {
                    let sz = ui.checkbox(&mut b.oszlop_lat[i], *n).rect.width();
                    ui.add_space((130.0 - sz).max(0.0));
                    let mut a = b.oszlop[i] <= 0.0;
                    if ui.checkbox(&mut a, "automatikus szélesség").changed() {
                        b.oszlop[i] = if a { 0.0 } else { 90.0 };
                    }
                    if !a {
                        ui.add(egui::DragValue::new(&mut b.oszlop[i]).range(24.0..=400.0).speed(1.0).max_decimals(0));
                    }
                });
            }
        }
        3 => {
            for (v, n) in [
                (Ikonok::Mind, "Minden ikon: a programoké és a parancsikonoké a sajátjuk"),
                (Ikonok::Tipus, "Csak a fájltípus ikonja (gyorsabb)"),
                (Ikonok::Nincs, "Ikonok nélkül"),
            ] {
                ui.radio_value(&mut b.ikonok, v, n);
            }
            ui.horizontal(|ui| {
                ui.label("Méret:");
                let nev = |m: u32| if m == 0 { "a betűhöz igazodik".to_string() } else { format!("{m} × {m}") };
                ComboBox::from_id_salt("ikonmeret").selected_text(nev(b.ikon_meret)).show_ui(ui, |ui| {
                    for m in [0, 16, 20, 24, 32, 48] {
                        ui.selectable_value(&mut b.ikon_meret, m, nev(m));
                    }
                });
            });
            ui.checkbox(&mut b.felkialto, "„!” a rejtett és a rendszerfájlok ikonján");
            ui.checkbox(&mut b.halvany, "A rejtett fájlok ikonja és neve halvány");
        }
        4 => {
            ui.label("A fájllista betűje:");
            betu_valaszto(ui, "lista_betu", &mut b.lista_betu, &mut b.betu);
            ui.add_space(6.0);
            ui.label("A főablak és a párbeszédablakok betűje:");
            betu_valaszto(ui, "fo_betu", &mut b.fo_betu, &mut b.fo_meret);
        }
        5 => {
            ui.label("Az ablak:");
            for (n, v) in [("Mint a Windows", Tema::Rendszer), ("Világos", Tema::Vilagos), ("Sötét", Tema::Sotet)] {
                ui.radio_value(&mut b.tema, v, n);
            }
            ui.add_space(4.0);
            ui.label("A fájllista:");
            for (n, z, s) in [("Zöld", true, false), ("Az ablakéval egyező", false, false), ("Saját színek", b.zold, true)] {
                let most = b.sajat_szin == s && (s || b.zold == z);
                if ui.radio(most, n).clicked() {
                    b.sajat_szin = s;
                    b.zold = z;
                }
            }
            ui.add_enabled_ui(b.sajat_szin, |ui| {
                for (i, n) in ["Háttér", "Szöveg", "Kurzor", "Kijelölt fájl"].iter().enumerate() {
                    ui.horizontal(|ui| {
                        ui.add_space(20.0);
                        ui.color_edit_button_srgb(&mut b.szin[i]);
                        ui.label(*n);
                    });
                }
            });
        }
        6 => {
            ui.label("Szerkesztő az F4-hez (program, teljes úttal, ha kell):");
            ui.add(TextEdit::singleline(&mut b.szerkeszto).desired_width(f32::INFINITY));
            ui.label("Nézőke az F3-hoz (üresen a program saját nézőkéje):");
            ui.add(TextEdit::singleline(&mut b.nezoke).desired_width(f32::INFINITY));
        }
        7 => {
            ui.label("Ha a fájl a célban már létezik, a kérdésnél az Enter:");
            ui.radio_value(&mut b.enter_felulir, false, "Kihagyás (abból nem lehet baj)");
            ui.radio_value(&mut b.enter_felulir, true, "Felülírás");
        }
        8 => {
            ui.label("Ha a listában betűt ütsz le:");
            ui.radio_value(&mut b.betu_parancs, false, "Keres a listában");
            ui.radio_value(&mut b.betu_parancs, true, "A parancssorba ír");
            ui.add_space(4.0);
            ui.label("Keresés:");
            ui.radio_value(&mut b.nevkezdet, true, "Csak a nevek elején");
            ui.radio_value(&mut b.nevkezdet, false, "A nevek elején, és ha ott nincs, bárhol a névben");
        }
        _ => {
            ui.label("Az Alt+F5 ezt ajánlja fel:");
            tomorites_ui(ui, &mut b.forma, &mut b.ero);
            ui.weak("Csomagoláskor is átállítható, a program megjegyzi az utolsó választást.");
        }
    }
}
