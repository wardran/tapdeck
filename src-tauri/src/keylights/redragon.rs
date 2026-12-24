//! Redragon keyboards built on a Sinowealth chip, USB 258a:0049. Owners have
//! this working on the K617 Fizz, the K631 Pro and the KS82-B.
//!
//! The protocol was worked out by those owners, not published by Redragon. This
//! follows notes from fizz-rgb-windows, fizz-lighting, redragon-k617 and
//! redragon-ks82b-rgb on GitHub (all MIT). What matters here:
//!
//! * Report 8 is a live picture: 382 bytes, one colour per key, held in the
//!   keyboard's memory only. Not every keyboard has it.
//! * Reports 5 and 6 read and write the saved lighting, in storage that wears out.
//!   There is no other way to give the keyboard its own lights back, so those are
//!   never sent. The saved lighting is untouched, and shows again once the keyboard
//!   has been without power.
//!
//! Many keyboards share this USB id, so nothing is sent until the device itself
//! lists report 8 at exactly the right size.

use hidapi::HidApi;

use super::{
    hid::{self, Port, Usb},
    Board, Frame, KEYS, RESTING,
};

const VID: u16 = 0x258a;
const PID: u16 = 0x0049;
const VENDOR_PAGE: u16 = 0xff00;

const LIVE: u8 = 8;
const LIVE_LEN: usize = 382;
const SLOTS: usize = 126;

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
    used: bool,
}

/// These LEDs follow the number they are given directly, with no gamma, and their
/// blue is strong. Without this, orange looks white and dim colours look bright.
fn correct(v: u8, gain: f32) -> u8 {
    ((v as f32 / 255.0).powf(1.9) * gain * 255.0).round() as u8
}

pub fn picture(frame: &Frame) -> [u8; LIVE_LEN] {
    let mut out = [0; LIVE_LEN];
    out[..4].copy_from_slice(&[LIVE, 0x0a, 0x7a, 0x01]);
    let colour = |rgb: &[u8]| [correct(rgb[0], 1.0), correct(rgb[1], 0.9), correct(rgb[2], 0.7)];
    // Arrows, F keys and the like.
    let quiet = colour(&frame[RESTING * 3..RESTING * 3 + 3]);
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

    fn fragile(&self) -> bool {
        true
    }

    fn show(&mut self, frame: &Frame) -> Result<(), String> {
        self.used = true;
        self.port
            .send(&picture(frame))
            .map_err(|e| format!("The Redragon keyboard stopped answering ({e})."))
    }

    fn finish(&mut self) -> Result<(), String> {
        // An even light to type by. Its own would take a write to its storage.
        if self.used { self.port.send(&picture(&[90; super::FRAME])) } else { Ok(()) }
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
pub fn find(api: &HidApi) -> Result<Option<Redragon<Usb>>, String> {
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
        return Ok(Some(Redragon { port: found.usb, used: false }));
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
        assert_eq!((old[&5].len, old[&6].len), (6, 1032));
        assert!(!can_show(&old));
        assert!(can_show(&hid::feature_reports(&with_live())));
        // Cut-off descriptors must not crash.
        for n in 0..WITHOUT_LIVE.len() {
            hid::feature_reports(&WITHOUT_LIVE[..n]);
        }
    }

    #[derive(Clone, Default)]
    struct Pretend(Arc<Mutex<Vec<Vec<u8>>>>);
    impl Port for Pretend {
        fn send(&mut self, bytes: &[u8]) -> Result<(), String> {
            self.0.lock().unwrap().push(bytes.to_vec());
            Ok(())
        }
        fn read(&mut self, _: u8, _: usize) -> Result<Vec<u8>, String> {
            panic!("nothing to read")
        }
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
        assert_eq!(KEYS[RESTING], "CapsLock");
    }

    #[test]
    fn keys_tapdeck_does_not_know_get_the_resting_light() {
        let p = picture(&[90; crate::keylights::FRAME]);
        assert!(p[4..4 + SLOTS * 3].chunks_exact(3).all(|c| c == &p[4..7] && c[0] > 0));
    }

    #[test]
    fn only_live_pictures_are_ever_sent() {
        let port = Pretend::default();
        let mut k = Redragon { port: port.clone(), used: false };
        k.finish().unwrap();
        assert!(port.0.lock().unwrap().is_empty(), "untouched if no light was ever sent");
        for i in 0..50 {
            k.show(&[i; crate::keylights::FRAME]).unwrap();
            k.idle().unwrap();
        }
        k.finish().unwrap();
        let log = port.0.lock().unwrap();
        assert_eq!(log.len(), 51);
        assert!(log.iter().all(|m| m[..4] == [LIVE, 0x0a, 0x7a, 0x01] && m.len() == LIVE_LEN));
        assert!(log[50][4..4 + SLOTS * 3].iter().all(|v| *v > 0), "an even light is left");
    }
}
