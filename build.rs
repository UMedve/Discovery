//! Az ikon (két panel, zöld) és az exe adatai.
use std::path::PathBuf;

fn szin(x: usize, y: usize, n: usize) -> [u8; 4] {
    let (x, y) = ((x as f32 + 0.5) / n as f32, (y as f32 + 0.5) / n as f32);
    if !(0.03..0.97).contains(&x) || !(0.1..0.9).contains(&y) {
        return [0; 4];
    }
    if y < 0.24 {
        return [153, 180, 209, 255];
    }
    if (0.47..0.53).contains(&x) || !(0.07..0.93).contains(&x) || y > 0.86 {
        return [225, 230, 235, 255];
    }
    let bal = x < 0.5;
    let s = ((y - 0.28) / 0.115) as usize;
    let t = (y - 0.28) / 0.115 - s as f32;
    let hx = if bal { x - 0.07 } else { x - 0.53 };
    let hossz = [0.28, 0.2, 0.31, 0.24, 0.17][s.min(4)];
    if bal && s == 1 && y > 0.28 {
        return if (0.3..0.75).contains(&t) && (0.05..hossz).contains(&hx) { [255, 208, 64, 255] } else { [0, 100, 140, 255] };
    }
    if y > 0.28 && (0.3..0.75).contains(&t) && (0.05..hossz).contains(&hx) { [255, 255, 255, 255] } else { [0, 64, 60, 255] }
}

/// 4×4-es simítással.
fn kep(n: usize) -> Vec<u8> {
    let mut v = vec![];
    for y in 0..n {
        for x in 0..n {
            let mut o = [0f32; 4];
            for i in 0..16 {
                let c = szin(x * 4 + i % 4, y * 4 + i / 4, n * 4);
                let a = c[3] as f32;
                (0..3).for_each(|k| o[k] += c[k] as f32 * a);
                o[3] += a;
            }
            v.extend((0..3).map(|k| if o[3] > 0.0 { (o[k] / o[3]) as u8 } else { 0 }));
            v.push((o[3] / 16.0) as u8);
        }
    }
    v
}

/// Az önkicsomagoló külön program: a csomagok elejére kerül, ezért előbb ezt fordítjuk le.
fn kicsomagolo(ki: &std::path::Path, ico: &std::path::Path) {
    for f in ["kicsomagolo/src", "kicsomagolo/build.rs", "kicsomagolo/Cargo.toml", "kicsomagolo/.cargo/config.toml", "src/kozos.rs"] {
        println!("cargo::rerun-if-changed={f}");
    }
    let cel = ki.join("kicsomagolo");
    let s = std::process::Command::new(std::env::var("CARGO").unwrap())
        .args(["build", "--release", "--target-dir"])
        .arg(&cel)
        .current_dir("kicsomagolo")
        .env("DISCOVERY_IKON", ico)
        // A CARGO_ENCODED_RUSTFLAGS öröklődik: ugyanazok a kapcsolók, mint a főprogramnál.
        .status()
        .unwrap();
    assert!(s.success(), "az önkicsomagoló nem fordult le");
    std::fs::copy(cel.join("release/kicsomagolo.exe"), ki.join("kicsomagolo.exe")).unwrap();
}

fn main() {
    println!("cargo::rerun-if-changed=build.rs");
    let ki = PathBuf::from(std::env::var_os("OUT_DIR").unwrap());
    std::fs::write(ki.join("ikon.rgba"), kep(64)).unwrap();
    let meretek = [16usize, 24, 32, 48, 64];
    let mut fej = vec![0, 0, 1, 0, meretek.len() as u8, 0];
    let mut adat: Vec<u8> = vec![];
    for n in meretek {
        let mut b: Vec<u8> = vec![];
        b.extend(40u32.to_le_bytes());
        b.extend((n as u32).to_le_bytes());
        b.extend((2 * n as u32).to_le_bytes());
        b.extend([1, 0, 32, 0]);
        b.extend([0; 24]);
        let k = kep(n);
        for y in (0..n).rev() {
            for p in k[y * n * 4..(y + 1) * n * 4].chunks(4) {
                b.extend([p[2], p[1], p[0], p[3]]);
            }
        }
        b.extend(vec![0; n.div_ceil(32) * 4 * n]);
        fej.extend([n as u8, n as u8, 0, 0, 1, 0, 32, 0]);
        fej.extend((b.len() as u32).to_le_bytes());
        fej.extend((6 + 16 * meretek.len() as u32 + adat.len() as u32).to_le_bytes());
        adat.extend(b);
    }
    fej.extend(adat);
    let ico = ki.join("ikon.ico");
    std::fs::write(&ico, fej).unwrap();
    kicsomagolo(&ki, &ico);
    let mut r = winresource::WindowsResource::new();
    r.set_icon(ico.to_str().unwrap());
    r.set("FileDescription", "Discovery");
    r.set("ProductName", "Discovery");
    r.compile().unwrap();
}
