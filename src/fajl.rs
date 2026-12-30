//! Mappák beolvasása, rendezés, kiírás.

use crate::{muvelet, win};
use chrono::{DateTime, Local};
use serde::{Deserialize, Serialize};
use std::fs;
use std::os::windows::fs::MetadataExt;
use std::path::Path;
use std::time::SystemTime;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Elem {
    pub nev: String,
    pub mappa: bool,
    pub meret: u64,
    pub ido: Option<SystemTime>,
    /// Windows-jellemzők (1 írásvédett, 2 rejtett, 4 rendszer, 32 archív).
    pub attr: u32,
    pub link: bool,
}

impl Elem {
    pub fn szulo(&self) -> bool {
        self.nev == ".."
    }
    pub fn rejtett(&self) -> bool {
        self.attr & 6 != 0
    }
    /// Csak a felhőben van meg (iCloud, OneDrive): a tartalmához előbb le kell tölteni.
    pub fn felhoben(&self) -> bool {
        self.attr & (0x1000 | 0x4_0000 | 0x40_0000) != 0
    }
    /// „rahs”, mint a Total Commanderben; „o”: csak a felhőben van meg.
    pub fn attr_szoveg(&self) -> String {
        [(1, 'r'), (32, 'a'), (2, 'h'), (4, 's')].iter().map(|(b, c)| if self.attr & b != 0 { *c } else { '-' }).chain(self.felhoben().then_some('o')).collect()
    }
    /// Kiterjesztés; mappának és a ponttal kezdődő névnek nincs.
    pub fn kit(&self) -> &str {
        match self.nev.rsplit_once('.') {
            Some((a, b)) if !self.mappa && !a.is_empty() => b,
            _ => "",
        }
    }
    pub fn torzs(&self) -> &str {
        let k = self.kit();
        if k.is_empty() { &self.nev } else { &self.nev[..self.nev.len() - k.len() - 1] }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub enum Rend {
    Nev,
    Kit,
    Meret,
    Ido,
}

pub fn beolvas(p: &Path) -> Result<Vec<Elem>, String> {
    let d = fs::read_dir(win::hosszu(p)).map_err(|e| muvelet::hiba_szoveg(&e))?;
    let mut v = vec![];
    for e in d {
        let e = e.map_err(|e| muvelet::hiba_szoveg(&e))?;
        let Ok(m) = e.metadata() else { continue };
        let link = m.is_symlink();
        // 0x10: a hivatkozott mappa is mappaként jelenik meg, be lehet lépni.
        let mappa = m.file_attributes() & 0x10 != 0;
        v.push(Elem {
            nev: e.file_name().to_string_lossy().into_owned(),
            mappa,
            meret: if mappa { 0 } else { m.len() },
            ido: m.modified().ok(),
            attr: m.file_attributes(),
            link,
        });
    }
    Ok(v)
}

fn ekezet_nelkul(c: char) -> char {
    match c {
        'á' | 'ä' | 'à' | 'â' => 'a',
        'é' | 'è' | 'ë' | 'ê' => 'e',
        'í' | 'î' => 'i',
        'ó' | 'ö' | 'ő' | 'ô' => 'o',
        'ú' | 'ü' | 'ű' => 'u',
        _ => c,
    }
}

/// Rendezőkulcs: kis- és nagybetű, ékezet nem számít, a számok érték szerint állnak (2 < 10).
pub fn kulcs(n: &str) -> String {
    let k: Vec<char> = n.chars().flat_map(char::to_lowercase).map(ekezet_nelkul).collect();
    let mut s = String::with_capacity(n.len() + 8);
    let mut i = 0;
    while i < k.len() {
        if k[i].is_ascii_digit() {
            let mut j = i;
            while j < k.len() && k[j].is_ascii_digit() {
                j += 1;
            }
            let mut e = i;
            while e + 1 < j && k[e] == '0' {
                e += 1;
            }
            s.push('0');
            s.push(char::from_u32(0x100 + (j - e) as u32).unwrap_or('\u{fff}'));
            s.extend(&k[e..j]);
            i = j;
        } else {
            s.push(k[i]);
            i += 1;
        }
    }
    s
}

/// Mappák elöl; `mappa_nev`: mindig név szerint növekvőben (mint a Total Commanderben). A „..” az első.
pub fn rendez(v: &mut [Elem], r: Rend, csokkeno: bool, mappa_nev: bool) {
    v.sort_by_cached_key(|e| (kulcs(&e.nev), e.nev.clone()));
    match r {
        Rend::Nev => {}
        Rend::Kit => v.sort_by_cached_key(|e| e.kit().to_lowercase()),
        Rend::Meret => v.sort_by_key(|e| e.meret),
        Rend::Ido => v.sort_by_key(|e| e.ido),
    }
    if csokkeno {
        v.reverse();
    }
    v.sort_by_key(|e| (!e.szulo(), !e.mappa));
    if !mappa_nev {
        return;
    }
    let n = v.iter().take_while(|e| e.mappa).count();
    v[..n].sort_by_cached_key(|e| (!e.szulo(), kulcs(&e.nev), e.nev.clone()));
}

/// 1234567 → „1 234 567”
pub fn szam(n: u64) -> String {
    let s = n.to_string();
    let mut k = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i) % 3 == 0 {
            k.push('\u{a0}');
        }
        k.push(c);
    }
    k
}

pub fn meret(n: u64) -> String {
    const E: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];
    let (mut x, mut i) = (n as f64, 0);
    while x >= 999.95 && i < 4 {
        x /= 1024.0;
        i += 1;
    }
    if i == 0 || x >= 100.0 { format!("{x:.0} {}", E[i]) } else { format!("{x:.1} {}", E[i]).replace('.', ",") }
}

pub fn ido(t: Option<SystemTime>) -> String {
    t.map(|t| DateTime::<Local>::from(t).format("%Y.%m.%d %H:%M").to_string()).unwrap_or_default()
}
