#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
//! Discovery – kétpaneles fájlkezelő.
//! `Discovery.exe [bal mappa] [jobb mappa]`; próbákhoz: `--kep <ki.bmp>`, `--beall <json>`, `--ablak <melyik>`.

mod app;
mod beall;
mod beall_ablak;
mod fajl;
mod dxf;
mod elonezet;
mod github;
mod hetz;
mod kozos;
mod muvelet;
mod nezo;
#[cfg(test)]
mod probak;
#[cfg(test)]
mod probak_felulet;
mod rajz;
mod telepites;
mod vaszon;
mod win;
mod zipek;

use eframe::egui;
use std::path::PathBuf;

fn main() -> eframe::Result {
    let par: Vec<_> = std::env::args_os().skip(1).collect();
    if let Some(k) = telepites::parancs(&par) {
        std::process::exit(k);
    }
    let mut mappak = vec![];
    let mut kep = None;
    let mut mit = String::new();
    let mut beall_ut = None;
    let mut telepito = telepites::telepito();
    let mut a = std::env::args_os().skip(1);
    while let Some(x) = a.next() {
        match x.to_str() {
            Some("--kep") => kep = a.next().map(PathBuf::from),
            Some("--ablak") => mit = a.next().unwrap_or_default().to_string_lossy().into_owned(),
            Some("--beall") => beall_ut = a.next().map(PathBuf::from),
            Some("--telepit") => telepito = true,
            _ => mappak.push(PathBuf::from(x)),
        }
    }
    if telepito {
        return telepito_ablak(kep);
    }
    let mut b = beall::Beall::betolt(beall_ut.unwrap_or_else(telepites::beallitas_helye));
    for (i, m) in mappak.into_iter().take(2).enumerate() {
        if m.is_absolute() {
            let p = &mut b.panelek[i];
            p.fulek[p.aktiv] = m;
        }
    }
    std::thread::spawn(|| {
        zipek::takarit();
        github::takarit();
        telepites::takarit();
    });
    let nezet = egui::ViewportBuilder::default()
        .with_title(concat!("Discovery ", env!("CARGO_PKG_VERSION")))
        .with_inner_size(b.meret)
        .with_min_inner_size([640.0, 360.0])
        .with_maximized(b.teljes)
        .with_active(kep.is_none())
        .with_icon(ikon())
        .with_drag_and_drop(true);
    let o = eframe::NativeOptions { viewport: nezet, centered: true, ..Default::default() };
    let r = eframe::run_native(
        "Discovery",
        o,
        Box::new(move |cc| {
            rajz::betuk(&cc.egui_ctx, &b);
            let hwnd = ablak(cc);
            let mut app = app::App::uj(cc.egui_ctx.clone(), b, hwnd);
            app.proba = mit;
            if let Some(k) = kep {
                kepet_ment(cc.egui_ctx.clone(), k);
            }
            Ok(Box::new(app))
        }),
    );
    elonezet::megvar();
    r
}

fn ikon() -> egui::IconData {
    egui::IconData { rgba: include_bytes!(concat!(env!("OUT_DIR"), "/ikon.rgba")).to_vec(), width: 64, height: 64 }
}

fn telepito_ablak(kep: Option<PathBuf>) -> eframe::Result {
    let nezet = egui::ViewportBuilder::default().with_title("Discovery telepítő").with_inner_size([600.0, 300.0]).with_resizable(false).with_icon(ikon());
    let o = eframe::NativeOptions { viewport: nezet, centered: true, ..Default::default() };
    eframe::run_native(
        "Discovery telepítő",
        o,
        Box::new(move |cc| {
            if let Some(k) = kep {
                kepet_ment(cc.egui_ctx.clone(), k);
            }
            Ok(Box::new(telepites::Ablak::uj(&cc.egui_ctx)))
        }),
    )
}

fn ablak(cc: &eframe::CreationContext) -> isize {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    match cc.window_handle().map(|h| h.as_raw()) {
        Ok(RawWindowHandle::Win32(h)) => h.hwnd.get(),
        _ => 0,
    }
}

/// Próbakép (BMP) két másodperc múlva, aztán kilépés.
fn kepet_ment(ctx: egui::Context, ki: PathBuf) {
    std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_secs(2));
        // Takart ablaknál is készüljön el.
        ctx.send_viewport_cmd(egui::ViewportCommand::RequestPaintWhileHidden);
        let c = ctx.clone();
        ctx.request_screenshot(move |k| {
            let (w, h) = (k.resolution()[0] as u32, k.resolution()[1] as u32);
            let mut b = vec![];
            b.extend(b"BM");
            b.extend((54 + w * h * 4).to_le_bytes());
            b.extend([0; 4]);
            b.extend(54u32.to_le_bytes());
            b.extend(40u32.to_le_bytes());
            b.extend(w.to_le_bytes());
            b.extend((-(h as i32)).to_le_bytes());
            b.extend(1u16.to_le_bytes());
            b.extend(32u16.to_le_bytes());
            b.extend([0; 24]);
            for p in k.pixels() {
                b.extend([p.b(), p.g(), p.r(), 255]);
            }
            let _ = std::fs::write(ki, b);
            c.send_viewport_cmd(egui::ViewportCommand::Close);
        });
        ctx.request_repaint();
    });
}