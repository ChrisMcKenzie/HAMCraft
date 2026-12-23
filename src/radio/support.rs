//! Support for every other radio without installing the original app: its
//! published source code (GNU GPL 3.0), a self-contained Python to run it, and
//! the serial port library it needs. All three are fetched once, at exactly
//! these versions, and each file must match its fingerprint before it is used.
//! Nothing of them is part of HAMCraft itself.

use sha2::{Digest, Sha256};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

struct Part {
    what: &'static str,
    url: &'static str,
    sha256: &'static str,
    size: u64,
    /// Where it is unpacked, inside the support folder.
    into: &'static str,
}

/// Raise this when any part changes, so the new set goes in its own folder.
const VERSION: &str = "1";

/// The original's source at one recorded state.
const SOURCE: Part = Part {
    what: "radio drivers",
    url: "https://codeload.github.com/kk7ds/chirp/tar.gz/d8e3d7d6e83b22c2d65c4712ac49f4bc0b1ad094",
    sha256: "0d97686579c9f7829fcb50ae5cae6005c623bb6c8517bd81cd8ad2aff646b644",
    size: 4_436_228,
    into: "source",
};

const SERIAL: Part = Part {
    what: "serial port library",
    url: "https://files.pythonhosted.org/packages/07/bc/587a445451b253b285629263eb51c2d8e9bcea4fc97826266d186f96f558/pyserial-3.5-py2.py3-none-any.whl",
    sha256: "c4451db6ba391ca6ca299fb3ec7bae67a5c55dde170964c7a14ceefec02f2cf0",
    size: 90_585,
    into: "site",
};

#[cfg(all(target_os = "macos", target_arch = "aarch64"))]
const PYTHON: Option<Part> = Some(Part {
    what: "Python",
    url: "https://github.com/astral-sh/python-build-standalone/releases/download/20261215/cpython-3.13.18%2B20261215-aarch64-apple-darwin-install_only_stripped.tar.gz",
    sha256: "d48c41b0e03bb060c3a87e18b00e4b1947671fb0286fa6c9066e1637f40c82c8",
    size: 22_986_874,
    into: "",
});

#[cfg(all(target_os = "macos", target_arch = "x86_64"))]
const PYTHON: Option<Part> = Some(Part {
    what: "Python",
    url: "https://github.com/astral-sh/python-build-standalone/releases/download/20261215/cpython-3.13.18%2B20261215-x86_64-apple-darwin-install_only_stripped.tar.gz",
    sha256: "f42a1c210e73a27dcbecb5bafc0ef6733b5d9f2606c73fc714ecef3e3428cfc0",
    size: 22_515_558,
    into: "",
});

#[cfg(not(target_os = "macos"))]
const PYTHON: Option<Part> = None;

/// The marker written last: a folder without it is unfinished.
const READY: &str = "ready";

fn folder() -> PathBuf {
    crate::data_dir().join("Radio support").join(VERSION)
}

/// Megabytes to fetch, for telling the person beforehand.
pub fn download_mb() -> u64 {
    let parts = [Some(&SOURCE), Some(&SERIAL), PYTHON.as_ref()];
    parts.into_iter().flatten().map(|p| p.size).sum::<u64>().div_ceil(1_000_000)
}

pub fn available() -> bool {
    PYTHON.is_some()
}

/// The support folder, when everything is in it.
pub fn installed() -> Option<PathBuf> {
    let dir = folder();
    dir.join(READY).is_file().then_some(dir)
}

pub fn is_support(dir: &Path) -> bool {
    dir.join(READY).is_file()
}

/// The program and arguments that run the bridge script from a support folder.
pub fn command(dir: &Path) -> Command {
    let mut cmd = Command::new(dir.join("python/bin/python3"));
    // Ignore any Python settings and user folders on this computer.
    cmd.args(["-I", "-B", "-c", super::engine::SCRIPT]).arg(dir.join("source")).arg(crate::data_dir().join("Radio helper")).arg(dir.join("site"));
    cmd
}

fn agent() -> ureq::Agent {
    ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(600)))
        .user_agent("radio-channel-list/0.1")
        .build()
        .into()
}

/// Fetch one part into `file`, checking its fingerprint on the way.
fn fetch(part: &Part, file: &Path, done: &mut u64, total: u64, progress: &mut dyn FnMut(f32, &str)) -> Result<(), String> {
    let text = format!("Getting the {}…", part.what);
    let fail = |e: String| format!("Couldn't get the {}. Check your internet connection and try again. ({e})", part.what);
    let mut resp = agent().get(part.url).call().map_err(|e| fail(e.to_string()))?;
    let mut reader = resp.body_mut().with_config().limit(part.size + 1).reader();
    let mut out = std::fs::File::create(file).map_err(|e| fail(e.to_string()))?;
    let mut hash = Sha256::new();
    let mut buf = vec![0u8; 64 * 1024];
    loop {
        let n = reader.read(&mut buf).map_err(|e| fail(e.to_string()))?;
        if n == 0 {
            break;
        }
        hash.update(&buf[..n]);
        std::io::Write::write_all(&mut out, &buf[..n]).map_err(|e| fail(e.to_string()))?;
        *done += n as u64;
        progress((*done as f32 / total as f32).min(0.98), &text);
    }
    let got: String = hash.finalize().iter().map(|b| format!("{b:02x}")).collect();
    if got != part.sha256 {
        return Err(format!("The {} that arrived isn't the expected file, so it wasn't used. Try again later.", part.what));
    }
    Ok(())
}

fn unpack(file: &Path, into: &Path) -> Result<(), String> {
    std::fs::create_dir_all(into).map_err(|e| e.to_string())?;
    // The system's own tar reads both .tar.gz and the library's zip format.
    let ok = Command::new("/usr/bin/tar").arg("-xf").arg(file).arg("-C").arg(into).status().map_err(|e| e.to_string())?;
    if ok.success() { Ok(()) } else { Err(format!("couldn't unpack {}", file.display())) }
}

/// Get everything, unless it is here already. Returns the support folder.
pub fn download(progress: &mut dyn FnMut(f32, &str)) -> Result<PathBuf, String> {
    if let Some(dir) = installed() {
        return Ok(dir);
    }
    let python = PYTHON.as_ref().ok_or("Getting the radio drivers by themselves works only on a Mac so far.")?;
    let dir = folder();
    let work = dir.with_extension("part");
    let _ = std::fs::remove_dir_all(&work);
    let broken = |e: String| format!("Couldn't set up the radio drivers: {e}");
    std::fs::create_dir_all(work.join("downloads")).map_err(|e| broken(e.to_string()))?;
    let parts = [python, &SOURCE, &SERIAL];
    let total: u64 = parts.iter().map(|p| p.size).sum();
    let mut done = 0;
    for (i, part) in parts.iter().enumerate() {
        let file = work.join("downloads").join(i.to_string());
        fetch(part, &file, &mut done, total, progress)?;
        unpack(&file, &work.join(part.into)).map_err(broken)?;
    }
    progress(0.99, "Setting up the radio drivers…");
    // The source arrives in one folder named after its version; use it directly.
    let inner = std::fs::read_dir(work.join("source"))
        .map_err(|e| broken(e.to_string()))?
        .filter_map(Result::ok)
        .map(|e| e.path())
        .find(|p| p.join("chirp/__init__.py").is_file())
        .ok_or_else(|| broken("the drivers weren't in the download".into()))?;
    for item in std::fs::read_dir(&inner).map_err(|e| broken(e.to_string()))?.filter_map(Result::ok) {
        std::fs::rename(item.path(), work.join("source").join(item.file_name())).map_err(|e| broken(e.to_string()))?;
    }
    let _ = std::fs::remove_dir_all(work.join("downloads"));
    let _ = std::fs::remove_dir(&inner);
    std::fs::write(work.join(READY), VERSION).map_err(|e| broken(e.to_string()))?;
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::rename(&work, &dir).map_err(|e| broken(e.to_string()))?;
    Ok(dir)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pins_are_well_formed() {
        for p in [Some(&SOURCE), Some(&SERIAL), PYTHON.as_ref()].into_iter().flatten() {
            assert!(p.url.starts_with("https://"), "{}", p.what);
            assert!(p.sha256.len() == 64 && p.sha256.bytes().all(|b| b.is_ascii_hexdigit()), "{}", p.what);
        }
        if available() {
            assert!((20..60).contains(&download_mb()), "{}", download_mb());
        }
    }

    /// Fetches about 27 MB: `cargo test -- --ignored support_downloads`
    #[test]
    #[ignore = "uses the internet"]
    fn support_downloads_and_lists_radios() {
        // SAFETY of the setting: only this test changes it, and it runs alone.
        let place = std::env::temp_dir().join(format!("hamcraft-support-{}", std::process::id()));
        unsafe { std::env::set_var("HAMCRAFT_DATA", &place) };
        let dir = download(&mut |_, _| {}).unwrap();
        assert!(is_support(&dir) && dir.join("python/bin/python3").is_file() && dir.join("site/serial").is_dir());
        let radios = super::super::engine::list(&dir).unwrap();
        assert!(radios.len() > 500, "{}", radios.len());
        std::fs::remove_dir_all(&place).unwrap();
    }
}
