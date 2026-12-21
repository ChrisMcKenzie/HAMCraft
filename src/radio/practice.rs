//! A pretend radio: answers the same bytes a real one should, so reading and
//! sending can be tried (and tested) without a cable.

use super::Model;
use super::link::Link;
use crate::model::Memory;
use std::collections::VecDeque;
use std::sync::Mutex;
use std::time::Duration;

/// What the practice radio remembers between two uses, per model.
static REMEMBERED: Mutex<Vec<(&'static str, Vec<u8>)>> = Mutex::new(Vec::new());

pub struct PracticeRadio {
    model: &'static Model,
    mem: Vec<u8>,
    inbox: Vec<u8>,
    out: VecDeque<u8>,
    awake: bool,
    unplug_in: Option<usize>,
    keep: bool,
}

impl PracticeRadio {
    pub fn new(model: &'static Model) -> Self {
        let known = REMEMBERED.lock().unwrap().iter().find(|(m, _)| *m == model.short).map(|(_, d)| d.clone());
        let mut r = Self::new_seeded(model);
        if let Some(mem) = known {
            r.mem = mem;
        }
        r.keep = true;
        r
    }

    /// No channels; the areas around them hold filler so stray writes show.
    pub fn blank(model: &'static Model) -> Self {
        let mut mem = vec![0xFF; 0x2000];
        mem[0x0800..0x1000].fill(0x01);
        mem[0x1800..0x2000].fill(0x02);
        let version = format!("{:<14}", format!("{}297", model.firmware[0]));
        mem[0x1EF0..0x1EFE].copy_from_slice(&version.as_bytes()[..14]);
        PracticeRadio { model, mem, inbox: vec![], out: VecDeque::new(), awake: false, unplug_in: None, keep: false }
    }

    pub fn new_seeded(model: &'static Model) -> Self {
        let mut r = Self::blank(model);
        let make = |name: &str, freq: u64, duplex: &str| Memory {
            name: name.into(),
            freq,
            duplex: duplex.into(),
            ..Default::default()
        };
        let chans = [make("2m Call", 146_520_000, ""), make("Demo R", 146_940_000, "-"), make("WX 1", 162_550_000, "off")];
        let mut image = vec![0; 8];
        image.extend_from_slice(&r.mem[..0x1800]);
        image.extend_from_slice(&r.mem[0x1EC0..]);
        if let Ok((img, _)) = super::uv5r::build_image(model, &image, &chans, &mut vec![]) {
            r.mem[..0x1800].copy_from_slice(&img[8..0x1808]);
        }
        r
    }

    fn handle(&mut self) {
        while let Some(&cmd) = self.inbox.first() {
            let have = self.inbox.len();
            if !self.awake {
                if have < 7 {
                    return;
                }
                let magic: Vec<u8> = self.inbox.drain(..7).collect();
                if self.model.idents.iter().any(|m| m[..] == magic[..]) {
                    self.awake = true;
                    self.out.push_back(0x06);
                }
                continue;
            }
            match cmd {
                0x02 => {
                    self.inbox.remove(0);
                    self.out.extend([0xAA, 0x36, 0x74, 0x04, 0x00, 0x05, 0x20, 0xDD]);
                }
                0x06 => {
                    self.inbox.remove(0);
                    self.out.push_back(0x06);
                }
                b'S' => {
                    if have < 4 {
                        return;
                    }
                    let c: Vec<u8> = self.inbox.drain(..4).collect();
                    let at = u16::from_be_bytes([c[1], c[2]]) as usize;
                    self.out.extend([b'X', c[1], c[2], c[3]]);
                    self.out.extend(&self.mem[at..at + c[3] as usize]);
                }
                b'X' => {
                    if have < 4 || have < 4 + self.inbox[3] as usize {
                        return;
                    }
                    let n = self.inbox[3] as usize;
                    let c: Vec<u8> = self.inbox.drain(..4 + n).collect();
                    let at = u16::from_be_bytes([c[1], c[2]]) as usize;
                    self.mem[at..at + n].copy_from_slice(&c[4..]);
                    self.out.push_back(0x06);
                }
                b'P' => self.awake = false, // a new session starts
                _ => {
                    self.inbox.remove(0);
                }
            }
        }
    }
}

#[cfg(test)]
impl PracticeRadio {
    pub fn memory(&self) -> &[u8] {
        &self.mem
    }
    pub fn poke(&mut self, at: usize, v: u8) {
        self.mem[at] = v;
    }
    pub fn unplug_after(&mut self, bytes: usize) {
        self.unplug_in = Some(bytes);
    }
}

impl Drop for PracticeRadio {
    fn drop(&mut self) {
        if self.keep {
            let mut all = REMEMBERED.lock().unwrap();
            all.retain(|(m, _)| *m != self.model.short);
            all.push((self.model.short, std::mem::take(&mut self.mem)));
        }
    }
}

impl Link for PracticeRadio {
    fn write(&mut self, data: &[u8]) -> Result<(), String> {
        self.inbox.extend_from_slice(data);
        self.handle();
        Ok(())
    }

    fn read(&mut self, n: usize) -> Result<Vec<u8>, String> {
        let mut n = n.min(self.out.len());
        if let Some(left) = &mut self.unplug_in {
            n = n.min(*left);
            *left -= n;
        }
        Ok(self.out.drain(..n).collect())
    }

    fn set_timeout(&mut self, _: Duration) {}

    fn pause(&mut self, ms: u64) {
        if self.keep {
            std::thread::sleep(Duration::from_millis(ms.min(50) / 5));
        }
    }
}
