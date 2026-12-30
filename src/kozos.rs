//! Amit a Discovery és az önkicsomagoló (kicsomagolo/) közösen használ.

use std::io::{self, Read, Seek, SeekFrom, Write};

/// Fájl- vagy mappanév, amelyet a Windows gond nélkül kezel; ha nem, miért nem.
pub fn nev_hiba(n: &str) -> Option<&'static str> {
    if n.trim().is_empty() || n == "." || n == ".." {
        return Some("Nincs név megadva.");
    }
    if n.chars().any(|c| c < ' ' || "<>:\"/\\|?*".contains(c)) {
        return Some("A név nem tartalmazhatja ezeket: < > : \" / \\ | ? *");
    }
    if n.ends_with('.') || n.ends_with(' ') {
        return Some("A név végén nem állhat pont vagy szóköz.");
    }
    let t = n.split('.').next().unwrap_or("").trim_end().to_uppercase();
    let szamos = |e: &str| t.strip_prefix(e).is_some_and(|m| m.len() == 1 && matches!(m.as_bytes()[0], b'1'..=b'9'));
    if ["CON", "PRN", "AUX", "NUL"].contains(&t.as_str()) || szamos("COM") || szamos("LPT") {
        return Some("Ez a Windows által lefoglalt név.");
    }
    None
}

/// Tömörítőben álló név `/`-rel, a végén `/` nélkül; veszélyes vagy érvénytelen névre semmi.
pub fn biztonsagos(n: &str) -> Option<String> {
    let n = n.replace('\\', "/");
    let n = n.strip_suffix('/').unwrap_or(&n);
    n.split('/').all(|r| nev_hiba(r).is_none()).then(|| n.to_string())
}

pub const HETZ_JEL: [u8; 6] = [b'7', b'z', 0xBC, 0xAF, 0x27, 0x1C];

/// Hol kezdődik a fájlban a 7z adat: az elején, vagy önkicsomagolónál a program után.
pub fn hetz_kezdet<R: Read + Seek>(f: &mut R) -> io::Result<Option<u64>> {
    let mut fej = [0u8; 64];
    f.seek(SeekFrom::Start(0))?;
    let mut n = 0;
    while n < 64 {
        match f.read(&mut fej[n..])? {
            0 => break,
            k => n += k,
        }
    }
    if fej.starts_with(&HETZ_JEL) {
        return Ok(Some(0));
    }
    if n < 64 || !fej.starts_with(b"MZ") {
        return Ok(None);
    }
    // A program vége: az utolsó szakasz vége a PE-fejlécből.
    let pe = u32::from_le_bytes([fej[60], fej[61], fej[62], fej[63]]) as u64;
    let mut p = [0u8; 24];
    f.seek(SeekFrom::Start(pe))?;
    if f.read_exact(&mut p).is_err() || &p[..4] != b"PE\0\0" {
        return Ok(None);
    }
    let db = u16::from_le_bytes([p[6], p[7]]) as u64;
    let opt = u16::from_le_bytes([p[20], p[21]]) as u64;
    let mut vege = 0u64;
    for i in 0..db {
        let mut s = [0u8; 40];
        f.seek(SeekFrom::Start(pe + 24 + opt + i * 40))?;
        if f.read_exact(&mut s).is_err() {
            return Ok(None);
        }
        let n = |o: usize| u32::from_le_bytes([s[o], s[o + 1], s[o + 2], s[o + 3]]) as u64;
        vege = vege.max(n(16) + n(20));
    }
    // Más önkicsomagolók a program és az adat közé egy rövid leírást is tesznek.
    let mut b = vec![];
    f.seek(SeekFrom::Start(vege))?;
    f.take(1 << 20).read_to_end(&mut b)?;
    Ok(b.windows(6).position(|w| w == HETZ_JEL).map(|i| vege + i as u64))
}

/// Egy fájl `alap`-tól kezdődő része, mintha önálló fájl volna.
pub struct Eltolt<F> {
    pub f: F,
    pub alap: u64,
}

impl<F: Seek> Eltolt<F> {
    pub fn uj(mut f: F, alap: u64) -> io::Result<Self> {
        f.seek(SeekFrom::Start(alap))?;
        Ok(Eltolt { f, alap })
    }
}

impl<F: Read> Read for Eltolt<F> {
    fn read(&mut self, b: &mut [u8]) -> io::Result<usize> {
        self.f.read(b)
    }
}

impl<F: Write> Write for Eltolt<F> {
    fn write(&mut self, b: &[u8]) -> io::Result<usize> {
        self.f.write(b)
    }
    fn flush(&mut self) -> io::Result<()> {
        self.f.flush()
    }
}

impl<F: Seek> Seek for Eltolt<F> {
    fn seek(&mut self, h: SeekFrom) -> io::Result<u64> {
        let h = match h {
            SeekFrom::Start(n) => SeekFrom::Start(self.alap.checked_add(n).ok_or(io::ErrorKind::InvalidInput)?),
            h => h,
        };
        self.f.seek(h)?.checked_sub(self.alap).ok_or_else(|| io::ErrorKind::InvalidInput.into())
    }
}
