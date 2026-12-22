//! Redragon K617 Fizz, USB 258a:0049.
//!
//! The protocol was worked out by its owners, not published by Redragon. This
//! follows notes from fizz-rgb-windows, fizz-lighting and redragon-k617 on
//! GitHub (all MIT). What matters here:
//!
//! * Report 8 is a live picture: 382 bytes, one colour per key, held in the
//!   keyboard's memory only. Not every K617 has it.
//! * Reports 5 and 6 read and write the saved lighting. Writing goes to storage
//!   that wears out, so it happens once, to put things back at the end.
//! * Lights stay on the last picture until the saved lighting is written back
//!   or the keyboard is unplugged.
//!
//! Other keyboards share this USB id, so nothing is sent until the device itself
//! lists report 8 at exactly the right size.

use std::{
    collections::{HashMap, HashSet},
    fs,
    path::{Path, PathBuf},
    thread::sleep,
    time::Duration,
};

use hidapi::{HidApi, HidDevice};

use super::{Board, Frame, KEYS};

const VID: u16 = 0x258a;
const PID: u16 = 0x0049;
const VENDOR_PAGE: u16 = 0xff00;

const COMMAND: u8 = 5;
const STORE: u8 = 6;
const LIVE: u8 = 8;
const LIVE_LEN: usize = 382;
const STORE_LEN: usize = 1032;
/// The saved lighting inside a report 6 reply.
const SAVED: std::ops::Range<usize> = 8..144;

/// Where each of `KEYS` sits in the live picture. The matrix runs down columns of six.
#[rustfmt::skip]
const SLOT: [u8; KEYS.len()] = [
    1, 7, 13, 19, 25, 31, 37, 43, 49, 55, 61, 67, 73, 79,
    2, 8, 14, 20, 26, 32, 38, 44, 50, 56, 62, 68, 74, 80,
    3, 9, 15, 21, 27, 33, 39, 45, 51, 57, 63, 69, 81,
    4, 10, 16, 22, 28, 34, 40, 46, 52, 58, 64, 82,
    5, 11, 17, 35, 53, 59, 77, 83,
];

/// Sending and reading reports. Tests swap in a pretend keyboard.
pub trait Port: Send {
    fn send(&mut self, bytes: &[u8]) -> Result<(), String>;
    fn read(&mut self, report: u8, len: usize) -> Result<Vec<u8>, String>;
}

pub struct K617<P: Port> {
    port: P,
    saved: Option<Vec<u8>>,
    file: PathBuf,
    used: bool,
}

impl<P: Port> K617<P> {
    /// `file` keeps the saved lighting across a crash, when it could not be put back.
    pub fn new(mut port: P, file: &Path) -> Self {
        let left_over = fs::read(file).ok().filter(|b| is_saved(b));
        let saved = left_over.or_else(|| read_saved(&mut port).ok());
        if let Some(s) = &saved {
            if let Some(dir) = file.parent() {
                let _ = fs::create_dir_all(dir);
            }
            let _ = fs::write(file, s);
        }
        Self { port, saved, file: file.to_path_buf(), used: false }
    }
}

fn read_saved<P: Port>(port: &mut P) -> Result<Vec<u8>, String> {
    port.send(&[COMMAND, 0x83, 0xb6, 0, 0, 0])?;
    sleep(Duration::from_millis(60));
    let reply = port.read(STORE, STORE_LEN)?;
    if reply.len() < SAVED.end || reply[..3] != [STORE, 0x83, 0xb6] {
        return Err("unexpected reply".into());
    }
    let saved = reply[SAVED].to_vec();
    is_saved(&saved).then_some(saved).ok_or_else(|| "unexpected reply".into())
}

/// Checks the marker and that the effect number is one the keyboard has.
/// Anything else is never written back.
fn is_saved(b: &[u8]) -> bool {
    b.len() == SAVED.len() && b[6..8] == [0x5a, 0xa5] && (1..=22).contains(&b[13])
}

/// These LEDs follow the number they are given directly, with no gamma, and their
/// blue is strong. Without this, orange looks white and dim colours look bright.
fn correct(v: u8, gain: f32) -> u8 {
    ((v as f32 / 255.0).powf(1.9) * gain * 255.0).round() as u8
}

pub fn picture(frame: &Frame) -> [u8; LIVE_LEN] {
    let mut out = [0; LIVE_LEN];
    out[..4].copy_from_slice(&[LIVE, 0x0a, 0x7a, 0x01]);
    let mut put = |slot: u8, c: [u8; 3]| {
        let at = 4 + slot as usize * 3;
        out[at..at + 3].copy_from_slice(&c);
    };
    for (rgb, &slot) in frame.chunks_exact(3).zip(&SLOT) {
        let c = [correct(rgb[0], 1.0), correct(rgb[1], 0.9), correct(rgb[2], 0.7)];
        put(slot, c);
        if slot == 1 {
            // Owners disagree on whether Escape is 0 or 1. The other one lights nothing.
            put(0, c);
        }
    }
    out
}

impl<P: Port> Board for K617<P> {
    fn name(&self) -> String {
        "Redragon K617 Fizz".into()
    }

    fn show(&mut self, frame: &Frame) -> Result<(), String> {
        self.used = true;
        self.port
            .send(&picture(frame))
            .map_err(|e| format!("The K617 stopped answering ({e})."))
    }

    fn finish(&mut self) -> Result<(), String> {
        if !self.used {
            let _ = fs::remove_file(&self.file);
            return Ok(());
        }
        let Some(saved) = &self.saved else {
            // Nothing safe to put back, so leave plain light to type by.
            return self.port.send(&picture(&[90; super::FRAME]));
        };
        let mut block = vec![0; STORE_LEN];
        block[..3].copy_from_slice(&[STORE, 0x03, 0xb6]);
        block[SAVED].copy_from_slice(saved);
        self.port.send(&block)?;
        let _ = fs::remove_file(&self.file);
        Ok(())
    }
}

/// Feature report sizes in bytes, report id included, from a HID descriptor.
fn feature_sizes(descriptor: &[u8]) -> HashMap<u8, usize> {
    let mut bits: HashMap<u8, usize> = HashMap::new();
    let (mut id, mut size, mut count) = (0u8, 0usize, 0usize);
    let mut stack = Vec::new();
    let mut i = 0;
    while i < descriptor.len() {
        let head = descriptor[i];
        if head == 0xfe {
            // Long item: its length is in the next byte.
            i += 3 + descriptor.get(i + 1).copied().unwrap_or(0) as usize;
            continue;
        }
        let len = [0, 1, 2, 4][(head & 3) as usize];
        let Some(data) = descriptor.get(i + 1..i + 1 + len) else { break };
        let value = data.iter().rev().fold(0usize, |v, b| (v << 8) | *b as usize);
        match head & 0xfc {
            0x74 => size = value,
            0x94 => count = value,
            0x84 => id = value as u8,
            0xa4 => stack.push((id, size, count)),
            0xb4 => (id, size, count) = stack.pop().unwrap_or((id, size, count)),
            0xb0 => *bits.entry(id).or_default() += size * count,
            _ => {}
        }
        i += 1 + len;
    }
    bits.into_iter().map(|(id, b)| (id, b.div_ceil(8) + 1)).collect()
}

/// Windows shows each report as its own device; Linux and macOS show one for all.
pub struct Usb {
    devices: Vec<HidDevice>,
    route: HashMap<u8, usize>,
}

impl Usb {
    fn device(&self, report: u8) -> Result<&HidDevice, String> {
        let i = self.route.get(&report).ok_or("no such report")?;
        Ok(&self.devices[*i])
    }
}

impl Port for Usb {
    fn send(&mut self, bytes: &[u8]) -> Result<(), String> {
        self.device(bytes[0])?.send_feature_report(bytes).map_err(|e| e.to_string())
    }

    fn read(&mut self, report: u8, len: usize) -> Result<Vec<u8>, String> {
        let mut buf = vec![0; len + 1];
        buf[0] = report;
        let n = self.device(report)?.get_feature_report(&mut buf).map_err(|e| e.to_string())?;
        buf.truncate(n.min(len));
        Ok(buf)
    }
}

const NO_LIVE: &str = "Your K617 is an edition that can't show live lights: its USB interface doesn't offer them. \
    The lights will stay on screen.";
const NO_ACCESS: &str = if cfg!(target_os = "linux") {
    "Your K617 is plugged in, but Linux won't let Tapdeck use it. The README has a one-line rule that allows it."
} else {
    "Your K617 is plugged in, but Tapdeck can't reach its lights. Close the Redragon software and any other lighting app."
};

/// None means no K617 is plugged in.
pub fn find(file: &Path) -> Result<Option<K617<Usb>>, String> {
    let api = HidApi::new().map_err(|e| format!("USB devices can't be read ({e})."))?;
    let mut seen = HashSet::new();
    let mut usb = Usb { devices: Vec::new(), route: HashMap::new() };
    let mut refused = false;
    let mut present = false;
    for info in api.device_list() {
        if info.vendor_id() != VID || info.product_id() != PID {
            continue;
        }
        present = true;
        if info.usage_page() != VENDOR_PAGE || !seen.insert(info.path().to_owned()) {
            continue;
        }
        let Ok(device) = info.open_device(&api) else {
            refused = true;
            continue;
        };
        let mut buf = vec![0; hidapi::MAX_REPORT_DESCRIPTOR_SIZE];
        let Ok(n) = device.get_report_descriptor(&mut buf) else { continue };
        let index = usb.devices.len();
        for (report, len) in feature_sizes(&buf[..n]) {
            let expected = match report {
                COMMAND => 6,
                STORE => STORE_LEN,
                LIVE => LIVE_LEN,
                _ => continue,
            };
            if len == expected {
                usb.route.insert(report, index);
            }
        }
        usb.devices.push(device);
    }
    match () {
        _ if !present => Ok(None),
        _ if usb.route.contains_key(&LIVE) => Ok(Some(K617::new(usb, file))),
        _ if refused || usb.devices.is_empty() => Err(NO_ACCESS.into()),
        _ => Err(NO_LIVE.into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, Mutex};

    /// What interface 1 of a real K617 without live lights says about itself.
    #[rustfmt::skip]
    const WITHOUT_LIVE: &[u8] = &[
        0x06, 0x01, 0x00, 0x09, 0x80, 0xa1, 0x01, 0x85, 0x01, 0x19, 0x81, 0x29, 0x83, 0x15, 0x00, 0x25, 0x01, 0x95,
        0x03, 0x75, 0x01, 0x81, 0x02, 0x95, 0x01, 0x75, 0x05, 0x81, 0x01, 0xc0, 0x05, 0x0c, 0x09, 0x01, 0xa1, 0x01,
        0x85, 0x02, 0x19, 0x00, 0x2a, 0xff, 0x02, 0x15, 0x00, 0x26, 0xff, 0x7f, 0x95, 0x01, 0x75, 0x10, 0x81, 0x00,
        0xc0, 0x06, 0x00, 0xff, 0x09, 0x01, 0xa1, 0x01, 0x85, 0x03, 0x15, 0x00, 0x26, 0xff, 0x00, 0x09, 0x2f, 0x75,
        0x08, 0x95, 0x03, 0x81, 0x02, 0xc0, 0x05, 0x01, 0x09, 0x06, 0xa1, 0x01, 0x85, 0x04, 0x05, 0x07, 0x19, 0x04,
        0x29, 0x70, 0x15, 0x00, 0x25, 0x01, 0x75, 0x01, 0x95, 0x78, 0x81, 0x02, 0xc0, 0x06, 0x00, 0xff, 0x09, 0x01,
        0xa1, 0x01, 0x85, 0x05, 0x15, 0x00, 0x26, 0xff, 0x00, 0x19, 0x01, 0x29, 0x02, 0x75, 0x08, 0x95, 0x05, 0xb1,
        0x02, 0xc0, 0x06, 0x00, 0xff, 0x09, 0x01, 0xa1, 0x01, 0x85, 0x06, 0x15, 0x00, 0x26, 0xff, 0x00, 0x19, 0x01,
        0x29, 0x02, 0x75, 0x08, 0x96, 0x07, 0x04, 0xb1, 0x02, 0xc0, 0x05, 0x01, 0x09, 0x02, 0xa1, 0x01, 0x85, 0x07,
        0x09, 0x01, 0xa1, 0x00, 0x05, 0x09, 0x15, 0x00, 0x25, 0x01, 0x19, 0x01, 0x29, 0x05, 0x75, 0x01, 0x95, 0x05,
        0x81, 0x02, 0x95, 0x03, 0x81, 0x01, 0x05, 0x01, 0x16, 0x00, 0x80, 0x26, 0xff, 0x7f, 0x09, 0x30, 0x09, 0x31,
        0x75, 0x10, 0x95, 0x02, 0x81, 0x06, 0x15, 0x81, 0x25, 0x7f, 0x09, 0x38, 0x75, 0x08, 0x95, 0x01, 0x81, 0x06,
        0x05, 0x0c, 0x0a, 0x38, 0x02, 0x95, 0x01, 0x81, 0x06, 0xc0, 0xc0,
    ];

    /// The same keyboard with the extra collection that newer notes describe.
    fn with_live() -> Vec<u8> {
        let mut d = WITHOUT_LIVE.to_vec();
        d.extend([
            0x06, 0x00, 0xff, 0x09, 0x01, 0xa1, 0x01, 0x85, 0x08, 0x15, 0x00, 0x26, 0xff, 0x00, 0x19, 0x01, 0x29, 0x02,
            0x75, 0x08, 0x96, 0x7d, 0x01, 0xb1, 0x02, 0xc0,
        ]);
        d
    }

    #[test]
    fn tells_the_two_editions_apart() {
        let old = feature_sizes(WITHOUT_LIVE);
        assert_eq!(old.get(&COMMAND), Some(&6));
        assert_eq!(old.get(&STORE), Some(&STORE_LEN));
        assert_eq!(old.get(&LIVE), None);
        assert_eq!(feature_sizes(&with_live()).get(&LIVE), Some(&LIVE_LEN));
        // Cut-off and junk descriptors must not crash.
        for n in 0..WITHOUT_LIVE.len() {
            feature_sizes(&WITHOUT_LIVE[..n]);
        }
        feature_sizes(&[0xfe, 0xff, 0xb7, 0xff]);
    }

    fn reply() -> Vec<u8> {
        let mut r = vec![0; STORE_LEN];
        r[..3].copy_from_slice(&[6, 0x83, 0xb6]);
        r[14..18].copy_from_slice(&[0x5a, 0xa5, 3, 3]);
        r[21] = 0x12;
        r[22] = 0x20;
        r[69] = 0x44;
        r
    }

    #[derive(Clone)]
    struct Pretend {
        log: Arc<Mutex<Vec<Vec<u8>>>>,
        reply: Vec<u8>,
    }
    impl Port for Pretend {
        fn send(&mut self, bytes: &[u8]) -> Result<(), String> {
            self.log.lock().unwrap().push(bytes.to_vec());
            Ok(())
        }
        fn read(&mut self, _: u8, _: usize) -> Result<Vec<u8>, String> {
            Ok(self.reply.clone())
        }
    }
    fn pretend(reply: Vec<u8>) -> Pretend {
        Pretend { log: Default::default(), reply }
    }
    fn file(name: &str) -> PathBuf {
        let p = std::env::temp_dir().join(format!("tapdeck-{}-{name}", std::process::id()));
        let _ = fs::remove_file(&p);
        p
    }

    #[test]
    fn colours_land_on_the_right_keys() {
        let mut frame = [0; crate::keylights::FRAME];
        for (key, c) in [("KeyG", [255, 0, 0]), ("Space", [0, 255, 0]), ("Escape", [0, 0, 255])] {
            let i = KEYS.iter().position(|k| *k == key).unwrap();
            frame[i * 3..i * 3 + 3].copy_from_slice(&c);
        }
        let p = picture(&frame);
        assert_eq!(p[..4], [8, 0x0a, 0x7a, 1]);
        assert_eq!(p[4 + 33 * 3], 255);
        assert_eq!(p[4 + 35 * 3 + 1], 230);
        assert_eq!((p[6], p[9]), (179, 179));
        assert_eq!(p[4..].iter().filter(|b| **b > 0).count(), 4);
        assert_eq!(SLOT.iter().collect::<HashSet<_>>().len(), KEYS.len());
    }

    #[test]
    fn storage_is_written_once_and_only_with_what_was_there() {
        let port = pretend(reply());
        let f = file("restore");
        let mut k = K617::new(port.clone(), &f);
        assert!(f.exists(), "kept in case of a crash");
        for i in 0..50 {
            k.show(&[i; crate::keylights::FRAME]).unwrap();
        }
        k.finish().unwrap();
        let log = port.log.lock().unwrap();
        let stored: Vec<_> = log.iter().filter(|m| m[0] == STORE).collect();
        assert_eq!(stored.len(), 1);
        assert_eq!(stored[0].len(), STORE_LEN);
        assert_eq!(stored[0][..8], [6, 3, 0xb6, 0, 0, 0, 0, 0]);
        assert_eq!(stored[0][SAVED], reply()[SAVED]);
        assert!(!f.exists());
    }

    #[test]
    fn odd_replies_are_never_written_back() {
        let mut wrong_effect = reply();
        wrong_effect[21] = 99;
        for bad in [vec![], vec![0; STORE_LEN], reply()[..100].to_vec(), wrong_effect] {
            let port = pretend(bad);
            let mut k = K617::new(port.clone(), &file("odd"));
            k.show(&[9; crate::keylights::FRAME]).unwrap();
            k.finish().unwrap();
            assert!(port.log.lock().unwrap().iter().all(|m| m[0] != STORE));
        }
    }

    #[test]
    fn after_a_crash_the_original_lighting_still_comes_back() {
        let f = file("crash");
        let first = K617::new(pretend(reply()), &f);
        drop(first);
        let mut frozen = reply();
        frozen[21] = 21;
        let port = pretend(frozen);
        let mut k = K617::new(port.clone(), &f);
        k.show(&[1; crate::keylights::FRAME]).unwrap();
        k.finish().unwrap();
        assert_eq!(port.log.lock().unwrap().last().unwrap()[21], 0x12);
    }

    #[test]
    fn untouched_if_no_light_was_ever_sent() {
        let port = pretend(reply());
        let mut k = K617::new(port.clone(), &file("unused"));
        k.finish().unwrap();
        assert!(port.log.lock().unwrap().iter().all(|m| m[0] == COMMAND));
    }
}
