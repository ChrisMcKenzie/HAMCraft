//! The cable: a byte pipe with the read-until-timeout behaviour the radio
//! protocol expects (ask for N bytes, get fewer if the radio stays silent).

use std::io::{Read, Write};
use std::time::{Duration, Instant};

pub trait Link {
    fn write(&mut self, data: &[u8]) -> Result<(), String>;
    /// Read up to `n` bytes. Returns what arrived before the timeout,
    /// which may be fewer than `n` (or none).
    fn read(&mut self, n: usize) -> Result<Vec<u8>, String>;
    fn set_timeout(&mut self, timeout: Duration);
    /// Wait, so a slow radio can keep up.
    fn pause(&mut self, ms: u64) {
        std::thread::sleep(Duration::from_millis(ms));
    }
}

pub struct SerialLink {
    port: Box<dyn serialport::SerialPort>,
    timeout: Duration,
}

impl SerialLink {
    pub fn open(path: &str, baud: u32, timeout: Duration) -> Result<Self, String> {
        let mut port = serialport::new(path, baud)
            .data_bits(serialport::DataBits::Eight)
            .parity(serialport::Parity::None)
            .stop_bits(serialport::StopBits::One)
            .flow_control(serialport::FlowControl::None)
            .timeout(Duration::from_millis(50))
            .open()
            .map_err(|e| {
                format!("Couldn't open the cable ({path}): {e}. Is another program using it, or was it unplugged?")
            })?;
        // Programming cables take their power from these two lines.
        let _ = port.write_data_terminal_ready(true);
        let _ = port.write_request_to_send(true);
        let _ = port.clear(serialport::ClearBuffer::All);
        Ok(SerialLink { port, timeout })
    }
}

impl Link for SerialLink {
    fn write(&mut self, data: &[u8]) -> Result<(), String> {
        self.port.write_all(data).map_err(|e| format!("The cable stopped responding while sending: {e}"))?;
        let _ = self.port.flush();
        Ok(())
    }

    fn read(&mut self, n: usize) -> Result<Vec<u8>, String> {
        let deadline = Instant::now() + self.timeout;
        let mut out = Vec::with_capacity(n);
        let mut buf = [0u8; 256];
        while out.len() < n {
            let want = (n - out.len()).min(buf.len());
            match self.port.read(&mut buf[..want]) {
                Ok(0) => {}
                Ok(k) => out.extend_from_slice(&buf[..k]),
                Err(e) if e.kind() == std::io::ErrorKind::TimedOut => {}
                Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
                Err(e) => return Err(format!("The cable stopped responding: {e}")),
            }
            if Instant::now() >= deadline {
                break;
            }
        }
        Ok(out)
    }

    fn set_timeout(&mut self, timeout: Duration) {
        self.timeout = timeout;
    }
}

#[derive(Clone, Debug)]
pub struct PortInfo {
    pub path: String,
    pub label: String,
    /// A USB serial adapter, so probably the programming cable.
    pub likely: bool,
    /// The built-in pretend radio.
    pub practice: bool,
}

pub const PRACTICE_PORT: &str = "practice://radio";

pub fn list_ports() -> Vec<PortInfo> {
    let mut out = Vec::new();
    if let Ok(ports) = serialport::available_ports() {
        for p in ports {
            let path = p.port_name.clone();
            // macOS lists every device twice; the "cu" one is the one to open.
            if cfg!(target_os = "macos") && !path.starts_with("/dev/cu.") {
                continue;
            }
            let lower = path.to_lowercase();
            if lower.contains("bluetooth") || lower.contains("debug-console") || lower.contains("wlan") {
                continue;
            }
            let short = path.rsplit('/').next().unwrap_or(&path).trim_start_matches("cu.").to_string();
            let (label, likely) = match &p.port_type {
                serialport::SerialPortType::UsbPort(u) => {
                    let name = u.product.clone().or(u.manufacturer.clone()).unwrap_or_else(|| "USB cable".into());
                    (format!("{name} ({short})"), true)
                }
                _ => (short.clone(), lower.contains("usb")),
            };
            out.push(PortInfo { path, label, likely, practice: false });
        }
    }
    out.sort_by_key(|p| !p.likely);
    out.push(PortInfo {
        path: PRACTICE_PORT.into(),
        label: "Practice radio (no cable needed)".into(),
        likely: false,
        practice: true,
    });
    out
}
