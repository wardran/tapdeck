//! Wooting keyboards: One, Two, 60HE and 80HE, in all their versions.
//!
//! Wooting publishes how this works in its own RGB SDK, wooting-rgb-sdk on GitHub.
//! What matters here:
//!
//! * A picture is 6 rows of 21 colours, two bytes each, whatever the keyboard's size.
//!   It's never stored, and it stays until the next one.
//! * Commands are 8-byte feature reports, and the keyboard answers each. 33 announces
//!   pictures. 32 gives the keyboard its own lighting back.
//! * Newer firmware numbers its reports. Some models take a picture in four pieces,
//!   which their HID descriptor tells.

use std::time::{Duration, Instant};

use hidapi::{HidApi, HidDevice};

use super::{
    hid::{output_reports, Wire},
    Board, Frame, KEYS, RESTING,
};

const VID: u16 = 0x31e3;
/// A One or Two that still has its first firmware, which speaks differently.
const OLD: [(u16, u16); 2] = [(0x03eb, 0xff01), (0x03eb, 0xff02)];
const PAGE: u16 = 0x1337;
const NUMBERED_PAGE: u16 = 0xff55;

const PICTURE: u8 = 11;
const RESET: u8 = 32;
const START: u8 = 33;

const WIDTH: usize = 21;
const CELLS: usize = 6 * WIDTH;

#[derive(Clone, Copy, Debug, PartialEq)]
enum Shape {
    Classic,
    Sixty,
    Eighty,
}

struct Model {
    name: &'static str,
    shape: Shape,
    columns: usize,
    /// Takes pictures in pieces, if its descriptor doesn't say.
    pieces: bool,
}

fn model(pid: u16) -> Option<Model> {
    // The last digit says which kind of gamepad it also pretends to be.
    if pid & 0xf > 2 {
        return None;
    }
    let (name, shape, columns, pieces) = match pid & 0xfff0 {
        0x1100 => ("Wooting One", Shape::Classic, 17, false),
        0x1200 => ("Wooting Two", Shape::Classic, 21, false),
        0x1210 => ("Wooting Two Lekker Edition", Shape::Classic, 21, false),
        0x1220 => ("Wooting Two HE", Shape::Classic, 21, false),
        0x1230 => ("Wooting Two HE", Shape::Classic, 21, true),
        0x1300 => ("Wooting 60HE", Shape::Sixty, 14, false),
        0x1310 => ("Wooting 60HE", Shape::Sixty, 14, true),
        0x1320 => ("Wooting 60HE+", Shape::Sixty, 14, true),
        0x1340 => ("Wooting 60HE v2", Shape::Sixty, 14, false),
        0x1400 => ("Wooting 80HE", Shape::Eighty, 17, false),
        0x1410 => ("Wooting 80HE+", Shape::Eighty, 17, false),
        _ => return None,
    };
    Some(Model { name, shape, columns, pieces })
}

/// Rows 1 to 5. The space bar has up to five lights. Backslash is next to Enter on ISO.
#[rustfmt::skip]
const PLACES: [[&str; 14]; 5] = [
    ["", "Digit1", "Digit2", "Digit3", "Digit4", "Digit5", "Digit6", "Digit7", "Digit8", "Digit9", "Digit0", "Minus", "Equal", "Backspace"],
    ["Tab", "KeyQ", "KeyW", "KeyE", "KeyR", "KeyT", "KeyY", "KeyU", "KeyI", "KeyO", "KeyP", "BracketLeft", "BracketRight", "Backslash"],
    ["CapsLock", "KeyA", "KeyS", "KeyD", "KeyF", "KeyG", "KeyH", "KeyJ", "KeyK", "KeyL", "Semicolon", "Quote", "Backslash", "Enter"],
    ["ShiftLeft", "", "KeyZ", "KeyX", "KeyC", "KeyV", "KeyB", "KeyN", "KeyM", "Comma", "Period", "Slash", "", "ShiftRight"],
    ["ControlLeft", "MetaLeft", "AltLeft", "", "Space", "Space", "Space", "Space", "Space", "", "AltRight", "", "", ""],
];

/// Which of `KEYS` each cell shows.
fn cells(shape: Shape) -> [usize; CELLS] {
    let mut out = [RESTING; CELLS];
    let key = |code: &str| KEYS.iter().position(|k| *k == code);
    for (row, codes) in PLACES.iter().enumerate() {
        for (column, code) in codes.iter().enumerate() {
            let column = if shape == Shape::Eighty && column == 13 { 14 } else { column };
            if let Some(k) = key(code) {
                out[(row + 1) * WIDTH + column] = k;
            }
        }
    }
    // Without F keys, Escape is where others have the key under it.
    out[if shape == Shape::Sixty { WIDTH } else { 0 }] = 0;
    out
}

/// How pictures travel.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Style {
    Whole,
    Pieces,
    Numbered,
}

pub struct Wooting<W: Wire> {
    wire: W,
    name: &'static str,
    style: Style,
    columns: usize,
    cells: [usize; CELLS],
    last: Option<Frame>,
}

impl<W: Wire> Wooting<W> {
    fn new(wire: W, model: Model, style: Style) -> Result<Self, String> {
        let Model { name, shape, columns, .. } = model;
        let mut k = Self { wire, name, style, columns, cells: cells(shape), last: None };
        k.command(START)?;
        Ok(k)
    }

    fn magic(&self) -> u8 {
        if self.style == Style::Numbered { 0xd1 } else { 0xd0 }
    }

    fn command(&mut self, command: u8) -> Result<(), String> {
        let number = (self.style == Style::Numbered) as u8;
        self.wire.set(&[number, self.magic(), 0xda, command, 0, 0, 0, 0])?;
        // The answer is 256 bytes, in one go or in pieces. Numbered ones come in one go.
        let until = Instant::now() + Duration::from_secs(1);
        let mut got = 0;
        while got < if number == 1 { 1 } else { 256 } {
            match self.wire.hear(until.saturating_duration_since(Instant::now()))?.len() {
                0 => return Err("no answer".into()),
                n => got += n,
            }
        }
        Ok(())
    }

    fn send(&mut self, frame: &Frame) -> Result<(), String> {
        let mut data = vec![self.magic(), 0xda, PICTURE];
        for (i, key) in self.cells.iter().enumerate() {
            let [r, g, b] = [0, 1, 2].map(|c| frame[key * 3 + c] as u16);
            let colour = if i % WIDTH < self.columns { (r & 0xf8) << 8 | (g & 0xfc) << 3 | b >> 3 } else { 0 };
            data.extend(colour.to_le_bytes());
        }
        let packet = |number: u8, bytes: &[u8], len: usize| {
            let mut p = vec![0; len + 1];
            p[0] = number;
            p[1..=bytes.len()].copy_from_slice(bytes);
            p
        };
        match self.style {
            Style::Whole => self.wire.send(&packet(0, &data, 256)),
            Style::Pieces => {
                data.resize(256, 0);
                data.chunks(64).try_for_each(|piece| self.wire.send(&packet(0, piece, 64)))
            }
            Style::Numbered => self.wire.send(&packet(5, &data, 2046)),
        }
    }
}

impl<W: Wire> Board for Wooting<W> {
    fn name(&self) -> String {
        self.name.into()
    }

    fn fragile(&self) -> bool {
        true
    }

    fn show(&mut self, frame: &Frame) -> Result<(), String> {
        self.send(frame).map_err(|e| format!("The {} stopped answering ({e}).", self.name))?;
        self.last = Some(*frame);
        Ok(())
    }

    /// Tells whether it's still plugged in.
    fn idle(&mut self) -> Result<(), String> {
        self.last.map_or(Ok(()), |f| self.show(&f))
    }

    fn finish(&mut self) -> Result<(), String> {
        self.command(RESET)
    }
}

/// None means there is no such keyboard.
pub fn find(api: &HidApi) -> Result<Option<Wooting<HidDevice>>, String> {
    let mut problem = None;
    for info in api.device_list() {
        if OLD.contains(&(info.vendor_id(), info.product_id())) {
            problem = Some("Your Wooting needs newer firmware. Update it in Wootility, then try again.".to_string());
        }
        let numbered = info.usage_page() == NUMBERED_PAGE;
        if info.vendor_id() != VID || !(numbered || info.usage_page() == PAGE) {
            continue;
        }
        let Some(model) = model(info.product_id()) else { continue };
        let busy = format!("Your {} is plugged in, but Tapdeck can't reach its lights. Unplug the keyboard for a moment.", model.name);
        let Ok(device) = info.open_device(api) else {
            problem = Some(busy);
            continue;
        };
        let style = if numbered { Style::Numbered } else { style(&device, model.pieces) };
        match Wooting::new(device, model, style) {
            Ok(k) => return Ok(Some(k)),
            Err(_) => problem = Some(busy),
        }
    }
    problem.map_or(Ok(None), Err)
}

fn style(device: &HidDevice, pieces: bool) -> Style {
    let mut buf = vec![0; hidapi::MAX_REPORT_DESCRIPTOR_SIZE];
    let n = device.get_report_descriptor(&mut buf).unwrap_or(0);
    let pieces = output_reports(&buf[..n]).get(&0).map_or(pieces, |r| r.len <= 65);
    if pieces { Style::Pieces } else { Style::Whole }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, Mutex};

    #[derive(Default)]
    struct State {
        commands: Vec<Vec<u8>>,
        sent: Vec<Vec<u8>>,
        waiting: usize,
    }
    #[derive(Clone)]
    struct Pretend {
        state: Arc<Mutex<State>>,
        style: Style,
    }
    impl Wire for Pretend {
        fn send(&mut self, bytes: &[u8]) -> Result<(), String> {
            let len = match self.style {
                Style::Whole => 257,
                Style::Pieces => 65,
                Style::Numbered => 2047,
            };
            assert_eq!((bytes.len(), bytes[0]), (len, if self.style == Style::Numbered { 5 } else { 0 }));
            self.state.lock().unwrap().sent.push(bytes.to_vec());
            Ok(())
        }
        fn set(&mut self, bytes: &[u8]) -> Result<(), String> {
            let mut s = self.state.lock().unwrap();
            s.commands.push(bytes.to_vec());
            s.waiting = if self.style == Style::Pieces { 4 } else { 1 };
            Ok(())
        }
        fn hear(&mut self, _: Duration) -> Result<Vec<u8>, String> {
            let mut s = self.state.lock().unwrap();
            if s.waiting == 0 {
                return Ok(vec![]);
            }
            s.waiting -= 1;
            Ok(vec![1; if self.style == Style::Whole { 256 } else { 64 }])
        }
    }

    fn lit(pid: u16, style: Style, code: &str) -> (Vec<usize>, Arc<Mutex<State>>) {
        let state = Arc::new(Mutex::new(State::default()));
        let mut k = Wooting::new(Pretend { state: state.clone(), style }, model(pid).unwrap(), style).unwrap();
        let mut frame = [0; crate::keylights::FRAME];
        let at = KEYS.iter().position(|k| *k == code).unwrap();
        frame[at * 3..at * 3 + 3].copy_from_slice(&[255, 0, 8]);
        k.show(&frame).unwrap();
        k.finish().unwrap();
        let picture: Vec<u8> = state.lock().unwrap().sent.iter().flat_map(|p| p[1..].to_vec()).collect();
        assert_eq!(picture[1..3], [0xda, 11]);
        let on = (0..CELLS).filter(|i| picture[3 + i * 2..5 + i * 2] == [0x01, 0xf8]).collect();
        (on, state)
    }

    #[test]
    fn keys_are_where_each_model_has_them() {
        for (pid, code, places) in [
            (0x1200, "Escape", vec![0]),
            (0x1100, "KeyQ", vec![2 * 21 + 1]),
            (0x1230, "Enter", vec![3 * 21 + 13]),
            (0x1301, "Escape", vec![21]),
            (0x1322, "KeyZ", vec![4 * 21 + 2]),
            (0x1340, "Space", (5 * 21 + 4..=5 * 21 + 8).collect()),
            (0x1400, "Escape", vec![0]),
            (0x1410, "Enter", vec![3 * 21 + 14]),
            (0x1400, "ShiftRight", vec![4 * 21 + 14]),
        ] {
            assert_eq!(lit(pid, Style::Whole, code).0, places, "{pid:#x} {code}");
        }
        assert!(model(0x1500).is_none() && model(0x1203).is_none());
    }

    #[test]
    fn every_style_says_hello_and_gives_the_lights_back() {
        for (style, first, sent) in [(Style::Whole, [0, 0xd0], 1), (Style::Pieces, [0, 0xd0], 4), (Style::Numbered, [1, 0xd1], 1)] {
            let (on, state) = lit(0x1310, style, "KeyG");
            assert_eq!(on, [3 * 21 + 5]);
            let s = state.lock().unwrap();
            let command = |c| vec![first[0], first[1], 0xda, c, 0, 0, 0, 0];
            assert_eq!(s.commands, [command(33), command(32)]);
            assert_eq!(s.sent.len(), sent);
            assert_eq!(s.waiting, 0, "answers are read to the end");
        }
    }
}
