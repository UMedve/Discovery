//! Beállítások: Discovery.json az exe mellett.

use crate::fajl::Rend;
use crate::hetz::{Ero, Forma};
use crate::win;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub enum Tema {
    Rendszer,
    Vilagos,
    Sotet,
}

#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub enum Ikonok {
    Mind,
    Tipus,
    Nincs,
}

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct PanelMentes {
    pub fulek: Vec<PathBuf>,
    pub aktiv: usize,
    pub rend: Rend,
    pub csokkeno: bool,
}

impl Default for PanelMentes {
    fn default() -> Self {
        PanelMentes { fulek: vec![r"C:\".into()], aktiv: 0, rend: Rend::Nev, csokkeno: false }
    }
}

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Beall {
    pub tema: Tema,
    /// A lista zöld hátterű, mint a megszokott Total Commander.
    pub zold: bool,
    pub rejtett: bool,
    pub betu: f32,
    pub arany: f32,
    pub szerkeszto: String,
    pub kedvencek: Vec<PathBuf>,
    pub panelek: [PanelMentes; 2],
    pub aktiv: usize,
    pub meret: [f32; 2],
    pub teljes: bool,
    // Megjelenítés
    pub m_lista: bool,
    pub m_gombok: bool,
    pub ful_mindig: bool,
    pub ut_sor: bool,
    pub fejlec: bool,
    pub osszesito: bool,
    pub parancssor: bool,
    pub fgombok: bool,
    // Képernyő
    pub rendszer: bool,
    pub zarojel: bool,
    /// A jobb egérgomb kijelöl (nyomva tartva: helyi menü); különben mindig a helyi menü jön.
    pub jobb_kijelol: bool,
    /// Áthelyezés azonos meghajtón is másolással és összehasonlítással; különben ott csak átnevez.
    pub f6_masol: bool,
    /// A nem aktív panelen is látszik, hol áll a kurzor.
    pub masik_kurzor: bool,
    pub buborek: bool,
    /// A mappák mindig név szerint állnak, a fájlok rendezésétől függetlenül.
    pub mappa_nev: bool,
    /// Kiterjesztés, méret, dátum, attribútum szélessége; 0: automatikus.
    pub oszlop: [f32; 4],
    pub oszlop_lat: [bool; 4],
    pub ikonok: Ikonok,
    /// 0: a betűhöz igazodik.
    pub ikon_meret: u32,
    pub felkialto: bool,
    pub halvany: bool,
    pub lista_betu: String,
    pub fo_betu: String,
    pub fo_meret: f32,
    pub sajat_szin: bool,
    /// Háttér, szöveg, kurzor, kijelölt.
    pub szin: [[u8; 3]; 4],
    /// Külső nézőke; üresen a saját.
    pub nezoke: String,
    pub enter_felulir: bool,
    pub betu_parancs: bool,
    pub nevkezdet: bool,
    pub forma: Forma,
    pub ero: Ero,
    #[serde(skip)]
    pub ut: Option<PathBuf>,
    #[serde(skip)]
    pub mentett: String,
}

impl Default for Beall {
    fn default() -> Self {
        Beall {
            tema: Tema::Rendszer,
            zold: true,
            rejtett: true,
            betu: 14.0,
            arany: 0.5,
            szerkeszto: "notepad.exe".into(),
            kedvencek: vec![],
            panelek: Default::default(),
            aktiv: 0,
            meret: [1180.0, 760.0],
            teljes: false,
            m_lista: true,
            m_gombok: false,
            ful_mindig: false,
            ut_sor: true,
            fejlec: true,
            osszesito: true,
            parancssor: true,
            fgombok: true,
            rendszer: true,
            zarojel: true,
            jobb_kijelol: true,
            f6_masol: true,
            masik_kurzor: false,
            buborek: true,
            mappa_nev: true,
            oszlop: [0.0; 4],
            oszlop_lat: [true; 4],
            ikonok: Ikonok::Mind,
            ikon_meret: 0,
            felkialto: true,
            halvany: true,
            lista_betu: "Segoe UI".into(),
            fo_betu: "Segoe UI".into(),
            fo_meret: 13.0,
            sajat_szin: false,
            szin: [[0, 64, 60], [255, 255, 255], [0, 82, 112], [255, 208, 64]],
            nezoke: String::new(),
            enter_felulir: false,
            betu_parancs: false,
            nevkezdet: false,
            forma: Forma::Zip,
            ero: Ero::Normal,
            ut: None,
            mentett: String::new(),
        }
    }
}

impl Beall {
    pub fn betolt(ut: PathBuf) -> Beall {
        let mut b = match std::fs::read_to_string(&ut) {
            Ok(s) => match serde_json::from_str::<Beall>(&s) {
                Ok(b) => b,
                Err(_) => {
                    // A hibás fájl megmarad, nem írjuk felül szó nélkül.
                    let _ = win::atnevez(&ut, &ut.with_extension("hibas.json"), true);
                    Beall::default()
                }
            },
            Err(_) => Beall::default(),
        };
        b.arany = b.arany.clamp(0.15, 0.85);
        b.betu = b.betu.clamp(10.0, 24.0);
        b.fo_meret = b.fo_meret.clamp(10.0, 24.0);
        for o in &mut b.oszlop {
            *o = if *o > 0.0 { o.clamp(24.0, 400.0) } else { 0.0 };
        }
        b.aktiv = b.aktiv.min(1);
        for p in &mut b.panelek {
            if p.fulek.is_empty() {
                p.fulek.push(r"C:\".into());
            }
            p.aktiv = p.aktiv.min(p.fulek.len() - 1);
        }
        b.ut = Some(ut);
        b
    }

    /// Csak akkor ír, ha változott valami.
    pub fn ment(&mut self) -> Result<(), String> {
        let Some(ut) = &self.ut else { return Ok(()) };
        let s = serde_json::to_string_pretty(self).map_err(|e| e.to_string())?;
        if s == self.mentett {
            return Ok(());
        }
        let t = ut.with_extension("json.uj");
        std::fs::write(&t, &s)
            .and_then(|_| win::atnevez(&t, ut, true))
            .map_err(|e| format!("A beállítások nem menthetők: {}", crate::muvelet::hiba_szoveg(&e)))?;
        self.mentett = s;
        Ok(())
    }
}
