//! Redragon keyboards built on a Sinowealth chip, USB 258a:0049. Owners have
//! this working on the K617 Fizz, the K631 Pro and the KS82-B.
//!
//! The protocol was worked out by those owners, not published by Redragon. This
//! follows notes from fizz-rgb-windows, fizz-lighting, redragon-k617 and
//! redragon-ks82b-rgb on GitHub (all MIT). What matters here:
//!
//! * Report 8 is a live picture: 382 bytes, one colour per key, held in the
//!   keyboard's memory only. Not every keyboard has it.
//! * Reports 5 and 6 read and write the saved lighting. Writing goes to storage
//!   that wears out, so it happens once, to put things back at the end.
//! * Lights stay on the last picture until the saved lighting is written back
//!   or the keyboard is unplugged.
//!
//! Many keyboards share this USB id, so nothing is sent until the device itself
//! lists report 8 at exactly the right size.

use std::{
    fs,
    path::{Path, PathBuf},
    thread::sleep,
    time::Duration,
};

use hidapi::HidApi;

use super::{
    hid::{self, Port, Usb},
    Board, Frame, KEYS,
};

const VID: u16 = 0x258a;
const PID: u16 = 0x0049;
const VENDOR_PAGE: u16 = 0xff00;

const COMMAND: u8 = 5;
const STORE: u8 = 6;
const LIVE: u8 = 8;
const LIVE_LEN: usize = 382;
const SLOTS: usize = 126;
const STORE_LEN: usize = 1032;
/// The saved lighting inside a report 6 reply.
const SAVED: std::ops::Range<usize> = 8..144;

/// Where each of `KEYS` sits in the live picture. The matrix runs down columns of six.
/// Letters and numbers are the same on all three boards. A few keys around them are not.
#[rustfmt::skip]
const SLOT: [u8; KEYS.len()] = [
    1, 7, 13, 19, 25, 31, 37, 43, 49, 55, 61, 67, 73, 79,
    2, 8, 14, 20, 26, 32, 38, 44, 50, 56, 62, 68, 74, 80,
    3, 9, 15, 21, 27, 33, 39, 45, 51, 57, 63, 69, 81,
    4, 10, 16, 22, 28, 34, 40, 46, 52, 58, 64, 82,
    5, 11, 17, 35, 53, 59, 77, 83,
];

pub struct Redragon<P: Port> {
    port: P,
    saved: Option<Vec<u8>>,
    file: PathBuf,
    used: bool,
}

impl<P: Port> Redragon<P> {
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

/// Caps Lock, among `KEYS`.
const CAPS: usize = 28;

pub fn picture(frame: &Frame) -> [u8; LIVE_LEN] {
    let mut out = [0; LIVE_LEN];
    out[..4].copy_from_slice(&[LIVE, 0x0a, 0x7a, 0x01]);
    let colour = |rgb: &[u8]| [correct(rgb[0], 1.0), correct(rgb[1], 0.9), correct(rgb[2], 0.7)];
    // Arrows, F keys and the like get the light of a key Tapdeck never plays on.
    let quiet = colour(&frame[CAPS * 3..CAPS * 3 + 3]);
    for slot in out[4..4 + SLOTS * 3].chunks_exact_mut(3) {
        slot.copy_from_slice(&quiet);
    }
    let mut put = |slot: u8, c: [u8; 3]| {
        let at = 4 + slot as usize * 3;
        out[at..at + 3].copy_from_slice(&c);
    };
    for (rgb, &slot) in frame.chunks_exact(3).zip(&SLOT) {
        let c = colour(rgb);
        put(slot, c);
        if slot == 1 {
            // Owners disagree on whether Escape is 0 or 1. The other one lights nothing.
            put(0, c);
        }
    }
    out
}

impl<P: Port> Board for Redragon<P> {
    fn name(&self) -> String {
        "Redragon keyboard".into()
    }

    fn show(&mut self, frame: &Frame) -> Result<(), String> {
        self.used = true;
        self.port
            .send(&picture(frame))
            .map_err(|e| format!("The Redragon keyboard stopped answering ({e})."))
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

const NO_LIVE: &str = "Your Redragon keyboard doesn't offer live lights over USB, so they will stay on screen. \
    Some editions of the same model do.";
const NO_ACCESS: &str = if cfg!(target_os = "linux") {
    "Your Redragon keyboard is plugged in, but Linux won't let Tapdeck use it. The README has a one-line rule that allows it."
} else {
    "Your Redragon keyboard is plugged in, but Tapdeck can't reach its lights. Close the Redragon software and any other lighting app."
};

/// None means there is no such keyboard.
pub fn find(api: &HidApi, file: &Path) -> Result<Option<Redragon<Usb>>, String> {
    let ours = |i: &hidapi::DeviceInfo| {
        // The GK850 shares the id, but its owner reports it has no live mode.
        let other = i.product_string().is_some_and(|p| p.contains("GK850"));
        i.vendor_id() == VID && i.product_id() == PID && !other
    };
    if !api.device_list().any(ours) {
        return Ok(None);
    }
    let found = hid::open(api, |i| ours(i) && i.usage_page() == VENDOR_PAGE);
    if can_show(&found.reports) {
        return Ok(Some(Redragon::new(found.usb, file)));
    }
    Err(if found.refused || found.reports.is_empty() { NO_ACCESS } else { NO_LIVE }.into())
}

fn can_show(reports: &std::collections::HashMap<u8, hid::Report>) -> bool {
    reports.get(&LIVE).is_some_and(|r| r.len == LIVE_LEN)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        collections::HashSet,
        sync::{Arc, Mutex},
    };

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
        let old = hid::feature_reports(WITHOUT_LIVE);
        assert_eq!(old[&COMMAND].len, 6);
        assert_eq!(old[&STORE].len, STORE_LEN);
        assert!(!can_show(&old));
        assert!(can_show(&hid::feature_reports(&with_live())));
        // Cut-off descriptors must not crash.
        for n in 0..WITHOUT_LIVE.len() {
            hid::feature_reports(&WITHOUT_LIVE[..n]);
        }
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
        assert_eq!(KEYS[CAPS], "CapsLock");
    }

    #[test]
    fn keys_tapdeck_does_not_know_get_the_resting_light() {
        let p = picture(&[90; crate::keylights::FRAME]);
        assert!(p[4..4 + SLOTS * 3].chunks_exact(3).all(|c| c == &p[4..7] && c[0] > 0));
    }

    #[test]
    fn storage_is_written_once_and_only_with_what_was_there() {
        let port = pretend(reply());
        let f = file("restore");
        let mut k = Redragon::new(port.clone(), &f);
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
            let mut k = Redragon::new(port.clone(), &file("odd"));
            k.show(&[9; crate::keylights::FRAME]).unwrap();
            k.finish().unwrap();
            assert!(port.log.lock().unwrap().iter().all(|m| m[0] != STORE));
        }
    }

    #[test]
    fn after_a_crash_the_original_lighting_still_comes_back() {
        let f = file("crash");
        let first = Redragon::new(pretend(reply()), &f);
        drop(first);
        let mut frozen = reply();
        frozen[21] = 21;
        let port = pretend(frozen);
        let mut k = Redragon::new(port.clone(), &f);
        k.show(&[1; crate::keylights::FRAME]).unwrap();
        k.finish().unwrap();
        assert_eq!(port.log.lock().unwrap().last().unwrap()[21], 0x12);
    }

    #[test]
    fn untouched_if_no_light_was_ever_sent() {
        let port = pretend(reply());
        let mut k = Redragon::new(port.clone(), &file("unused"));
        k.finish().unwrap();
        assert!(port.log.lock().unwrap().iter().all(|m| m[0] == COMMAND));
    }
}
