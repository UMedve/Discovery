//! Nagyítható, húzható kép a nézőkében: DXF-rajz, vagy az Apple-fájl előnézeti képe.

use crate::dxf::{Dxf, Szin};
use eframe::egui::{self, Color32, FontId, Key, Pos2, Rect, Sense, Shape, Vec2, epaint, pos2, vec2};
use std::sync::Arc;

/// A nézet: melyik pont van középen, és hány képpont egy egység. Az Y felfelé nő.
#[derive(Clone, Copy, PartialEq, Default)]
struct Nezet {
    koz: [f64; 2],
    sk: f64,
}

pub enum Tartalom {
    Rajz(Box<Dxf>),
    Kep(egui::ColorImage, Option<egui::TextureHandle>),
}

pub struct Vaszon {
    pub t: Tartalom,
    n: Nezet,
    r: Rect,
    kesz: Option<(Nezet, Rect, bool, Arc<epaint::Mesh>)>,
}

impl Vaszon {
    pub fn uj(t: Tartalom) -> Vaszon {
        Vaszon { t, n: Default::default(), r: Rect::NOTHING, kesz: None }
    }

    fn hatar(&self) -> ([f64; 2], [f64; 2]) {
        match &self.t {
            Tartalom::Rajz(d) => (d.min, d.max),
            Tartalom::Kep(k, _) => ([0.0, -(k.resolution()[1] as f64)], [k.resolution()[0] as f64, 0.0]),
        }
    }

    pub fn illeszt(&mut self) {
        let (a, b) = self.hatar();
        self.n.koz = [(a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0];
        let sk = |i: usize, m: f32| (m as f64 * 0.94) / (b[i] - a[i]).max(1e-9);
        self.n.sk = sk(0, self.r.width()).min(sk(1, self.r.height()));
        if matches!(self.t, Tartalom::Kep(..)) {
            self.n.sk = self.n.sk.min(2.0);
        }
    }

    fn nagyit(&mut self, k: f64, hol: Pos2) {
        let d = hol - self.r.center();
        let (a, b) = self.hatar();
        let alap = self.r.width() as f64 / (b[0] - a[0]).max(b[1] - a[1]).max(1e-9);
        let uj = (self.n.sk * k).clamp(alap * 0.02, alap * 1e6);
        // A kurzor alatti pont a helyén marad.
        self.n.koz[0] += d.x as f64 * (1.0 / self.n.sk - 1.0 / uj);
        self.n.koz[1] -= d.y as f64 * (1.0 / self.n.sk - 1.0 / uj);
        self.n.sk = uj;
    }

    fn tol(&mut self, d: Vec2) {
        self.n.koz[0] -= d.x as f64 / self.n.sk;
        self.n.koz[1] += d.y as f64 / self.n.sk;
    }

    pub fn bill(&mut self, k: Key) {
        let (x, y) = (self.r.width() * 0.15, self.r.height() * 0.15);
        match k {
            Key::ArrowLeft => self.tol(vec2(x, 0.0)),
            Key::ArrowRight => self.tol(vec2(-x, 0.0)),
            Key::ArrowUp => self.tol(vec2(0.0, y)),
            Key::ArrowDown => self.tol(vec2(0.0, -y)),
            Key::PageUp => self.tol(vec2(0.0, y * 5.0)),
            Key::PageDown | Key::Space => self.tol(vec2(0.0, -y * 5.0)),
            Key::Plus | Key::Equals => self.nagyit(1.25, self.r.center()),
            Key::Minus => self.nagyit(0.8, self.r.center()),
            Key::Home => self.illeszt(),
            _ => {}
        }
    }

    pub fn ui(&mut self, ui: &mut egui::Ui) {
        let (r, v) = ui.allocate_exact_size(ui.available_size(), Sense::click_and_drag());
        let elso = self.n.sk == 0.0;
        self.r = r;
        if (elso && r.is_positive()) || v.double_clicked() {
            self.illeszt();
        }
        if self.n.sk <= 0.0 {
            return;
        }
        self.tol(v.drag_delta());
        // A görgő gombja is húz, mint az Allplanben.
        if v.contains_pointer() {
            let (g, z, h) = ui.input(|i| (i.smooth_scroll_delta().y, i.zoom_delta(), i.pointer.hover_pos()));
            if let Some(h) = h
                && (g != 0.0 || z != 1.0)
            {
                self.nagyit((g as f64 * 0.004).exp() * z as f64, h);
            }
        }
        let n = self.n;
        let ki = |p: [f64; 2]| pos2(r.center().x + ((p[0] - n.koz[0]) * n.sk) as f32, r.center().y - ((p[1] - n.koz[1]) * n.sk) as f32);
        let f = ui.painter().with_clip_rect(r);
        let sotet = ui.visuals().dark_mode;
        match &mut self.t {
            Tartalom::Kep(k, tx) => {
                let t = tx.get_or_insert_with(|| ui.ctx().load_texture("nezo", k.clone(), egui::TextureOptions::LINEAR));
                let h = Rect::from_min_max(ki([0.0; 2]), ki([k.resolution()[0] as f64, -(k.resolution()[1] as f64)]));
                f.rect_filled(h, 0.0, Color32::WHITE);
                f.image(t.id(), h, Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0)), Color32::WHITE);
            }
            Tartalom::Rajz(d) => {
                f.rect_filled(r, 0.0, if sotet { Color32::from_rgb(24, 28, 32) } else { Color32::WHITE });
                if !self.kesz.as_ref().is_some_and(|k| (k.0, k.1, k.2) == (n, r, sotet)) {
                    self.kesz = Some((n, r, sotet, Arc::new(halo(d, r, sotet, ki))));
                }
                if let Some(k) = &self.kesz {
                    f.add(Shape::mesh(k.3.clone()));
                }
                feliratok(&f, d, r, sotet, n.sk, ki);
            }
        }
    }
}

fn szin(s: Szin, sotet: bool) -> Color32 {
    let [r, g, b] = match s {
        Some(c) => c,
        None if sotet => [235; 3],
        None => [0; 3],
    };
    // Fehér papíron a sárga és a fehér, sötéten a fekete ne tűnjön el.
    let v = (r as u32 * 3 + g as u32 * 6 + b as u32) / 10;
    match (sotet, v) {
        (false, 190..) => Color32::from_rgb((r as u32 * 6 / 10) as u8, (g as u32 * 6 / 10) as u8, (b as u32 * 6 / 10) as u8),
        (true, ..=45) => Color32::from_rgb(r.saturating_add(90), g.saturating_add(90), b.saturating_add(90)),
        _ => Color32::from_rgb(r, g, b),
    }
}

/// Minden vonal egyetlen hálóban, lágy széllel; csak akkor készül újra, ha a nézet változott.
fn halo(d: &Dxf, r: Rect, sotet: bool, ki: impl Fn([f64; 2]) -> Pos2) -> epaint::Mesh {
    let mut h = epaint::Mesh::default();
    let ter = r.expand(3.0);
    for v in &d.vonalak {
        let c = szin(v.szin, sotet);
        if v.toltott {
            let q: Vec<Pos2> = v.p.iter().map(|p| ki(*p)).collect();
            if Rect::from_points(&q).intersects(ter) {
                let a = h.vertices.len() as u32;
                q.iter().for_each(|p| h.colored_vertex(p.clamp(ter.min - vec2(2e4, 2e4), ter.max + vec2(2e4, 2e4)), c));
                (2..q.len() as u32).for_each(|i| h.add_triangle(a, a + i - 1, a + i));
            }
            continue;
        }
        let mut elozo = ki(v.p[0]);
        if v.p.len() == 1 {
            if ter.contains(elozo) {
                h.add_colored_rect(Rect::from_center_size(elozo, vec2(2.5, 2.5)), c);
            }
            continue;
        }
        let u = v.p.len() - 1;
        let mut volt = false;
        for (i, p) in v.p.iter().enumerate().skip(1) {
            let q = ki(*p);
            // Képpontnál rövidebb szakaszok összevonva.
            if elozo.distance_sq(q) < 0.6 && i < u {
                continue;
            }
            if let Some((a, b)) = vag(elozo, q, ter) {
                szakasz(&mut h, a, b, c);
                volt = true;
            } else if i == u && !volt && ter.contains(q) {
                h.add_colored_rect(Rect::from_center_size(q, vec2(1.2, 1.2)), c);
            }
            elozo = q;
        }
    }
    h
}

/// A szakasz látható része; nagy nagyításnál a koordináták elszállnának.
fn vag(a: Pos2, b: Pos2, r: Rect) -> Option<(Pos2, Pos2)> {
    let (dx, dy) = ((b.x - a.x) as f64, (b.y - a.y) as f64);
    let (mut t0, mut t1) = (0.0f64, 1.0f64);
    for (p, q) in [(-dx, a.x - r.left()), (dx, r.right() - a.x), (-dy, a.y - r.top()), (dy, r.bottom() - a.y)].map(|(p, q)| (p, q as f64)) {
        if p == 0.0 {
            if q < 0.0 {
                return None;
            }
        } else if p < 0.0 {
            t0 = t0.max(q / p);
        } else {
            t1 = t1.min(q / p);
        }
    }
    let at = |t: f64| pos2((a.x as f64 + dx * t) as f32, (a.y as f64 + dy * t) as f32);
    (t0 < t1).then(|| (at(t0), at(t1)))
}

fn szakasz(h: &mut epaint::Mesh, a: Pos2, b: Pos2, c: Color32) {
    let d = (b - a).normalized();
    let n = vec2(-d.y, d.x) * 1.1;
    let i = h.vertices.len() as u32;
    for (p, c) in [(a - n, Color32::TRANSPARENT), (b - n, Color32::TRANSPARENT), (a, c), (b, c), (a + n, Color32::TRANSPARENT), (b + n, Color32::TRANSPARENT)] {
        h.colored_vertex(p, c);
    }
    for (x, y, z) in [(0, 1, 2), (1, 2, 3), (2, 3, 4), (3, 4, 5)] {
        h.add_triangle(i + x, i + y, i + z);
    }
}

fn feliratok(f: &egui::Painter, d: &Dxf, r: Rect, sotet: bool, sk: f64, ki: impl Fn([f64; 2]) -> Pos2) {
    for t in &d.feliratok {
        // A rajz betűmagassága a nagybetűé, az a betűméret hét tizede.
        let px = (t.mag * sk / 0.7) as f32;
        let p = ki(t.p);
        if px < 3.0 || !r.expand(px * t.s.len().min(200) as f32).contains(p) {
            continue;
        }
        // Lépcsőzött méret, különben nagyításkor minden képkocka új betűket kérne.
        let px = 1.08f32.powf((px.min(300.0).ln() / 1.08f32.ln()).floor());
        let c = szin(t.szin, sotet);
        let torde = if t.torde > 0.0 { (t.torde * sk) as f32 + px } else { f32::INFINITY };
        let g = f.layout(t.s.clone(), FontId::proportional(px), c, torde);
        let m = g.size();
        let y = match t.fug {
            0 | 1 => m.y - px * 0.27,
            2 => m.y / 2.0,
            _ => px * 0.3,
        };
        let e = egui::emath::Rot2::from_angle(-t.szog as f32) * vec2(m.x * t.viz, y);
        f.add(epaint::TextShape::new(p - e, g, c).with_angle(-t.szog as f32));
    }
}
