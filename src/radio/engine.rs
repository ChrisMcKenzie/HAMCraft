//! All the other radios. The original app's drivers run in a separate,
//! windowless process, and this talks to it in JSON lines; the script on the
//! other side is engine.py. The drivers come from HAMCraft's own download
//! (support.rs, run with the Python fetched with them) or, failing that, from
//! an installed copy of the app (this same program, started with `--engine`,
//! runs them with that app's Python).

use super::{Ask, Driver, Model, Progress, ReadResult, Source, WriteResult};
use crate::model::Memory;
use serde_json::{Value, json};
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};

pub(super) const SCRIPT: &str = include_str!("engine.py");

/// One line of the radio picker.
#[derive(Clone)]
pub struct Entry {
    pub name: String,
    id: String,
    live: bool,
    features: Value,
}

// ---- finding the original app -------------------------------------------------

fn usable(app: &Path) -> bool {
    app.join("Contents/MacOS/chirpwx").is_file() && app.join("Contents/Frameworks/Python").exists()
}

/// Where the drivers are: HAMCraft's own download first, then an installed app.
pub fn find_app(chosen: Option<&Path>) -> Option<PathBuf> {
    if let Some(dir) = super::support::installed() {
        return Some(dir);
    }
    // For checking how HAMCraft behaves on a Mac without the CHIRP app.
    if std::env::var_os("HAMCRAFT_IGNORE_CHIRP_APP").is_some() {
        return None;
    }
    let mut places: Vec<PathBuf> = chosen.filter(|p| !super::support::is_support(p)).map(Path::to_path_buf).into_iter().collect();
    places.push("/Applications/CHIRP.app".into());
    if let Some(home) = dirs::home_dir() {
        places.push(home.join("Applications/CHIRP.app"));
    }
    places.into_iter().find(|p| usable(p))
}

// ---- the other process ----------------------------------------------------------

/// `hamcraft --engine <Contents folder> <data folder>`: become the helper.
#[cfg(unix)]
pub fn run_helper(contents: &str, data: &str) -> ! {
    use std::ffi::{CString, c_char, c_int};
    use libloading::os::unix::{Library, RTLD_GLOBAL, RTLD_NOW, Symbol};

    // No site packages, no user folders, no script folder on the search path.
    let args = ["hamcraft", "-P", "-S", "-s", "-B", "-c", SCRIPT, contents, data];
    let args: Vec<CString> = args.iter().filter_map(|a| CString::new(*a).ok()).collect();
    let mut raw: Vec<*mut c_char> = args.iter().map(|a| a.as_ptr().cast_mut()).collect();
    raw.push(std::ptr::null_mut());
    // SAFETY: this is Python's documented entry point; the strings outlive the
    // call, and nothing else runs in this process.
    let code = unsafe {
        let path = Path::new(contents).join("Frameworks/Python");
        match Library::open(Some(path), RTLD_NOW | RTLD_GLOBAL) {
            Ok(lib) => match lib.get::<unsafe extern "C" fn(c_int, *mut *mut c_char) -> c_int>(b"Py_BytesMain") {
                Ok(main) => {
                    let main: Symbol<_> = main;
                    main(args.len() as c_int, raw.as_mut_ptr())
                }
                Err(e) => {
                    eprintln!("{e}");
                    1
                }
            },
            Err(e) => {
                eprintln!("{e}");
                1
            }
        }
    };
    std::process::exit(code)
}

#[cfg(not(unix))]
pub fn run_helper(_: &str, _: &str) -> ! {
    std::process::exit(1)
}

/// Stops the helper when a job ends early.
struct Helper(Child);

impl Drop for Helper {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn helper_program() -> std::io::Result<PathBuf> {
    // Tests run from a different program, next to the real one.
    let me = std::env::current_exe()?;
    if cfg!(test) {
        return Ok(me.ancestors().nth(2).unwrap_or(&me).join("hamcraft"));
    }
    Ok(me)
}

/// Run one request to its end. `copy` receives the safety copy's place.
fn run(app: &Path, request: Value, progress: Progress, ask: Ask, copy: &mut Option<PathBuf>) -> Result<Value, String> {
    let data = crate::data_dir().join("Radio helper");
    std::fs::create_dir_all(&data).map_err(|e| format!("Couldn't make a folder for the radio helper: {e}"))?;
    let contents = app.join("Contents");
    let frameworks = contents.join("Frameworks");
    let start = || -> std::io::Result<Child> {
        if super::support::is_support(app) {
            return super::support::command(app)
                .current_dir(&data)
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(std::fs::File::create(data.join("last run.txt")).map_or(Stdio::null(), Stdio::from))
                .spawn();
        }
        let mut cmd = Command::new(helper_program()?);
        for (key, _) in std::env::vars_os() {
            if key.to_string_lossy().starts_with("PYTHON") {
                cmd.env_remove(key);
            }
        }
        let mut search = frameworks.join("base_library.zip").into_os_string();
        search.push(":");
        search.push(frameworks.join("python3.14/lib-dynload"));
        cmd.arg("--engine")
            .arg(&contents)
            .arg(&data)
            .current_dir(&data)
            .env("PYTHONHOME", &frameworks)
            .env("PYTHONPATH", search)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(std::fs::File::create(data.join("last run.txt")).map_or(Stdio::null(), Stdio::from))
            .spawn()
    };
    let broken = |e: std::io::Error| format!("The radio helper couldn't be reached: {e}");
    let mut child = Helper(start().map_err(broken)?);
    let mut to = child.0.stdin.take().ok_or("The radio helper couldn't be reached.")?;
    let from = BufReader::new(child.0.stdout.take().ok_or("The radio helper couldn't be reached.")?);
    writeln!(to, "{request}").map_err(broken)?;
    for line in from.lines() {
        let Ok(event) = serde_json::from_str::<Value>(&line.map_err(broken)?) else { continue };
        if let Some(done) = event.get("done") {
            return Ok(done.clone());
        }
        if let Some(why) = event["error"].as_str() {
            return Err(sentence(why));
        }
        if let Some(path) = event["copy"].as_str() {
            *copy = Some(path.into());
        }
        if let Some(part) = event["progress"].as_f64() {
            progress(part as f32, &format!("{}…", event["text"].as_str().unwrap_or("Talking to the radio")));
        }
        if let Some(text) = event["ask"].as_str() {
            let go = ask(event["title"].as_str().unwrap_or(""), text);
            writeln!(to, "{}", if go { "go" } else { "stop" }).map_err(broken)?;
        }
    }
    Err("The radio helper stopped before it finished. Check the cable and try again.".into())
}

fn sentence(text: &str) -> String {
    let t = text.trim();
    if t.ends_with(['.', '!', '?']) { t.into() } else { format!("{t}.") }
}

// ---- what the picker and the channel list need to know ----------------------------

fn text(v: &Value) -> String {
    v.as_str().unwrap_or_default().to_string()
}

fn texts(v: &Value) -> Vec<String> {
    v.as_array().map(|a| a.iter().map(text).collect()).unwrap_or_default()
}

fn leak(s: String) -> &'static str {
    Box::leak(s.into_boxed_str())
}

pub fn list(app: &Path) -> Result<Vec<Entry>, String> {
    let done = run(app, json!({"do": "list"}), &mut |_, _| {}, &mut |_, _| false, &mut None)?;
    let radios = done["radios"].as_array().ok_or("The list of radios couldn't be read.")?;
    let mut out: Vec<Entry> = radios
        .iter()
        .map(|r| {
            let parts = [text(&r["vendor"]), text(&r["model"]), text(&r["variant"])];
            Entry {
                name: parts.iter().filter(|p| !p.is_empty()).cloned().collect::<Vec<_>>().join(" "),
                id: text(&r["id"]),
                live: r["kind"] == "live",
                features: r["features"].clone(),
            }
        })
        // These four are built in and work without the original app.
        .filter(|e| !super::MODELS.iter().any(|m| e.name == format!("Baofeng {}", m.short)))
        .collect();
    out.sort_by_key(|e| e.name.to_lowercase());
    out.dedup_by(|a, b| a.name == b.name);
    Ok(out)
}

/// A radio chosen from the picker. Lives as long as the program: only a
/// handful are ever chosen in one sitting.
pub fn model(entry: &Entry) -> &'static Model {
    build(&entry.name, &entry.id, entry.live, &entry.features)
}

fn build(name: &str, id: &str, live: bool, f: &Value) -> &'static Model {
    let name = leak(name.to_string());
    let first = f["first"].as_u64().unwrap_or(1) as usize;
    let last = f["last"].as_u64().unwrap_or(0) as usize;
    let mut powers: Vec<(&'static str, &'static str)> = f["powers"]
        .as_array()
        .map(|a| a.iter().map(|p| (leak(text(&p[0])), leak(text(&p[1])))).collect())
        .unwrap_or_default();
    powers.sort_by(|a, b| super::watts(b.1).unwrap_or(0.0).total_cmp(&super::watts(a.1).unwrap_or(0.0)));
    let modes: Vec<&'static str> = texts(&f["modes"]).into_iter().map(leak).collect();
    let bands = f["bands"].as_array().map(|a| a.iter().filter_map(|b| Some((b[0].as_u64()?, b[1].as_u64()?))).collect());
    Box::leak(Box::new(Model {
        short: name,
        label: name,
        also: "",
        first,
        count: (last + 1).saturating_sub(first),
        modes: Vec::leak(modes),
        powers: Vec::leak(powers),
        idents: &[],
        firmware: &[],
        vhf: (0, 0),
        uhf: (0, 0),
        any_ascii: false,
        driver: Some(Driver {
            id: id.to_string(),
            live,
            bands: bands.unwrap_or_default(),
            name_len: f["name_length"].as_u64().unwrap_or(0) as usize,
            characters: text(&f["characters"]),
            tone_modes: texts(&f["tone_modes"]),
        }),
    }))
}

/// The same radio, with what reading it taught us about its version.
fn refined(model: &Model, driver: &Driver, done: &Value) -> Option<&'static Model> {
    done["features"].is_object().then(|| build(model.label, &driver.id, driver.live, &done["features"]))
}

fn memory(v: &Value) -> Memory {
    let n = |k: &str| v[k].as_u64().unwrap_or(0);
    Memory {
        name: text(&v["name"]),
        freq: n("freq"),
        duplex: text(&v["duplex"]),
        offset: n("offset"),
        tmode: text(&v["tmode"]),
        rtone: n("rtone") as u16,
        ctone: n("ctone") as u16,
        dtcs: n("dtcs") as u16,
        rx_dtcs: n("rx_dtcs") as u16,
        dtcs_polarity: text(&v["dtcs_polarity"]),
        cross_mode: text(&v["cross_mode"]),
        mode: text(&v["mode"]),
        tuning_step: n("tuning_step") as u32,
        skip: text(&v["skip"]),
        power: text(&v["power"]),
        comment: text(&v["comment"]),
    }
}

fn to_json(model: &Model, m: &Memory) -> Value {
    // Power names in a list mean the level of that name on this radio.
    let power = model.powers.iter().find(|(l, _)| l.eq_ignore_ascii_case(m.power.trim())).map_or(m.power.as_str(), |p| p.1);
    // The drivers cut long names themselves, but would lose a number at the end.
    let name = if model.name_len() > 0 { super::shorten(m.name.trim_end(), model.name_len()) } else { m.name.clone() };
    json!({
        "name": name, "freq": m.freq, "duplex": m.duplex, "offset": m.offset, "tmode": m.tmode,
        "rtone": m.rtone, "ctone": m.ctone, "dtcs": m.dtcs, "rx_dtcs": m.rx_dtcs,
        "dtcs_polarity": m.dtcs_polarity, "cross_mode": m.cross_mode, "mode": m.mode,
        "tuning_step": m.tuning_step, "skip": m.skip, "power": power, "comment": m.comment,
    })
}

// ---- jobs -------------------------------------------------------------------------

/// Where the safety copy goes, without its ending.
fn copy_place(model: &Model) -> Result<PathBuf, String> {
    let dir = super::backup_dir();
    std::fs::create_dir_all(&dir).map_err(|e| format!("Couldn't make the safety copy folder: {e}"))?;
    let stamp = chrono::Local::now().format("%Y-%m-%d %H.%M.%S%.3f");
    let name: String = model.short.chars().map(|c| if "/\\:".contains(c) { '-' } else { c }).collect();
    Ok(dir.join(format!("{name} {stamp}")))
}

pub fn read(app: &Path, model: &Model, driver: &Driver, port: &str, progress: Progress, ask: Ask) -> Result<ReadResult, String> {
    let request = json!({"do": "read", "id": driver.id, "port": port, "copy": copy_place(model)?});
    let done = run(app, request, progress, ask, &mut None)?;
    Ok(ReadResult {
        channels: done["channels"].as_array().map(|a| a.iter().map(memory).collect()).unwrap_or_default(),
        backup: done["copy"].as_str().map(PathBuf::from),
        notes: texts(&done["notes"]),
        refined: refined(model, driver, &done),
    })
}

pub fn write(app: &Path, model: &Model, driver: &Driver, port: &str, source: &Source, progress: Progress, ask: Ask) -> Result<WriteResult, String> {
    let mut request = json!({"id": driver.id, "port": port, "copy": copy_place(model)?});
    match source {
        Source::Channels(list) => {
            request["do"] = "write".into();
            request["channels"] = list.iter().map(|m| to_json(model, m)).collect();
        }
        Source::SafetyCopy(path) => {
            request["do"] = "restore".into();
            request["source"] = json!(path);
        }
    }
    let mut copy = None;
    let done = run(app, request, progress, ask, &mut copy).map_err(|e| match &copy {
        Some(_) => format!("{e} A safety copy from before was saved."),
        None => e,
    })?;
    Ok(WriteResult {
        written: done["written"].as_u64().unwrap_or(0) as usize,
        backup: copy,
        notes: texts(&done["notes"]),
        refined: refined(model, driver, &done),
    })
}

/// These need the drivers (downloaded or an installed app), and the program
/// built first: `cargo build && cargo test -- --ignored engine`. They run with
/// every source of drivers that is on this computer.
#[cfg(all(test, unix))]
mod tests {
    use super::super::link::Link;
    use super::super::practice::PracticeRadio;
    use super::*;
    use std::io::Read;
    use std::time::Duration;

    fn sources() -> Vec<PathBuf> {
        let mut all: Vec<PathBuf> = super::super::support::installed().into_iter().collect();
        all.extend(["/Applications/CHIRP.app"].map(PathBuf::from).into_iter().filter(|p| usable(p)));
        assert!(!all.is_empty(), "no radio drivers on this computer");
        all
    }

    fn sample() -> Vec<Memory> {
        let base = Memory { freq: 146_940_000, name: "W1ABC".into(), power: "4W".into(), offset: 0, ..Default::default() };
        vec![
            Memory { duplex: "-".into(), offset: 600_000, tmode: "Tone".into(), rtone: 1000, ..base.clone() },
            Memory { name: "FRS 1".into(), freq: 462_562_500, mode: "NFM".into(), tuning_step: 1250, power: "1W".into(), ..base.clone() },
            Memory { name: "WX 1".into(), freq: 162_550_000, duplex: "off".into(), ..base },
        ]
    }

    #[test]
    #[ignore = "needs the original app"]
    fn engine_lists_every_radio() {
        for app in sources() {
            lists_every_radio(&app);
        }
    }

    fn lists_every_radio(app: &Path) {
        let all = list(app).unwrap();
        assert!(all.len() > 500, "{}", all.len());
        for e in &all {
            let m = model(e);
            // Must never panic, whatever the radio offers.
            for c in sample() {
                m.check(&c);
                m.power_label(&c.power);
            }
        }
    }

    /// The original's own driver, over a pretend cable, against our practice
    /// radio: read, send, read again, put the safety copy back.
    #[test]
    #[ignore = "needs the original app"]
    fn engine_talks_through_a_cable() {
        for app in sources() {
            talks_through_a_cable(&app);
        }
    }

    fn talks_through_a_cable(app: &Path) {
        let (mut ours, theirs) = serialport::TTYPort::pair().unwrap();
        let port = serialport::SerialPort::name(&theirs).unwrap();
        serialport::SerialPort::set_timeout(&mut ours, Duration::from_millis(5)).unwrap();
        // While deaf, the radio ignores everything, like a radio that needs
        // switching off and on before it listens again.
        let deaf = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let deaf_radio = deaf.clone();
        std::thread::spawn(move || {
            let _keep = theirs;
            let mut radio = PracticeRadio::new_seeded(&super::super::MODELS[0]);
            radio.set_timeout(Duration::ZERO);
            let mut buf = [0u8; 256];
            loop {
                if let Ok(n) = ours.read(&mut buf)
                    && !deaf_radio.load(std::sync::atomic::Ordering::SeqCst)
                {
                    radio.write(&buf[..n]).unwrap();
                }
                let out = radio.read(4096).unwrap();
                if !out.is_empty() {
                    ours.write_all(&out).unwrap();
                }
            }
        });
        let features = json!({"first": 0, "last": 127, "powers": [["High", "4W"], ["Low", "1W"]]});
        let m = build("Test UV-5R", "Baofeng_UV-5R", false, &features);
        let d = m.driver.as_ref().unwrap();
        let before = read(app, m, d, &port, &mut |_, _| {}, &mut |_, _| true).unwrap();
        assert_eq!(before.channels.len(), 3);
        // The driver's own notes come before anything starts; nothing waits
        // between the safety copy and the send.
        let copied = std::cell::Cell::new(false);
        let sent = write(app, m, d, &port, &Source::Channels(sample()), &mut |part, _| copied.set(copied.get() || part > 0.0), &mut |title, text| {
            assert!(!copied.get(),"asked to continue between copying and sending: {title}: {text}");
            true
        })
        .unwrap();
        assert_eq!((sent.written, sent.notes.len()), (3, 0), "{:?}", sent.notes);
        let after = read(app, m, d, &port, &mut |_, _| {}, &mut |_, _| true).unwrap();
        for (got, want) in after.channels.iter().zip(sample()) {
            assert_eq!((&got.name, got.freq, got.tx_freq(), &got.tmode, &got.mode), (&want.name, want.freq, want.tx_freq(), &want.tmode, &want.mode));
        }
        let back = write(app, m, d, &port, &Source::SafetyCopy(sent.backup.unwrap()), &mut |_, _| {}, &mut |_, _| true).unwrap();
        assert_eq!(back.written, 3);
        let again = read(app, m, d, &port, &mut |_, _| {}, &mut |_, _| true).unwrap();
        assert_eq!(again.channels, before.channels);

        // A radio that stops listening after the copy: nothing is sent, and
        // HAMCraft asks for it to be switched off and on, then sends.
        use std::sync::atomic::Ordering::SeqCst;
        let asked = std::cell::Cell::new(0);
        let sent = write(
            app,
            m,
            d,
            &port,
            &Source::Channels(sample()),
            &mut |_, text| {
                if text.starts_with("Preparing") {
                    deaf.store(true, SeqCst);
                }
            },
            &mut |title, _| {
                if title.starts_with("Switch the radio off") {
                    asked.set(asked.get() + 1);
                    deaf.store(false, SeqCst);
                }
                true
            },
        )
        .unwrap();
        assert_eq!((asked.get(), sent.written), (1, 3));
        let last = read(app, m, d, &port, &mut |_, _| {}, &mut |_, _| true).unwrap();
        assert_eq!(last.channels, after.channels);
    }
}
