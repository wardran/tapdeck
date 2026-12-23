//! The Mchose Ace 68 Air-II, USB 41e4:2120, with its cable.
//!
//! Mchose doesn't publish how it works. Owners worked it out: the messages are
//! described by OpenMouse, and the live picture and the lights' places by the
//! projects mchose_ace68 and mchose-ace68air2-signalrgb, all on GitHub. An owner
//! of this very model tried it: the colours were right and it was smooth. What
//! matters here:
//!
//! * Every message is 64 bytes: a flag, a command, 0, a checksum, how many bytes
//!   follow, where they go (two bytes), 0, and up to 56 bytes.
//! * Command 0xDD is a live picture, which the keyboard doesn't save. It takes one
//!   colour for each of 128 lights. 0x0B looks the same but is stored, so it's
//!   never sent.
//! * The picture is gone moments after the last message, so it has to be repeated.
//!   The keyboard was dark then. What brings its own lights back isn't known yet.
//!
//! Other Mchose keyboards number their lights in another way, or talk differently
//! altogether, so only this model is ever sent anything.

use std::time::{Duration, Instant};

use hidapi::{HidApi, HidDevice};

use super::{Board, Frame, KEYS, RESTING};

const VID: u16 = 0x41e4;
const PID: u16 = 0x2120;
/// The part of the keyboard that takes messages.
const PAGE: u16 = 0x0001;
const USAGE: u16 = 0x0000;

const REQUEST: u8 = 0x55;
const ANSWER: u8 = 0xaa;
const FIRMWARE: u8 = 0x03;
const LIVE: u8 = 0xdd;
const LEN: usize = 64;
const DATA: usize = 56;

const LIGHTS: usize = 128;
/// Where the seven parts of a picture start. The last one overlaps the one before.
const PARTS: [usize; 7] = [0, 56, 112, 168, 224, 280, 328];
const NO_LIGHT: u8 = 255;

/// The light under each of `KEYS`. There is no menu key.
#[rustfmt::skip]
const LIGHT: [u8; KEYS.len()] = [
    50, 30, 51, 41, 31, 52, 72, 32, 53, 73, 33, 3, 54, 44,
    70, 0, 71, 1, 21, 42, 2, 63, 43, 13, 23, 64, 74, 14,
    60, 10, 61, 11, 62, 12, 22, 46, 26, 47, 67, 77, 48,
    40, 20, 25, 15, 5, 35, 66, 56, 16, 6, 57, 27,
    45, 75, 55, 76, 36, 7, NO_LIGHT, 37,
];

type Message = [u8; LEN];

/// Sending and hearing messages. Tests swap in a pretend keyboard.
pub trait Wire: Send {
    fn send(&mut self, message: &Message) -> Result<(), String>;
    /// The next message from the keyboard, if one comes in time.
    fn hear(&mut self, wait: Duration) -> Result<Option<Message>, String>;
}

impl Wire for HidDevice {
    fn send(&mut self, message: &Message) -> Result<(), String> {
        // These messages have no report number, which is written as 0.
        let mut out = [0; LEN + 1];
        out[1..].copy_from_slice(message);
        self.write(&out).map(|_| ()).map_err(|e| e.to_string())
    }

    fn hear(&mut self, wait: Duration) -> Result<Option<Message>, String> {
        let mut message = [0; LEN];
        let n = self.read_timeout(&mut message, wait.as_millis() as i32).map_err(|e| e.to_string())?;
        Ok((n > 0).then_some(message))
    }
}

fn checksum(message: &Message) -> u8 {
    message[4..].iter().fold(0, |a, b| a.wrapping_add(*b))
}

fn message(command: u8, at: usize, size: usize, data: &[u8]) -> Message {
    let mut m = [0; LEN];
    m[0] = REQUEST;
    m[1] = command;
    m[4] = size as u8;
    m[5..7].copy_from_slice(&(at as u16).to_le_bytes());
    m[8..8 + data.len()].copy_from_slice(data);
    m[3] = checksum(&m);
    m
}

pub struct Mchose<W: Wire> {
    wire: W,
    last: Option<Frame>,
}

impl<W: Wire> Mchose<W> {
    /// Asks for the firmware version, which is harmless. No lights are sent to a
    /// keyboard that doesn't answer the way this model does.
    pub fn new(mut wire: W) -> Result<Self, String> {
        for _ in 0..3 {
            wire.send(&message(FIRMWARE, 0, DATA, &[]))?;
            let until = Instant::now() + Duration::from_millis(500);
            while let Some(left) = until.checked_duration_since(Instant::now()) {
                match wire.hear(left.max(Duration::from_millis(1)))? {
                    Some(m) if m[..2] == [ANSWER, FIRMWARE] && m[3] == checksum(&m) => return Ok(Self { wire, last: None }),
                    // Something else it had to say.
                    Some(_) => {}
                    None => break,
                }
            }
        }
        Err("no answer".into())
    }
}

fn picture(frame: &Frame) -> [u8; LIGHTS * 3] {
    let mut out = [0; LIGHTS * 3];
    // Arrows and whatever else it has.
    for light in out.chunks_exact_mut(3) {
        light.copy_from_slice(&frame[RESTING * 3..RESTING * 3 + 3]);
    }
    for (rgb, &light) in frame.chunks_exact(3).zip(&LIGHT) {
        if light != NO_LIGHT {
            out[light as usize * 3..light as usize * 3 + 3].copy_from_slice(rgb);
        }
    }
    out
}

impl<W: Wire> Board for Mchose<W> {
    fn name(&self) -> String {
        "Mchose Ace 68 Air-II".into()
    }

    /// Others found that it lets go of the picture after about half a second.
    fn quiet(&self) -> Duration {
        Duration::from_millis(200)
    }

    fn fragile(&self) -> bool {
        true
    }

    fn show(&mut self, frame: &Frame) -> Result<(), String> {
        let picture = picture(frame);
        for at in PARTS {
            self.wire
                .send(&message(LIVE, at, DATA, &picture[at..at + DATA]))
                .map_err(|e| format!("The Mchose keyboard stopped answering ({e})."))?;
        }
        self.last = Some(*frame);
        Ok(())
    }

    fn idle(&mut self) -> Result<(), String> {
        self.last.map_or(Ok(()), |f| self.show(&f))
    }

    /// Nothing was changed, so there is nothing to put back.
    fn finish(&mut self) -> Result<(), String> {
        Ok(())
    }
}

/// None means there is no such keyboard.
pub fn find(api: &HidApi) -> Result<Option<Mchose<HidDevice>>, String> {
    let ours = |i: &&hidapi::DeviceInfo| i.vendor_id() == VID && i.product_id() == PID;
    if !api.device_list().any(|i| ours(&i)) {
        return Ok(None);
    }
    const BUSY: &str = "Your Mchose keyboard is plugged in, but Tapdeck can't reach its lights. Close M HUB and any other lighting app, or unplug the keyboard for a moment.";
    let part = api.device_list().filter(ours).find(|i| i.usage_page() == PAGE && i.usage() == USAGE).ok_or(BUSY)?;
    let device = part.open_device(api).map_err(|_| BUSY)?;
    Mchose::new(device).map(Some).map_err(|_| BUSY.into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        collections::{HashSet, VecDeque},
        sync::{Arc, Mutex},
    };

    #[derive(Default)]
    struct State {
        commands: Vec<u8>,
        lights: Vec<u8>,
        answers: VecDeque<Message>,
        heard: Option<Instant>,
        longest: Duration,
    }
    /// Checks every message, and notes how long it was left without one.
    #[derive(Clone)]
    struct Pretend {
        state: Arc<Mutex<State>>,
        speaks: bool,
    }
    impl Wire for Pretend {
        fn send(&mut self, m: &Message) -> Result<(), String> {
            let mut s = self.state.lock().unwrap();
            assert_eq!((m[0], m[2], m[4], m[7]), (0x55, 0, 56, 0));
            assert_eq!(m[3], m[4..].iter().map(|b| *b as u32).sum::<u32>() as u8);
            s.commands.push(m[1]);
            match m[1] {
                FIRMWARE if self.speaks => {
                    // What the real one said, after something nobody asked for.
                    let mut a = [0; LEN];
                    a[..5].copy_from_slice(&[0xaa, 3, 0, 0, 31]);
                    a[8..30].copy_from_slice(b"\x17\x01Aug 27 2025,11:25:27");
                    a[3] = checksum(&a);
                    s.answers.extend([[7; LEN], a]);
                }
                FIRMWARE => s.answers.push_back([0; LEN]),
                LIVE => {
                    let at = u16::from_le_bytes([m[5], m[6]]) as usize;
                    s.lights.resize(LIGHTS * 3, 0);
                    s.lights[at..at + DATA].copy_from_slice(&m[8..]);
                    if let Some(t) = s.heard.replace(Instant::now()) {
                        s.longest = s.longest.max(t.elapsed());
                    }
                }
                other => panic!("sent {other:#x}"),
            }
            Ok(())
        }
        fn hear(&mut self, _: Duration) -> Result<Option<Message>, String> {
            Ok(self.state.lock().unwrap().answers.pop_front())
        }
    }
    fn pretend(speaks: bool) -> Pretend {
        Pretend { state: Default::default(), speaks }
    }

    #[test]
    fn each_key_has_its_own_light() {
        let used: Vec<_> = LIGHT.iter().filter(|l| **l != NO_LIGHT).collect();
        assert_eq!(used.len(), KEYS.len() - 1);
        assert_eq!(used.iter().collect::<HashSet<_>>().len(), used.len());
        // The ones an owner of this model pressed one by one.
        for (key, light) in [
            ("KeyQ", 0), ("KeyE", 1), ("KeyY", 2), ("Minus", 3), ("KeyV", 5), ("Period", 6), ("Fn", 7), ("KeyD", 11),
            ("KeyG", 12), ("KeyO", 13), ("Backslash", 14), ("KeyC", 15), ("Comma", 16), ("KeyZ", 20),
        ] {
            assert_eq!(LIGHT[KEYS.iter().position(|k| *k == key).unwrap()], light, "{key}");
        }
    }

    #[test]
    fn a_picture_reaches_every_light() {
        let port = pretend(true);
        let mut k = Mchose::new(port.clone()).unwrap();
        let mut frame = [9; crate::keylights::FRAME];
        let q = KEYS.iter().position(|k| *k == "Quote").unwrap();
        frame[q * 3..q * 3 + 3].copy_from_slice(&[1, 2, 3]);
        k.show(&frame).unwrap();
        let s = port.state.lock().unwrap();
        assert_eq!(s.lights[77 * 3..77 * 3 + 3], [1, 2, 3], "red first");
        assert_eq!(s.lights.iter().filter(|b| **b == 9).count(), (LIGHTS - 1) * 3, "arrows and the rest are resting");
        assert_eq!(s.commands.iter().filter(|c| **c == LIVE).count(), 7);
    }

    #[test]
    fn no_lights_for_a_keyboard_that_answers_in_another_way() {
        let port = pretend(false);
        assert!(Mchose::new(port.clone()).is_err());
        assert!(port.state.lock().unwrap().commands.iter().all(|c| *c == FIRMWARE));
    }

    #[test]
    fn it_is_kept_awake_while_nothing_changes() {
        let port = pretend(true);
        let l = crate::keylights::KeyLights::default();
        let p = port.clone();
        l.start(move || Ok(Box::new(Mchose::new(p.clone())?)));
        l.frame(&[5; crate::keylights::FRAME]).unwrap();
        std::thread::sleep(Duration::from_millis(1500));
        l.stop();
        let s = port.state.lock().unwrap();
        assert!(s.longest < Duration::from_millis(400), "{:?}", s.longest);
        assert!((5 * 7..12 * 7).contains(&s.commands.len()), "{}", s.commands.len());
    }
}
