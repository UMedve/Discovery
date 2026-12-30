//! DXF-olvasó a nézőkéhez: felülnézeti vonalak, kitöltött sokszögek és feliratok.
//! Amit nem ismer, azt megszámolja, hogy a hiány látszódjon.

use crate::win;
use std::collections::{BTreeMap, HashMap};
use std::f64::consts::{PI, TAU};

pub type P = [f64; 2];
/// `None`: a háttértől függően fehér vagy fekete.
pub type Szin = Option<[u8; 3]>;

pub struct Vonal {
    pub szin: Szin,
    pub p: Vec<P>,
    pub toltott: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Felirat {
    pub szin: Szin,
    pub p: P,
    pub mag: f64,
    pub szog: f64,
    /// 0 bal, 0,5 közép, 1 jobb.
    pub viz: f32,
    /// 0 alapvonal, 1 alul, 2 közép, 3 felül.
    pub fug: u8,
    pub torde: f64,
    pub s: String,
}

#[derive(Default)]
pub struct Dxf {
    pub vonalak: Vec<Vonal>,
    pub feliratok: Vec<Felirat>,
    pub min: P,
    pub max: P,
    pub kimaradt: BTreeMap<String, usize>,
    pub csonka: bool,
    pontok: usize,
}

const PONTKORLAT: usize = 6_000_000;

type Par<'a> = (i32, &'a str);

#[derive(Clone, Copy)]
struct Ent<'a> {
    t: &'a str,
    p: &'a [Par<'a>],
}

impl<'a> Ent<'a> {
    fn s(&self, k: i32) -> Option<&'a str> {
        self.p.iter().find(|p| p.0 == k).map(|p| p.1)
    }
    fn f(&self, k: i32, a: f64) -> f64 {
        self.s(k).and_then(szam).unwrap_or(a)
    }
    fn i(&self, k: i32, a: i32) -> i32 {
        self.s(k).and_then(|s| s.trim().parse().ok()).unwrap_or(a)
    }
    fn p(&self, k: i32) -> P {
        [self.f(k, 0.0), self.f(k + 10, 0.0)]
    }
    /// Ismétlődő pontok (10/20, 10/20 …).
    fn pontok(&self, k: i32) -> Vec<P> {
        let mut v: Vec<P> = vec![];
        for (c, s) in self.p {
            if *c == k {
                v.push([szam(s).unwrap_or(0.0), 0.0]);
            } else if *c == k + 10
                && let Some(u) = v.last_mut()
            {
                u[1] = szam(s).unwrap_or(0.0);
            }
        }
        v
    }
    fn szamok(&self, k: i32) -> Vec<f64> {
        self.p.iter().filter(|p| p.0 == k).filter_map(|p| szam(p.1)).collect()
    }
}

fn szam(s: &str) -> Option<f64> {
    s.trim().parse().ok().filter(|x: &f64| x.is_finite())
}

/// x' = a·x + c·y + e; y' = b·x + d·y + f
#[derive(Clone, Copy)]
struct M([f64; 6]);

impl M {
    const E: M = M([1.0, 0.0, 0.0, 1.0, 0.0, 0.0]);
    fn at(&self, p: P) -> P {
        let m = &self.0;
        [m[0] * p[0] + m[2] * p[1] + m[4], m[1] * p[0] + m[3] * p[1] + m[5]]
    }
    fn szor(&self, b: M) -> M {
        let v = |x, y| [self.0[0] * x + self.0[2] * y, self.0[1] * x + self.0[3] * y];
        let (p, q, r) = (v(b.0[0], b.0[1]), v(b.0[2], b.0[3]), self.at([b.0[4], b.0[5]]));
        M([p[0], p[1], q[0], q[1], r[0], r[1]])
    }
    /// Az elem saját síkjából (OCS) felülnézetbe.
    fn sik(e: &Ent) -> M {
        let n = [e.f(210, 0.0), e.f(220, 0.0), e.f(230, 1.0)];
        let h = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt();
        if h < 1e-9 || (n[0] == 0.0 && n[1] == 0.0 && n[2] > 0.0) {
            return M::E;
        }
        let n = n.map(|x| x / h);
        let ker = |a: [f64; 3], b: [f64; 3]| [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]];
        let x = ker(if n[0].abs() < 1.0 / 64.0 && n[1].abs() < 1.0 / 64.0 { [0.0, 1.0, 0.0] } else { [0.0, 0.0, 1.0] }, n);
        let l = (x[0] * x[0] + x[1] * x[1] + x[2] * x[2]).sqrt();
        let x = x.map(|v| v / l);
        let y = ker(n, x);
        let z = e.f(38, e.f(30, 0.0));
        M([x[0], x[1], y[0], y[1], n[0] * z, n[1] * z])
    }
}

#[derive(Clone, Copy)]
struct Reteg {
    szin: i32,
    lathato: bool,
}

struct Blokk<'a> {
    alap: P,
    e: Vec<Ent<'a>>,
}

/// A beillesztő blokk öröksége.
#[derive(Clone, Copy)]
struct Kor<'a> {
    m: M,
    reteg: &'a str,
    szin: Szin,
}

struct Olvaso<'a> {
    retegek: HashMap<String, Reteg>,
    blokkok: HashMap<String, Blokk<'a>>,
    ki: Dxf,
}

/// Az AutoCAD 255 színe.
pub fn aci(i: i32) -> Szin {
    Some(match i {
        1 => [255, 0, 0],
        2 => [255, 255, 0],
        3 => [0, 255, 0],
        4 => [0, 255, 255],
        5 => [60, 90, 255],
        6 => [255, 0, 255],
        8 => [128, 128, 128],
        9 => [192, 192, 192],
        10..=249 => {
            let h = (i / 10 - 1) as f64 * 15.0 / 60.0;
            let v = [255.0, 165.0, 127.0, 76.0, 38.0][(i % 10 / 2) as usize];
            let also = if i % 2 == 1 { 0.5 } else { 0.0 };
            [5.0, 3.0, 1.0].map(|n: f64| {
                let k = (n + h) % 6.0;
                let t = 1.0 - k.min(4.0 - k).clamp(0.0, 1.0);
                (v * (also + (1.0 - also) * t)) as u8
            })
        }
        250..=255 => [[51; 3], [80; 3], [105; 3], [130; 3], [190; 3], [255; 3]][(i - 250) as usize],
        _ => return None,
    })
}

pub fn olvas(b: &[u8]) -> Result<Dxf, String> {
    if b.starts_with(b"AutoCAD Binary DXF") {
        return Err("bináris DXF, ezt a nézőke nem ismeri".into());
    }
    // 2007 óta UTF-8, előtte a fejlécben írt kódlap.
    let eleje = String::from_utf8_lossy(&b[..b.len().min(20000)]).into_owned();
    let lap = eleje.split("ANSI_").nth(1).and_then(|s| s.split(|c: char| !c.is_ascii_digit()).next()?.parse().ok()).unwrap_or(1250);
    let t = match std::str::from_utf8(b) {
        Ok(s) => s.to_string(),
        Err(_) => win::kodlapbol(b, lap),
    };
    let mut sorok = t.trim_start_matches('\u{feff}').lines();
    let mut p: Vec<Par> = vec![];
    while let (Some(k), Some(v)) = (sorok.next(), sorok.next()) {
        let Ok(k) = k.trim().parse() else {
            if p.is_empty() {
                return Err("nem DXF-fájl".into());
            }
            break;
        };
        p.push((k, v.trim_end_matches('\r')));
    }
    // Elemekre bontás a 0-s kódoknál.
    let mut e: Vec<Ent> = vec![];
    let hol: Vec<usize> = (0..p.len()).filter(|i| p[*i].0 == 0).collect();
    for (n, i) in hol.iter().enumerate() {
        e.push(Ent { t: p[*i].1.trim(), p: &p[i + 1..hol.get(n + 1).copied().unwrap_or(p.len())] });
    }
    let mut o = Olvaso { retegek: HashMap::new(), blokkok: HashMap::new(), ki: Dxf::default() };
    let mut fo = vec![];
    let mut szakasz = "";
    let mut blokk: Option<(String, Blokk)> = None;
    for x in e {
        match (x.t, szakasz) {
            ("SECTION", _) => szakasz = x.s(2).unwrap_or("").trim(),
            ("ENDSEC", _) => szakasz = "",
            ("LAYER", "TABLES") => {
                let sz = x.i(62, 7);
                o.retegek.insert(kis(x.s(2)), Reteg { szin: sz.abs(), lathato: sz >= 0 && x.i(70, 0) & 1 == 0 });
            }
            ("BLOCK", "BLOCKS") => blokk = Some((kis(x.s(2)), Blokk { alap: x.p(10), e: vec![] })),
            ("ENDBLK", "BLOCKS") => {
                if let Some((n, b)) = blokk.take() {
                    o.blokkok.insert(n, b);
                }
            }
            (_, "BLOCKS") => {
                if let Some((_, b)) = &mut blokk {
                    b.e.push(x);
                }
            }
            (_, "ENTITIES") => fo.push(x),
            _ => {}
        }
    }
    let k = Kor { m: M::E, reteg: "0", szin: None };
    // A modell kell; ha üres, akkor a papírtér.
    let (papir, modell): (Vec<Ent>, Vec<Ent>) = fo.iter().partition(|x| x.i(67, 0) == 1);
    o.rajzol(&modell, k, 0);
    if o.ki.vonalak.is_empty() && o.ki.feliratok.is_empty() {
        o.rajzol(&papir, k, 0);
    }
    let mut d = o.ki;
    if d.vonalak.is_empty() && d.feliratok.is_empty() {
        return Err("nincs benne megjeleníthető rajz".into());
    }
    (d.min, d.max) = ([f64::MAX; 2], [f64::MIN; 2]);
    for p in d.vonalak.iter().flat_map(|v| &v.p).chain(d.feliratok.iter().map(|f| &f.p)) {
        for i in 0..2 {
            d.min[i] = d.min[i].min(p[i]);
            d.max[i] = d.max[i].max(p[i]);
        }
    }
    Ok(d)
}

fn kis(s: Option<&str>) -> String {
    s.unwrap_or("").trim().to_lowercase()
}

/// Körív pontjai; a szögek radiánban, `szog` előjeles.
fn iv(c: P, r: f64, tol: f64, szog: f64) -> Vec<P> {
    let n = ((szog.abs() / (PI / 60.0)).ceil() as usize).clamp(1, 480);
    (0..=n).map(|i| tol + szog * i as f64 / n as f64).map(|a| [c[0] + r * a.cos(), c[1] + r * a.sin()]).collect()
}

/// Vonallánc ívelt szakaszokkal (bulge = az ívszög negyedének tangense).
fn lanc(p: &[(P, f64)], zart: bool) -> Vec<P> {
    let Some(elso) = p.first() else { return vec![] };
    let mut v = vec![elso.0];
    for i in 0..if zart { p.len() } else { p.len() - 1 } {
        let ((a, b), (q, _)) = (p[i], p[(i + 1) % p.len()]);
        let (dx, dy) = (q[0] - a[0], q[1] - a[1]);
        if b.abs() > 1e-9 && dx.hypot(dy) > 1e-12 {
            let t = (1.0 - b * b) / (4.0 * b);
            let c = [(a[0] + q[0]) / 2.0 - dy * t, (a[1] + q[1]) / 2.0 + dx * t];
            v.extend(&iv(c, (a[0] - c[0]).hypot(a[1] - c[1]), (a[1] - c[1]).atan2(a[0] - c[0]), 4.0 * b.atan())[1..]);
        }
        v.push(q);
    }
    v
}

fn nurbs(fok: usize, cs: &[f64], p: &[P], su: &[f64]) -> Vec<P> {
    let n = p.len();
    if fok == 0 || n <= fok || cs.len() < n + fok + 1 {
        return p.to_vec();
    }
    let (t0, t1) = (cs[fok], cs[n]);
    let db = (n * 10).clamp(16, 4000);
    (0..=db)
        .map(|i| {
            let t = t0 + (t1 - t0) * i as f64 / db as f64;
            let k = (fok..n).rev().find(|k| cs[*k] <= t && cs[*k] < cs[*k + 1]).unwrap_or(fok);
            let mut d: Vec<[f64; 3]> = (0..=fok)
                .map(|j| {
                    let (q, w) = (p[k - fok + j], su.get(k - fok + j).copied().unwrap_or(1.0));
                    [q[0] * w, q[1] * w, w]
                })
                .collect();
            for r in 1..=fok {
                for j in (r..=fok).rev() {
                    let (a, b) = (cs[k - fok + j], cs[k + 1 + j - r]);
                    let s = if b > a { (t - a) / (b - a) } else { 0.0 };
                    d[j] = std::array::from_fn(|x| d[j - 1][x] * (1.0 - s) + d[j][x] * s);
                }
            }
            let w = if d[fok][2].abs() < 1e-12 { 1.0 } else { d[fok][2] };
            [d[fok][0] / w, d[fok][1] / w]
        })
        .collect()
}

/// `%%c`, `\U+00D8` és társai.
fn jelek(s: &str) -> String {
    let mut s = s.to_string();
    for (a, b) in [("%%c", "Ø"), ("%%C", "Ø"), ("%%d", "°"), ("%%D", "°"), ("%%p", "±"), ("%%P", "±"), ("%%u", ""), ("%%U", ""), ("%%o", ""), ("%%O", "")] {
        s = s.replace(a, b);
    }
    let mut ki = String::new();
    let mut r = s.as_str();
    while let Some(i) = r.find("\\U+") {
        ki += &r[..i];
        let h = r.get(i + 3..i + 7).and_then(|h| u32::from_str_radix(h, 16).ok()).and_then(char::from_u32);
        match h {
            Some(c) => {
                ki.push(c);
                r = &r[i + 7..];
            }
            None => {
                ki += "\\U+";
                r = &r[i + 3..];
            }
        }
    }
    ki + r
}

/// Az MTEXT formázó jelei nélkül.
pub fn mtext(s: &str) -> String {
    let s = jelek(s);
    let mut c = s.chars().peekable();
    let mut ki = String::new();
    while let Some(x) = c.next() {
        match x {
            '{' | '}' => {}
            '^' if matches!(c.peek(), Some('I' | 'J' | 'M')) => {
                let k = c.next();
                ki.push(if k == Some('J') { '\n' } else { ' ' });
            }
            '\\' => match c.next() {
                Some('P' | 'X') => ki.push('\n'),
                Some('~') => ki.push(' '),
                Some(k @ ('\\' | '{' | '}')) => ki.push(k),
                Some('S') => {
                    for k in c.by_ref().take_while(|k| *k != ';') {
                        ki.push(if matches!(k, '^' | '#') { '/' } else { k });
                    }
                }
                Some('L' | 'l' | 'O' | 'o' | 'K' | 'k' | 'N') | None => {}
                Some(_) => c.by_ref().take_while(|k| *k != ';').for_each(drop),
            },
            x => ki.push(x),
        }
    }
    ki
}

impl<'a> Olvaso<'a> {
    fn szin(&self, e: &Ent, k: &Kor, reteg: &str) -> Szin {
        if let Some(c) = e.s(420).and_then(|s| s.trim().parse::<u32>().ok()) {
            return Some([(c >> 16) as u8, (c >> 8) as u8, c as u8]);
        }
        match e.i(62, 256) {
            0 => k.szin,
            256 => aci(self.retegek.get(&reteg.to_lowercase()).map_or(7, |r| r.szin)),
            i => aci(i),
        }
    }

    fn ad(&mut self, szin: Szin, m: &M, p: &[P], toltott: bool) {
        if p.is_empty() || p.iter().flatten().any(|x| x.abs() > 1e15) {
            return;
        }
        self.ki.pontok += p.len();
        self.ki.vonalak.push(Vonal { szin, p: p.iter().map(|q| m.at(*q)).collect(), toltott });
    }

    fn rajzol(&mut self, e: &[Ent<'a>], k: Kor<'a>, mely: usize) {
        let mut i = 0;
        while i < e.len() {
            let x = e[i];
            i += 1;
            if self.ki.pontok > PONTKORLAT {
                self.ki.csonka = true;
                return;
            }
            let sajat = x.s(8).unwrap_or("0").trim();
            let reteg = if sajat == "0" { k.reteg } else { sajat };
            // A vonallánc csúcsai külön elemek.
            let mut csucs: &[Ent] = &[];
            if x.t == "POLYLINE" {
                let v = i + e[i..].iter().position(|y| y.t != "VERTEX").unwrap_or(e.len() - i);
                csucs = &e[i..v];
                i = v;
            }
            if x.i(60, 0) == 1 || self.retegek.get(&reteg.to_lowercase()).is_some_and(|r| !r.lathato) {
                continue;
            }
            let sz = self.szin(&x, &k, reteg);
            let vil = k.m;
            let m = vil.szor(M::sik(&x));
            match x.t {
                "LINE" => self.ad(sz, &vil, &[x.p(10), x.p(11)], false),
                "POINT" => self.ad(sz, &vil, &[x.p(10)], false),
                "CIRCLE" => self.ad(sz, &m, &iv(x.p(10), x.f(40, 0.0), 0.0, TAU), false),
                "ARC" => {
                    let (a, b) = (x.f(50, 0.0).to_radians(), x.f(51, 360.0).to_radians());
                    let s = (b - a).rem_euclid(TAU);
                    self.ad(sz, &m, &iv(x.p(10), x.f(40, 0.0), a, if s < 1e-9 { TAU } else { s }), false);
                }
                "ELLIPSE" => {
                    let (c, f, r) = (x.p(10), x.p(11), x.f(40, 1.0) * x.f(230, 1.0).signum());
                    let (a, mut b) = (x.f(41, 0.0), x.f(42, TAU));
                    if b <= a {
                        b += TAU;
                    }
                    let v: Vec<P> = iv([0.0; 2], 1.0, a, b - a).iter().map(|q| [c[0] + f[0] * q[0] - f[1] * r * q[1], c[1] + f[1] * q[0] + f[0] * r * q[1]]).collect();
                    self.ad(sz, &vil, &v, false);
                }
                "LWPOLYLINE" => {
                    let mut v: Vec<(P, f64)> = vec![];
                    for (c, s) in x.p {
                        let s = szam(s).unwrap_or(0.0);
                        match (*c, v.last_mut()) {
                            (10, _) => v.push(([s, 0.0], 0.0)),
                            (20, Some(u)) => u.0[1] = s,
                            (42, Some(u)) => u.1 = s,
                            _ => {}
                        }
                    }
                    self.ad(sz, &m, &lanc(&v, x.i(70, 0) & 1 == 1), false);
                }
                "POLYLINE" => {
                    let f = x.i(70, 0);
                    if f & 64 != 0 {
                        // Lapháló: a csúcsok után a lapok, sorszámmal.
                        let p: Vec<P> = csucs.iter().filter(|v| v.i(70, 0) & 64 != 0).map(|v| v.p(10)).collect();
                        for l in csucs.iter().filter(|v| v.i(70, 0) & 64 == 0) {
                            let n: Vec<i32> = (71..75).map(|c| l.i(c, 0)).take_while(|n| *n != 0).collect();
                            for (j, a) in n.iter().enumerate() {
                                let b = n[(j + 1) % n.len()];
                                if *a > 0 && let (Some(a), Some(b)) = (p.get(*a as usize - 1), p.get(b.unsigned_abs() as usize - 1)) {
                                    self.ad(sz, &vil, &[*a, *b], false);
                                }
                            }
                        }
                    } else {
                        // 16: a simított görbe vezérlőpontja, nem része a vonalnak.
                        let v: Vec<(P, f64)> = csucs.iter().filter(|v| v.i(70, 0) & 16 == 0).map(|v| (v.p(10), v.f(42, 0.0))).collect();
                        self.ad(sz, if f & 24 != 0 { &vil } else { &m }, &lanc(&v, f & 1 == 1), false);
                    }
                }
                "SPLINE" => {
                    let p = x.pontok(10);
                    let v = if p.is_empty() { x.pontok(11) } else { nurbs(x.i(71, 3).clamp(0, 25) as usize, &x.szamok(40), &p, &x.szamok(41)) };
                    self.ad(sz, &vil, &v, false);
                }
                "LEADER" => self.ad(sz, &vil, &x.pontok(10), false),
                "SOLID" | "TRACE" | "3DFACE" => {
                    let (a, b, c) = (x.p(10), x.p(11), x.p(12));
                    let d = if x.s(13).is_some() { x.p(13) } else { c };
                    if x.t == "3DFACE" {
                        self.ad(sz, &vil, &[a, b, c, d, a], false);
                    } else {
                        self.ad(sz, &m, &[a, b, d, c], true);
                    }
                }
                "HATCH" => self.sraffozas(&x, sz, &m),
                "TEXT" | "ATTRIB" | "MTEXT" => self.felirat(&x, sz, &vil, &m),
                "INSERT" | "DIMENSION" => {
                    let nev = kis(x.s(2));
                    // A blokkot kivesszük, amíg rajzoljuk: így önmagát sem tartalmazhatja végtelenül.
                    let Some(b) = self.blokkok.remove(&nev) else {
                        *self.ki.kimaradt.entry(x.t.into()).or_default() += 1;
                        continue;
                    };
                    let kor = |m| Kor { m, reteg, szin: sz };
                    if x.t == "DIMENSION" {
                        self.rajzol(&b.e, kor(vil), mely + 1);
                    } else if mely < 24 {
                        let p = x.p(10);
                        let (s, c) = x.f(50, 0.0).to_radians().sin_cos();
                        let (sx, sy) = (x.f(41, 1.0), x.f(42, 1.0));
                        let forg = M([c, s, -s, c, p[0], p[1]]);
                        let (o, sor) = (x.i(70, 1).clamp(1, 1000), x.i(71, 1).clamp(1, 1000));
                        for a in 0..o {
                            for r in 0..sor {
                                let lep = M([sx, 0.0, 0.0, sy, a as f64 * x.f(44, 0.0) - sx * b.alap[0], r as f64 * x.f(45, 0.0) - sy * b.alap[1]]);
                                self.rajzol(&b.e, kor(m.szor(forg).szor(lep)), mely + 1);
                            }
                        }
                    }
                    self.blokkok.insert(nev, b);
                }
                "SEQEND" | "VERTEX" | "VIEWPORT" | "ATTDEF" => {}
                t => *self.ki.kimaradt.entry(t.to_string()).or_default() += 1,
            }
        }
    }

    /// Csak a határvonal; a minta és a kitöltés nem.
    fn sraffozas(&mut self, x: &Ent, sz: Szin, m: &M) {
        let Some(k) = x.p.iter().position(|p| p.0 == 91) else { return };
        let mut p = x.p[k + 1..].iter().peekable();
        let n = |s: &str| szam(s).unwrap_or(0.0);
        while let Some((c, v)) = p.next() {
            if matches!(c, 75 | 76 | 98) {
                return;
            }
            if *c != 92 {
                continue;
            }
            if n(v) as i32 & 2 != 0 {
                let (mut l, mut zart) = (vec![], true);
                while let Some((c, v)) = p.next_if(|q| !matches!(q.0, 92 | 97 | 75)) {
                    match (*c, l.last_mut()) {
                        (73, _) => zart = n(v) != 0.0,
                        (10, _) => l.push(([n(v), 0.0], 0.0)),
                        (20, Some((q, _))) => q[1] = n(v),
                        (42, Some((_, b))) => *b = n(v),
                        _ => {}
                    }
                }
                self.ad(sz, m, &lanc(&l, zart), false);
                continue;
            }
            // Élek: 72 = 1 szakasz, 2 körív, 3 ellipszisív, 4 görbe.
            let mut el: Vec<(i32, Vec<Par>)> = vec![];
            while let Some(q) = p.next_if(|q| !matches!(q.0, 92 | 97 | 75)) {
                match (q.0, el.last_mut()) {
                    (72, _) => el.push((n(q.1) as i32, vec![])),
                    (_, Some(e)) => e.1.push(*q),
                    _ => {}
                }
            }
            for (t, a) in el {
                let e = Ent { t: "", p: &a };
                let v = match t {
                    1 => vec![e.p(10), e.p(11)],
                    2 | 3 => {
                        let irany = if e.i(73, 1) == 0 { -1.0 } else { 1.0 };
                        let (a, b) = (e.f(50, 0.0).to_radians(), e.f(51, 360.0).to_radians());
                        let s = if (b - a).abs() < 1e-9 { TAU } else { b - a };
                        if t == 2 {
                            iv(e.p(10), e.f(40, 0.0), a * irany, s * irany)
                        } else {
                            let (c, f, r) = (e.p(10), e.p(11), e.f(40, 1.0));
                            iv([0.0; 2], 1.0, a * irany, s * irany).iter().map(|q| [c[0] + f[0] * q[0] - f[1] * r * q[1], c[1] + f[1] * q[0] + f[0] * r * q[1]]).collect()
                        }
                    }
                    _ => nurbs(e.i(94, 3).clamp(0, 25) as usize, &e.szamok(40), &e.pontok(10), &e.szamok(42)),
                };
                self.ad(sz, m, &v, false);
            }
        }
    }

    fn felirat(&mut self, x: &Ent, szin: Szin, vil: &M, sik: &M) {
        // 70 & 1: rejtett attribútum.
        if x.t == "ATTRIB" && x.i(70, 0) & 1 != 0 {
            return;
        }
        let mt = x.t == "MTEXT";
        let (m, p, viz, fug, irany, s);
        if mt {
            m = vil;
            let a = x.i(71, 1).clamp(1, 9) - 1;
            (p, viz, fug) = (x.p(10), (a % 3) as f32 / 2.0, [3, 2, 1][(a / 3) as usize]);
            let sz = x.f(50, 0.0).to_radians();
            irany = if x.s(11).is_some() { x.p(11) } else { [sz.cos(), sz.sin()] };
            s = mtext(&x.p.iter().filter(|p| p.0 == 3).chain(x.p.iter().find(|p| p.0 == 1)).map(|p| p.1).collect::<String>());
        } else {
            m = sik;
            let (h, v) = (x.i(72, 0), x.i(if x.t == "ATTRIB" { 74 } else { 73 }, 0).clamp(0, 3) as u8);
            let igazit = (h != 0 || v != 0) && !matches!(h, 3 | 5) && x.s(11).is_some();
            p = x.p(if igazit { 11 } else { 10 });
            (viz, fug) = match h {
                1 => (0.5, v),
                2 => (1.0, v),
                4 => (0.5, 2),
                _ => (0.0, v),
            };
            let sz = x.f(50, 0.0).to_radians();
            irany = [sz.cos(), sz.sin()];
            s = jelek(x.s(1).unwrap_or(""));
        }
        if s.trim().is_empty() {
            return;
        }
        let (o, a) = (m.at(p), m.at([p[0] + irany[0], p[1] + irany[1]]));
        // A magasság az írásra merőlegesen nyúlik a blokkal együtt.
        let b = m.at([p[0] - irany[1], p[1] + irany[0]]);
        let l = irany[0].hypot(irany[1]).max(1e-12);
        let nagy = (b[0] - o[0]).hypot(b[1] - o[1]) / l;
        self.ki.pontok += s.len();
        self.ki.feliratok.push(Felirat {
            szin,
            p: o,
            mag: x.f(40, 2.5) * nagy,
            szog: (a[1] - o[1]).atan2(a[0] - o[0]),
            viz,
            fug,
            torde: if mt { x.f(41, 0.0) * nagy } else { 0.0 },
            s,
        });
    }
}
