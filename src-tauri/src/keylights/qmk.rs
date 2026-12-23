//! Keyboards with open firmware: any with Vial that lights each key, and Keychron's
//! own version of QMK.
//!
//! Both are open source, so this follows what the firmware does: `vialrgb.c` in
//! vial-kb/vial-qmk, and `keychron_rgb.c` and `via.c` in Keychron/qmk_firmware.
//! What matters here:
//!
//! * Every message is 32 bytes, and the keyboard answers each one.
//! * The keyboard tells which key each light is under, and what that key types.
//! * Colours and effects set here are forgotten when the power goes. Only the save
//!   commands store them (0x09 for both, and 0xA8 0x02 on a Keychron), and those are
//!   never sent.
//! * So the keyboard's own lighting is read first and put back afterwards. If it's
//!   switched off, there is no telling which effect it had. Then nothing is changed.
//! * A Keychron takes only hue and saturation for each key. All keys share one
//!   brightness, so resting keys are white.

use std::time::{Duration, Instant};

use hidapi::{DeviceInfo, HidApi, HidDevice};

use super::{hid::Wire, Board, Frame, RESTING, USB_CODE};

/// Where QMK listens.
const PAGE: u16 = 0xff60;
const USAGE: u16 = 0x61;
/// Every keyboard with Vial has this in its serial number.
const VIAL_SERIAL: &str = "vial:f64c2b3c";
/// Keychron and its other brand, Lemokey.
const KEYCHRON: [(u16, &str); 2] = [(0x3434, "Keychron"), (0x362d, "Lemokey")];

const LEN: usize = 32;
/// Lights in one message.
const BATCH: usize = 9;

const KEY: u8 = 0x04;
const SET: u8 = 0x07;
const GET: u8 = 0x08;

// Vial, after GET or SET.
const VERSION: u8 = 0x40;
const MODE: u8 = 0x41;
const EFFECTS: u8 = 0x42;
const LIGHTS: u8 = 0x42;
const COUNT: u8 = 0x43;
const PLACE: u8 = 0x44;
const LIVE: u8 = 1;

// Keychron.
const LAYER: u8 = 0xa3;
const RGB: u8 = 0xa8;
const K_VERSION: u8 = 0x01;
const K_COUNT: u8 = 0x05;
const K_ROW: u8 = 0x06;
const K_GET_STYLE: u8 = 0x07;
const K_SET_STYLE: u8 = 0x08;
const K_GET_LIGHTS: u8 = 0x09;
const K_SET_LIGHTS: u8 = 0x0a;
/// The effect, among the lighting settings.
const EFFECT: [u8; 2] = [3, 2];

type Message = [u8; LEN];

struct Line<W: Wire>(W);

impl<W: Wire> Line<W> {
    /// Sends a message and returns the answer, which starts like the question.
    fn ask(&mut self, start: &[u8]) -> Result<Message, String> {
        self.ask_padded(start, 0)
    }

    fn ask_padded(&mut self, start: &[u8], padding: u8) -> Result<Message, String> {
        let mut out = [padding; LEN + 1];
        out[0] = 0;
        out[1..=start.len()].copy_from_slice(start);
        for _ in 0..2 {
            self.0.send(&out)?;
            let until = Instant::now() + Duration::from_millis(400);
            while let Some(left) = until.checked_duration_since(Instant::now()) {
                let heard = self.0.hear(left.max(Duration::from_millis(1)))?;
                if heard.is_empty() {
                    break;
                }
                // Another app may be asking things too.
                if let Some(m) = heard.first_chunk::<LEN>().copied() {
                    if m[0] == 0xff && start[0] != 0xff {
                        return Err("not supported".into());
                    }
                    if m[..start.len().min(2)] == start[..start.len().min(2)] {
                        return Ok(m);
                    }
                }
            }
        }
        Err("no answer".into())
    }

    /// The same for Keychron's own commands, which say if they worked.
    fn rgb(&mut self, start: &[u8]) -> Result<Message, String> {
        let m = self.ask(&[&[RGB], start].concat())?;
        if m[2] == 0 { Ok(m) } else { Err("refused".into()) }
    }

    /// Which of `KEYS` a key types, or the resting light.
    fn key(&mut self, layer: u8, row: u8, column: u8) -> Result<usize, String> {
        let m = self.ask(&[KEY, layer, row, column])?;
        let code = match u16::from_be_bytes([m[4], m[5]]) {
            c @ 0x04..=0xff => c as u8,
            // Does something else while held.
            c @ 0x2000..=0x4fff => c as u8,
            _ => 0,
        };
        Ok(USB_CODE.iter().position(|c| *c == code && code != 0).unwrap_or(RESTING))
    }
}

/// QMK's colours: the hue goes round in 255 steps.
fn hsv(rgb: [u8; 3]) -> [u8; 3] {
    let [r, g, b] = rgb.map(|v| v as f32);
    let (top, low) = (r.max(g).max(b), r.min(g).min(b));
    if top == low {
        return [0, 0, top as u8];
    }
    let sixth = if top == r {
        (g - b) / (top - low)
    } else if top == g {
        2.0 + (b - r) / (top - low)
    } else {
        4.0 + (r - g) / (top - low)
    };
    let hue = (sixth / 6.0).rem_euclid(1.0) * 255.0;
    [hue.round() as u8, ((top - low) / top * 255.0).round() as u8, top as u8]
}

#[derive(Clone, Copy)]
enum Kind {
    /// With the brightest it allows.
    Vial(u8),
    Keychron,
}

pub struct Qmk<W: Wire> {
    line: Line<W>,
    name: String,
    kind: Kind,
    /// The messages that put its own lighting back.
    own: Vec<Vec<u8>>,
    /// Which of `KEYS` each light shows.
    keys: Vec<usize>,
    shown: Vec<Option<[u8; 3]>>,
}

fn off(name: &str) -> String {
    format!("Turn on the {name}'s own lights first, or pick another effect for it. Otherwise Tapdeck couldn't put them back.")
}

impl<W: Wire> Qmk<W> {
    pub fn vial(wire: W, name: String) -> Result<Self, String> {
        let mut line = Line(wire);
        let cannot = |_| format!("The {name} has Vial, but can't light keys one by one from the computer.");
        let info = line.ask(&[GET, VERSION]).map_err(cannot)?;
        let effects = line.ask(&[GET, EFFECTS, 0, 0]).map_err(cannot)?;
        if info[2..4] != [1, 0] || effects[2..4] != [LIVE, 0] {
            return Err(cannot(String::new()));
        }
        let mode = line.ask(&[GET, MODE])?;
        if mode[2..4] == [0, 0] {
            return Err(off(&name));
        }
        let count = line.ask(&[GET, COUNT])?;
        // The firmware can only describe the first 256.
        let count = u16::from_le_bytes([count[2], count[3]]).min(256);
        let mut keys = Vec::new();
        for i in 0..count {
            let [low, high] = i.to_le_bytes();
            let place = line.ask(&[GET, PLACE, low, high])?;
            let (row, column) = (place[5], place[6]);
            // Lights around the keys have no place.
            keys.push(if row == 0xff { RESTING } else { line.key(0, row, column)? });
        }
        let mut live = [SET, MODE, LIVE, 0, 0, 0, 0, 0];
        live[4..].copy_from_slice(&mode[4..8]);
        let own = vec![[&[SET, MODE], &mode[2..8]].concat()];
        Self::ready(line, name, Kind::Vial(info[4]), own, keys, &[&live])
    }

    pub fn keychron(wire: W, name: String) -> Result<Self, String> {
        let mut line = Line(wire);
        let cannot = |_| format!("The {name} doesn't let the computer light keys one by one. If it has coloured lights, update its firmware with Keychron Launcher, then try again.");
        let version = line.rgb(&[K_VERSION]).map_err(cannot)?;
        if version[3..5] != [1, 0] {
            return Err(cannot(String::new()));
        }
        let effect = line.ask(&[&[GET], &EFFECT[..]].concat())?[3];
        if effect == 0 {
            return Err(off(&name));
        }
        let count = line.rgb(&[K_COUNT])?[3] as usize;
        let style = line.rgb(&[K_GET_STYLE])?[3];
        // Windows and Mac have a layer each.
        let layer = line.ask(&[LAYER])?[1];

        // The row and column of each light.
        let mut places: Vec<Option<(u8, u8)>> = vec![None; count];
        for row in 0..32 {
            if places.iter().all(Option::is_some) {
                break;
            }
            // It fills in as many columns as it has. The padding means no light.
            let m = line.ask_padded(&[RGB, K_ROW, row], 0xff)?;
            if m[2] != 0 {
                // It lets one row too many through before it refuses, with junk in it.
                places.iter_mut().filter(|p| p.is_some_and(|(r, _)| r + 1 == row)).for_each(|p| *p = None);
                break;
            }
            for column in 0..24 {
                if let Some(p @ None) = places.get_mut(m[3 + column as usize] as usize) {
                    *p = Some((row, column));
                }
            }
        }
        let mut keys = Vec::new();
        for place in places {
            keys.push(match place {
                Some((row, column)) => line.key(layer, row, column)?,
                None => RESTING,
            });
        }

        let mut own = Vec::new();
        for first in (0..count).step_by(BATCH) {
            let n = BATCH.min(count - first);
            let m = line.rgb(&[K_GET_LIGHTS, first as u8, n as u8])?;
            own.push([&[RGB, K_SET_LIGHTS, first as u8, n as u8], &m[3..3 + n * 3]].concat());
        }
        own.push(vec![RGB, K_SET_STYLE, style]);
        let set_effect = |n: u8| [&[SET], &EFFECT[..], &[n]].concat();
        own.push(set_effect(effect));

        // Its number depends on the model. Too high a number gives the last effect,
        // which mixes others. The one before it shows a colour for each key.
        line.ask(&set_effect(255))?;
        let last = line.ask(&[&[GET], &EFFECT[..]].concat())?[3];
        let live = set_effect(last.saturating_sub(1).max(1));
        Self::ready(line, name, Kind::Keychron, own, keys, &[&[RGB, K_SET_STYLE, 0], &live])
    }

    fn ready(line: Line<W>, name: String, kind: Kind, own: Vec<Vec<u8>>, keys: Vec<usize>, start: &[&[u8]]) -> Result<Self, String> {
        let mut k = Self { line, name, kind, own, shown: vec![None; keys.len()], keys };
        for m in start {
            if let Err(e) = k.line.ask(m) {
                let _ = k.finish();
                return Err(e);
            }
        }
        Ok(k)
    }

    fn send(&mut self, frame: &Frame) -> Result<(), String> {
        let lights: Vec<[u8; 3]> = self
            .keys
            .iter()
            .map(|k| {
                let [h, s, v] = hsv([0, 1, 2].map(|c| frame[k * 3 + c]));
                match self.kind {
                    Kind::Vial(top) => [h, s, (v as u16 * top as u16 / 255) as u8],
                    Kind::Keychron => [h, s, 255],
                }
            })
            .collect();
        for (n, batch) in lights.chunks(BATCH).enumerate() {
            let first = n * BATCH;
            let shown = &mut self.shown[first..first + batch.len()];
            // The keyboard remembers the rest.
            if shown.iter().zip(batch).all(|(a, b)| *a == Some(*b)) {
                continue;
            }
            let [low, high] = (first as u16).to_le_bytes();
            let count = batch.len() as u8;
            let head = match self.kind {
                Kind::Vial(_) => vec![SET, LIGHTS, low, high, count],
                Kind::Keychron => vec![RGB, K_SET_LIGHTS, low, count],
            };
            self.line.ask(&[head, batch.concat()].concat())?;
            for (a, b) in shown.iter_mut().zip(batch) {
                *a = Some(*b);
            }
        }
        Ok(())
    }

    /// If it still listens, it mustn't be left as it is: next time, this
    /// picture would pass for its own lighting.
    fn lost(&mut self, e: String) -> String {
        let _ = self.finish();
        format!("The {} stopped answering ({e}).", self.name)
    }
}

impl<W: Wire> Board for Qmk<W> {
    fn name(&self) -> String {
        self.name.clone()
    }

    fn fragile(&self) -> bool {
        true
    }

    fn show(&mut self, frame: &Frame) -> Result<(), String> {
        self.send(frame).map_err(|e| self.lost(e))
    }

    /// Asks something harmless, to know whether it's still plugged in.
    fn idle(&mut self) -> Result<(), String> {
        let question: &[u8] = match self.kind {
            Kind::Vial(_) => &[GET, VERSION],
            Kind::Keychron => &[RGB, K_VERSION],
        };
        self.line.ask(question).map(|_| ()).map_err(|e| self.lost(e))
    }

    fn finish(&mut self) -> Result<(), String> {
        for m in &self.own {
            self.line.ask(m)?;
        }
        Ok(())
    }
}

type Start = fn(HidDevice, String) -> Result<Qmk<HidDevice>, String>;

/// `ours` gives the brand to put in front of a name without it.
fn find(api: &HidApi, ours: impl Fn(&DeviceInfo) -> Option<&'static str>, start: Start) -> Result<Option<Qmk<HidDevice>>, String> {
    let mut problem = None;
    for info in api.device_list().filter(|i| i.usage_page() == PAGE && i.usage() == USAGE) {
        let Some(brand) = ours(info) else { continue };
        let name = info.product_string().map(str::trim).filter(|n| !n.is_empty()).unwrap_or("keyboard");
        let name = if name.to_lowercase().contains(&brand.to_lowercase()) { name.into() } else { format!("{brand} {name}").trim().to_string() };
        let found = match info.open_device(api) {
            Ok(device) => start(device, name),
            Err(_) => Err(format!("Tapdeck can't reach the {name}'s lights. Unplug the keyboard for a moment.")),
        };
        match found {
            Ok(k) => return Ok(Some(k)),
            Err(e) => problem = problem.or(Some(e)),
        }
    }
    problem.map_or(Ok(None), Err)
}

/// None means there is no such keyboard.
pub fn vial(api: &HidApi) -> Result<Option<Qmk<HidDevice>>, String> {
    find(api, |i| has_vial(i).then_some(""), Qmk::vial)
}

/// The same. A Keychron with Vial on it counts as Vial.
pub fn keychron(api: &HidApi) -> Result<Option<Qmk<HidDevice>>, String> {
    let brand = |i: &DeviceInfo| KEYCHRON.iter().find(|(id, _)| *id == i.vendor_id()).map(|(_, name)| *name);
    find(api, |i| brand(i).filter(|_| !has_vial(i)), Qmk::keychron)
}

fn has_vial(i: &DeviceInfo) -> bool {
    i.serial_number().is_some_and(|s| s.contains(VIAL_SERIAL))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::keylights::{FRAME, KEYS};
    use std::{
        collections::VecDeque,
        sync::{Arc, Mutex},
    };

    const ROWS: usize = 2;
    const COLUMNS: usize = 6;
    /// Q, A, Space held for a layer, Fn, and a light around the keys.
    const TYPES: [(u8, u8, u16); 4] = [(0, 0, 20), (0, 3, 4), (1, 2, 0x4000 | 44), (1, 5, 0x5221)];
    const COUNT_ALL: usize = 11;

    /// Does what the firmware does with each message, and panics at those that store.
    struct State {
        vial: bool,
        mode: u8,
        style: u8,
        lights: Vec<[u8; 3]>,
        answers: VecDeque<Vec<u8>>,
        sent: Vec<Message>,
        deaf: bool,
    }
    #[derive(Clone)]
    struct Pretend(Arc<Mutex<State>>);

    fn pretend(vial: bool, mode: u8) -> Pretend {
        let lights = (0..COUNT_ALL as u8).map(|i| [i, 200, 100]).collect();
        Pretend(Arc::new(Mutex::new(State { vial, mode, style: 1, lights, answers: VecDeque::new(), sent: vec![], deaf: false })))
    }

    impl Wire for Pretend {
        fn set(&mut self, _: &[u8]) -> Result<(), String> {
            panic!("QMK has no feature reports")
        }
        fn send(&mut self, bytes: &[u8]) -> Result<(), String> {
            assert_eq!((bytes.len(), bytes[0]), (33, 0));
            let mut m: Message = bytes[1..].try_into().unwrap();
            let s = &mut *self.0.lock().unwrap();
            s.sent.push(m);
            if s.deaf {
                return Ok(());
            }
            let last = 24;
            let light = |row: u8, column: u8| TYPES.iter().position(|t| (t.0, t.1) == (row, column));
            match (s.vial, m[0], m[1]) {
                (_, 0x04, layer) => {
                    assert_eq!(layer, if s.vial { 0 } else { 2 });
                    let code = light(m[2], m[3]).map_or_else(|| panic!("no such key"), |i| TYPES[i].2);
                    m[4..6].copy_from_slice(&code.to_be_bytes());
                }
                (true, 0x08, 0x40) => m[2..5].copy_from_slice(&[1, 0, 120]),
                (true, 0x08, 0x41) => m[2..8].copy_from_slice(&[s.mode, 0, 11, 22, 33, 44]),
                (true, 0x08, 0x42) => m[2..].fill_with({
                    let mut i = 0;
                    move || {
                        i += 1;
                        [1, 0, 2, 0].get(i - 1).copied().unwrap_or(0xff)
                    }
                }),
                (true, 0x08, 0x43) => m[2..4].copy_from_slice(&[COUNT_ALL as u8, 0]),
                (true, 0x08, 0x44) => {
                    let t = TYPES.get(m[2] as usize).map_or((0xff, 0xff), |t| (t.0, t.1));
                    m[5..7].copy_from_slice(&[t.0, t.1]);
                }
                (true, 0x07, 0x41) => {
                    assert_eq!(m[4..8], [11, 22, 33, 44]);
                    s.mode = m[2];
                }
                (true, 0x07, 0x42) => {
                    for i in 0..m[4] as usize {
                        s.lights[m[2] as usize + i] = m[5 + i * 3..8 + i * 3].try_into().unwrap();
                    }
                }
                (false, 0xa3, _) => m[1] = 2,
                (false, 0x08, 3) => {
                    assert_eq!(m[2], 2);
                    m[3] = s.mode;
                }
                (false, 0x07, 3) => {
                    assert_eq!(m[2], 2);
                    s.mode = m[3].min(last);
                }
                (false, 0xa8, command) => {
                    let ok = match command {
                        1 => {
                            m[3..5].copy_from_slice(&[1, 0]);
                            true
                        }
                        5 => {
                            m[3] = COUNT_ALL as u8;
                            true
                        }
                        6 if m[2] as usize <= ROWS => {
                            let row = m[2];
                            assert_eq!(m[3..6], [0xff; 3]);
                            for c in 0..COLUMNS {
                                // The row past the end holds junk.
                                m[3 + c] = if row as usize == ROWS { 10 } else { light(row, c as u8).map_or(0xff, |i| i as u8) };
                            }
                            true
                        }
                        7 => {
                            m[3] = s.style;
                            true
                        }
                        8 => {
                            s.style = m[2];
                            true
                        }
                        9 => {
                            let first = m[2] as usize;
                            for i in 0..m[3] as usize {
                                m[3 + i * 3..6 + i * 3].copy_from_slice(&s.lights[first + i]);
                            }
                            true
                        }
                        10 => {
                            for i in 0..m[3] as usize {
                                s.lights[m[2] as usize + i] = m[4 + i * 3..7 + i * 3].try_into().unwrap();
                            }
                            true
                        }
                        6 => false,
                        other => panic!("sent {other:#x}"),
                    };
                    m[2] = !ok as u8;
                }
                (_, a, b) => panic!("sent {a:#x} {b:#x}"),
            }
            // Something another app asked for comes first.
            s.answers.extend([vec![0x02; 32], m.to_vec()]);
            Ok(())
        }
        fn hear(&mut self, _: Duration) -> Result<Vec<u8>, String> {
            Ok(self.0.lock().unwrap().answers.pop_front().unwrap_or_default())
        }
    }

    fn frame(code: &str, rgb: [u8; 3]) -> Frame {
        let mut f = [60; FRAME];
        let at = KEYS.iter().position(|k| *k == code).unwrap();
        f[at * 3..at * 3 + 3].copy_from_slice(&rgb);
        f
    }

    #[test]
    fn vial_lights_keys_and_gets_its_own_lights_back() {
        let port = pretend(true, 7);
        let mut k = Qmk::vial(port.clone(), "Test".into()).unwrap();
        assert_eq!(port.0.lock().unwrap().mode, LIVE);
        k.show(&frame("Space", [0, 255, 0])).unwrap();
        {
            let s = port.0.lock().unwrap();
            assert_eq!(s.lights[2], [85, 255, 120], "no brighter than it allows");
            assert!([0, 1, 3, 4, 10].iter().all(|i| s.lights[*i] == [0, 0, 28]));
        }
        k.finish().unwrap();
        assert_eq!(port.0.lock().unwrap().mode, 7);
    }

    #[test]
    fn keychron_lights_keys_and_gets_its_own_lights_back() {
        let port = pretend(false, 5);
        let mut k = Qmk::keychron(port.clone(), "Test".into()).unwrap();
        {
            let s = port.0.lock().unwrap();
            assert_eq!((s.mode, s.style), (23, 0));
        }
        k.show(&frame("KeyA", [0, 0, 255])).unwrap();
        {
            let s = port.0.lock().unwrap();
            assert_eq!(s.lights[1], [170, 255, 255]);
            assert!([0, 2, 3, 4, 10].iter().all(|i| s.lights[*i] == [0, 0, 255]));
        }
        k.finish().unwrap();
        let s = port.0.lock().unwrap();
        assert_eq!((s.mode, s.style), (5, 1));
        assert!(s.lights.iter().enumerate().all(|(i, l)| *l == [i as u8, 200, 100]));
    }

    #[test]
    fn only_what_changed_is_sent() {
        let port = pretend(true, 7);
        let mut k = Qmk::vial(port.clone(), "Test".into()).unwrap();
        let sent = || port.0.lock().unwrap().sent.len();
        k.show(&frame("KeyQ", [255, 0, 0])).unwrap();
        let before = sent();
        k.show(&frame("KeyQ", [0, 0, 255])).unwrap();
        assert_eq!(sent() - before, 1);
        k.show(&frame("KeyQ", [0, 0, 255])).unwrap();
        assert_eq!(sent() - before, 1);
    }

    #[test]
    fn a_keyboard_with_its_lights_off_is_left_alone() {
        for vial in [true, false] {
            let port = pretend(vial, 0);
            let start = if vial { Qmk::vial } else { Qmk::keychron };
            assert!(start(port.clone(), "Test".into()).err().unwrap().contains("Turn on"));
            assert!(port.0.lock().unwrap().sent.iter().all(|m| m[0] == 0x08 || m[..2] == [0xa8, 1]));
        }
    }

    #[test]
    fn silence_is_an_error() {
        let port = pretend(true, 7);
        let mut k = Qmk::vial(port.clone(), "Test".into()).unwrap();
        k.idle().unwrap();
        port.0.lock().unwrap().deaf = true;
        assert!(k.idle().is_err());
        assert!(k.show(&frame("KeyQ", [1, 2, 3])).is_err());
    }
}
