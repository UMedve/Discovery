//! GitHub: belépés hozzáférési kulccsal, a tárolók listája, egy tároló letöltése zipként.
//! Csak olvas. A kulcs a Windows hitelesítőadat-kezelőjében van, fájlba soha nem kerül.

use crate::muvelet::{Megse, Munka, eldob, hiba_szoveg};
use crate::{win, zipek};
use chrono::DateTime;
use serde::Deserialize;
use std::fs::{self, File};
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering::Relaxed;
use std::time::{Duration, SystemTime};
use ureq::tls::{RootCerts, TlsConfig, TlsProvider};
use ureq::{Agent, Body, http::Response};

pub const HITELES: &str = "Discovery:github";
/// Itt készíthető kulcs; elég hozzá a „Contents: Read-only” jog.
pub const KULCS_LAP: &str = "https://github.com/settings/personal-access-tokens/new";
const API: &str = "https://api.github.com";

#[derive(Clone)]
pub struct Belepes {
    alap: String,
    kulcs: String,
}

/// A kulcs hibaüzenetbe se kerülhessen.
impl std::fmt::Debug for Belepes {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        write!(f, "Belepes({})", self.alap)
    }
}

#[derive(Clone, Debug, Deserialize)]
pub struct Tarolo {
    pub full_name: String,
    #[serde(default)]
    pub private: bool,
    pub default_branch: String,
    pub pushed_at: Option<String>,
}

impl Tarolo {
    pub fn ido(&self) -> Option<SystemTime> {
        DateTime::parse_from_rfc3339(self.pushed_at.as_deref()?).ok().map(SystemTime::from)
    }
}

#[derive(Deserialize)]
struct Felhasznalo {
    login: String,
}

fn halozat(e: ureq::Error) -> String {
    match e {
        ureq::Error::Timeout(_) => "a GitHub nem válaszol".into(),
        ureq::Error::HostNotFound | ureq::Error::ConnectionFailed => "a GitHub nem érhető el, nincs internet?".into(),
        ureq::Error::Io(e) => hiba_szoveg(&e),
        e => e.to_string(),
    }
}

impl Belepes {
    pub fn uj(kulcs: &str) -> Belepes {
        Belepes { alap: API.into(), kulcs: kulcs.trim().into() }
    }
    #[cfg(test)]
    pub fn proba(alap: &str, kulcs: &str) -> Belepes {
        Belepes { alap: alap.into(), kulcs: kulcs.into() }
    }

    pub fn megjegyez(&self) -> Result<(), String> {
        win::titok_ment(HITELES, &self.kulcs)
    }

    fn ker(&self, ut: &str) -> Result<Response<Body>, String> {
        let a: Agent = Agent::config_builder()
            .tls_config(TlsConfig::builder().provider(TlsProvider::NativeTls).root_certs(RootCerts::PlatformVerifier).build())
            .https_only(self.alap.starts_with("https"))
            .http_status_as_error(false)
            .user_agent("Discovery")
            .timeout_connect(Some(Duration::from_secs(15)))
            .timeout_recv_response(Some(Duration::from_secs(40)))
            .timeout_per_read(Some(Duration::from_secs(40)))
            .build()
            .into();
        // Átirányításkor a kulcsot a könyvtár más gépnek nem adja tovább.
        let r = a
            .get(format!("{}{ut}", self.alap))
            .header("Authorization", format!("Bearer {}", self.kulcs))
            .header("Accept", "application/vnd.github+json")
            .header("X-GitHub-Api-Version", "2022-11-28")
            .call()
            .map_err(halozat)?;
        match r.status().as_u16() {
            200 => Ok(r),
            401 => Err("a kulcs érvénytelen vagy lejárt".into()),
            403 | 429 => Err("a GitHub elutasította: nincs hozzá jog, vagy túl sok volt a kérés".into()),
            404 => Err("nem található, vagy a kulcsnak nincs joga hozzá (üres tároló is lehet)".into()),
            k => Err(format!("a GitHub hibát jelzett ({k})")),
        }
    }

    /// A felhasználó neve és a tárolói, a legutóbb változott elöl.
    pub fn tarolok(&self) -> Result<(String, Vec<Tarolo>), String> {
        let olvas = |e: ureq::Error| format!("érthetetlen válasz: {e}");
        let nev = self.ker("/user")?.body_mut().read_json::<Felhasznalo>().map_err(olvas)?.login;
        let mut v: Vec<Tarolo> = vec![];
        for lap in 1..=50 {
            let mut r = self.ker(&format!("/user/repos?per_page=100&sort=pushed&page={lap}"))?;
            let l: Vec<Tarolo> = r.body_mut().with_config().limit(50 << 20).read_json().map_err(olvas)?;
            let n = l.len();
            v.extend(l);
            if n < 100 {
                break;
            }
        }
        Ok((nev, v))
    }
}

pub fn mappa() -> PathBuf {
    std::env::temp_dir().join("Discovery_github")
}

/// Induláskor: az egy hétnél régebbi letöltések törlése.
pub fn takarit() {
    for e in fs::read_dir(mappa()).into_iter().flatten().flatten() {
        let regi = e.metadata().and_then(|m| m.modified()).is_ok_and(|i| i.elapsed().is_ok_and(|d| d.as_secs() > 7 * 86400));
        if regi && e.file_type().is_ok_and(|t| t.is_file()) {
            eldob(&e.path());
        }
    }
}

impl Munka {
    /// Letöltés zipként a saját ideiglenes mappánkba; a kész csomag az `eredmeny`.
    pub(crate) fn github(&mut self, b: &Belepes, t: &Tarolo, hova: &Path) -> Result<bool, Megse> {
        *self.h.most.lock().unwrap() = format!("{} ({})", t.full_name, t.default_branch);
        self.h.ossz_db.store(1, Relaxed);
        let ag: String = t.default_branch.bytes().map(|b| if b.is_ascii_alphanumeric() || b"-_./".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") }).collect();
        let nev: String = t.full_name.chars().map(|c| if c.is_ascii_alphanumeric() || "-_.".contains(c) { c } else { '-' }).collect();
        let mp = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).map_or(0, |d| d.as_millis());
        let cel = hova.join(format!("{nev}-{mp}.zip"));
        let r = (|| {
            fs::create_dir_all(hova).map_err(|e| hiba_szoveg(&e))?;
            let mut r = b.ker(&format!("/repos/{}/zipball/{ag}", t.full_name))?;
            if let Some(n) = r.body().content_length() {
                self.h.ossz_bajt.store(n, Relaxed);
            }
            let mut ki = File::create_new(&cel).map_err(|e| hiba_szoveg(&e))?;
            let var = r.body().content_length();
            self.atir(&mut r.body_mut().with_config().limit(u64::MAX).reader(), &mut ki, var).map_err(|e| format!("megszakadt a letöltés: {}", e.szoveg()))?;
            drop(ki);
            zipek::tartalom(&cel).map_err(|e| format!("a letöltött csomag hibás: {e}"))?;
            // Mint a böngészőnél: a Windows tudja róla, hogy az internetről jött.
            let _ = fs::write(zipek::adatfolyam(&cel), "[ZoneTransfer]\r\nZoneId=3\r\n");
            Ok::<_, String>(())
        })();
        match r {
            Ok(()) => {
                self.kesz += 1;
                self.h.db.store(1, Relaxed);
                self.eredmeny = Some(cel);
            }
            Err(e) => {
                eldob(&cel);
                self.el()?;
                self.hibak.push(format!("{}: {e}", t.full_name));
            }
        }
        Ok(true)
    }
}