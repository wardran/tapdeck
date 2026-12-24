//! Any keyboard OpenRGB supports, through the server in the OpenRGB app.
//! Written from the protocol description that ships with OpenRGB.
//!
//! Some keyboards there have no live mode: they save every change, in storage
//! that wears out. Those are never sent anything.

use std::{
    io::{ErrorKind, Read, Write},
    net::{SocketAddr, TcpStream},
    time::{Duration, Instant},
};

use super::{Board, Frame, KEYS, RESTING};

pub const ADDRESS: &str = "127.0.0.1:6742";

const CONTROLLER_COUNT: u32 = 0;
const CONTROLLER_DATA: u32 = 1;
const PROTOCOL_VERSION: u32 = 40;
const CLIENT_NAME: u32 = 50;
const DEVICES_CHANGED: u32 = 100;
const UPDATE_LEDS: u32 = 1050;
const CUSTOM_MODE: u32 = 1100;

/// OpenRGB speaks every version up to its own. Three has all this needs.
const VERSION: u32 = 3;
/// The kinds of device that have keys.
const KEYBOARD: i32 = 5;
const LAPTOP: i32 = 19;
const TOO_BIG: usize = 8 << 20;

/// OpenRGB's mark for a mode that writes every change to the keyboard's storage.
const SAVES_ITSELF: i32 = 1 << 9;
/// How a mode is coloured: each light its own, or a few colours for all.
const PER_LIGHT: i32 = 1;
const PER_MODE: i32 = 2;
/// How long OpenRGB's word that the keyboard is in its live mode is good for.
const RECENT: Duration = Duration::from_millis(100);
/// Keyboards whose Direct mode saves too, though OpenRGB doesn't mark it. Found by reading
/// its code, 0.9 to the end of 2026. How the name starts, and how it ends.
const SAVES_ANYWAY: [(&str, &str); 5] = [
    // With every change.
    ("Skyloong GK104 Pro", ""),
    // When Direct is switched on.
    ("Mountain Everest 60", ""),
    ("Lenovo Legion 7", "Gen 7"),
    ("Lenovo Legion 7", "Gen 8"),
    ("Lenovo Legion 7", "Gen 9"),
];
/// How the message about keyboards without a live mode starts.
pub const NOT_LIVE: &str = "OpenRGB can't light this keyboard live";

struct Keyboard {
    id: u32,
    name: String,
    /// For each light, which of `KEYS` it shows.
    leds: Vec<usize>,
    /// It can show lights without saving them.
    live: bool,
    /// That's also the mode it is in now.
    showing: bool,
}

pub struct OpenRgb {
    stream: TcpStream,
    version: u32,
    keyboards: Vec<Keyboard>,
    /// When it last said they were all in their live mode.
    looked: Option<Instant>,
    /// Answers about that still to come.
    waiting: usize,
    /// Someone picked another mode in OpenRGB.
    overruled: bool,
    /// The device list changed, so the ids may belong to something else now.
    stale: bool,
}

impl OpenRgb {
    pub fn connect(address: &str) -> Result<Self, String> {
        let address: SocketAddr = address.parse().map_err(|_| "bad address")?;
        let stream = TcpStream::connect_timeout(&address, Duration::from_millis(400)).map_err(|_| {
            "OpenRGB isn't answering. Open it, then start the server on its SDK Server tab.".to_string()
        })?;
        let wait = Some(Duration::from_secs(3));
        let _ = stream.set_nodelay(true);
        stream.set_read_timeout(wait).and_then(|_| stream.set_write_timeout(wait)).map_err(|e| e.to_string())?;
        let mut me = Self { stream, version: VERSION, keyboards: Vec::new(), looked: None, waiting: 0, overruled: false, stale: false };

        me.send(0, CLIENT_NAME, b"Tapdeck\0")?;
        me.send(0, PROTOCOL_VERSION, &VERSION.to_le_bytes())?;
        let theirs = u32_of(&me.reply(PROTOCOL_VERSION).map_err(|_| "This OpenRGB is too old. Update it and try again.")?)?;
        me.version = theirs.min(VERSION);
        me.send(0, CONTROLLER_COUNT, &[])?;
        let count = u32_of(&me.reply(CONTROLLER_COUNT)?)?;
        let mut refused = None;
        for id in 0..count.min(256) {
            match me.device(id)? {
                Some(k) if k.live => me.keyboards.push(k),
                Some(k) => refused = Some(k.name),
                None => {}
            }
        }
        if me.keyboards.is_empty() {
            if let Some(name) = refused {
                return Err(format!("{NOT_LIVE}: {name}. It would save every change, which wears it out, so Tapdeck leaves it alone."));
            }
            return Err("OpenRGB is running, but it doesn't list a keyboard with a light under each key.".into());
        }
        for id in me.keyboards.iter().map(|k| k.id).collect::<Vec<_>>() {
            // OpenRGB takes "Direct" for this if there is one, and `live` makes sure of that.
            me.send(id, CUSTOM_MODE, &[])?;
        }
        Ok(me)
    }

    /// What OpenRGB says about a device. None if it isn't a keyboard with lights to use.
    fn device(&mut self, id: u32) -> Result<Option<Keyboard>, String> {
        self.send(id, CONTROLLER_DATA, &self.version.to_le_bytes())?;
        let data = self.reply(CONTROLLER_DATA)?;
        parse(id, &data, self.version).ok_or("OpenRGB sent something Tapdeck could not read.".into())
    }

    /// Someone can pick another mode in OpenRGB at any time, also one that saves. So
    /// each picture goes with a question about the mode, and an answer from just now is
    /// needed before the next. Failing means nothing more is sent.
    fn ask_mode(&mut self) -> Result<(), String> {
        // One at a time: an older OpenRGB answers slower than pictures go.
        if self.waiting == 0 {
            for id in self.keyboards.iter().map(|k| k.id).collect::<Vec<_>>() {
                self.send(id, CONTROLLER_DATA, &self.version.to_le_bytes())?;
                self.waiting += 1;
            }
        }
        Ok(())
    }

    /// Asks, and waits for the answer.
    fn check_mode(&mut self) -> Result<(), String> {
        self.ask_mode()?;
        while self.waiting > 0 {
            self.hear()?;
        }
        Ok(())
    }

    /// Takes in the next message, which must be there or on its way.
    fn hear(&mut self) -> Result<(), String> {
        const CHANGED: &str = "The list of devices in OpenRGB changed.";
        let (id, data) = self.packet()?;
        match id {
            DEVICES_CHANGED => self.stale = true,
            CONTROLLER_DATA => {
                let now = parse(0, &data, self.version).flatten().filter(|n| self.keyboards.iter().any(|k| k.name == n.name));
                let Some(now) = now else { return Err(CHANGED.into()) };
                if !now.showing {
                    self.overruled = true;
                    return Err("Another light mode was picked in OpenRGB.".into());
                }
                self.waiting = self.waiting.saturating_sub(1);
                if self.waiting == 0 {
                    self.looked = Some(Instant::now());
                }
            }
            _ => {}
        }
        if self.stale { Err(CHANGED.into()) } else { Ok(()) }
    }

    fn send(&mut self, device: u32, id: u32, data: &[u8]) -> Result<(), String> {
        let mut out = Vec::with_capacity(16 + data.len());
        out.extend(b"ORGB");
        for v in [device, id, data.len() as u32] {
            out.extend(v.to_le_bytes());
        }
        out.extend(data);
        self.stream.write_all(&out).map_err(|_| "OpenRGB closed the connection.".to_string())
    }

    fn packet(&mut self) -> Result<(u32, Vec<u8>), String> {
        let lost = |_| "OpenRGB stopped answering.".to_string();
        let mut head = [0; 16];
        self.stream.read_exact(&mut head).map_err(lost)?;
        let size = u32_of(&head[12..])? as usize;
        if &head[..4] != b"ORGB" || size > TOO_BIG {
            return Err("Something other than OpenRGB is answering on its port.".into());
        }
        let mut data = vec![0; size];
        self.stream.read_exact(&mut data).map_err(lost)?;
        Ok((u32_of(&head[8..12])?, data))
    }

    /// The answer to a request. Other news the server sends in between is skipped.
    fn reply(&mut self, id: u32) -> Result<Vec<u8>, String> {
        for _ in 0..50 {
            let (got, data) = self.packet()?;
            if got == id {
                return Ok(data);
            }
            self.stale |= got == DEVICES_CHANGED;
        }
        Err("OpenRGB stopped answering.".into())
    }

    /// Reads any news waiting. Fails if the device list changed, to look again.
    fn check_news(&mut self) -> Result<(), String> {
        while !self.stale {
            self.stream.set_nonblocking(true).map_err(|e| e.to_string())?;
            let waiting = self.stream.peek(&mut [0; 1]);
            self.stream.set_nonblocking(false).map_err(|e| e.to_string())?;
            match waiting {
                Ok(0) => return Err("OpenRGB was closed.".into()),
                Ok(_) => self.hear()?,
                Err(e) if e.kind() == ErrorKind::WouldBlock => return Ok(()),
                Err(_) => return Err("OpenRGB was closed.".into()),
            }
        }
        Err("The list of devices in OpenRGB changed.".into())
    }
}

impl Board for OpenRgb {
    fn name(&self) -> String {
        let names: Vec<_> = self.keyboards.iter().map(|k| k.name.as_str()).collect();
        format!("{} (through OpenRGB)", names.join(" and "))
    }

    /// Some keyboards may save which mode they are in, so it isn't switched back forever.
    fn fragile(&self) -> bool {
        self.overruled
    }

    fn show(&mut self, frame: &Frame) -> Result<(), String> {
        self.check_news()?;
        if self.looked.is_none_or(|t| t.elapsed() > RECENT) {
            self.check_mode()?;
        }
        for i in 0..self.keyboards.len() {
            let k = &self.keyboards[i];
            let size = 6 + k.leds.len() * 4;
            let mut data = Vec::with_capacity(size);
            data.extend((size as u32).to_le_bytes());
            data.extend((k.leds.len() as u16).to_le_bytes());
            for key in &k.leds {
                data.extend([frame[key * 3], frame[key * 3 + 1], frame[key * 3 + 2], 0]);
            }
            let id = k.id;
            self.send(id, UPDATE_LEDS, &data)?;
        }
        self.ask_mode()
    }

    /// OpenRGB forgets the lights when it looks for devices again.
    fn idle(&mut self) -> Result<(), String> {
        self.check_news()?;
        self.check_mode()
    }

    fn finish(&mut self) -> Result<(), String> {
        self.check_news()?;
        self.check_mode()?;
        // OpenRGB has no "undo", so leave an even light to type by.
        self.show(&[90; super::FRAME])
    }
}

fn u32_of(b: &[u8]) -> Result<u32, String> {
    b.get(..4)
        .map(|b| u32::from_le_bytes(b.try_into().unwrap()))
        .ok_or_else(|| "OpenRGB sent something Tapdeck could not read.".into())
}

struct Reader<'a>(&'a [u8]);

impl<'a> Reader<'a> {
    fn take(&mut self, n: usize) -> Option<&'a [u8]> {
        let (a, b) = (self.0.get(..n)?, self.0.get(n..)?);
        self.0 = b;
        Some(a)
    }
    fn u16(&mut self) -> Option<usize> {
        self.take(2).map(|b| u16::from_le_bytes([b[0], b[1]]) as usize)
    }
    fn i32(&mut self) -> Option<i32> {
        self.take(4).map(|b| i32::from_le_bytes(b.try_into().unwrap()))
    }
    fn text(&mut self) -> Option<String> {
        let n = self.u16()?;
        let raw = self.take(n)?;
        Some(String::from_utf8_lossy(raw).trim_end_matches('\0').to_string())
    }
}

/// Outer None: unreadable. Inner None: not a keyboard with named keys.
fn parse(id: u32, data: &[u8], version: u32) -> Option<Option<Keyboard>> {
    let mut r = Reader(data);
    r.i32()?;
    let kind = r.i32()?;
    let name = r.text()?;
    // Vendor (from version 1), description, version, serial, location
    for _ in 0..if version >= 1 { 5 } else { 4 } {
        r.text()?;
    }
    let modes = r.u16()?;
    let active = r.i32()?;
    // Which one is "Direct", and whether it's really live.
    let mut direct = None;
    for i in 0..modes {
        let mode = r.text()?;
        // Value, flags, speed and colour limits, speed, direction, colour mode; brightness from 3
        let about = r.take(if version >= 3 { 48 } else { 36 })?;
        let number = |at: usize| i32::from_le_bytes(about[at..at + 4].try_into().unwrap());
        let (flags, coloring) = (number(4), number(about.len() - 4));
        if direct.is_none() && mode == "Direct" && matches!(coloring, PER_LIGHT | PER_MODE) {
            direct = Some((i as i32, coloring == PER_LIGHT && flags & SAVES_ITSELF == 0));
        }
        let colors = r.u16()?;
        r.take(colors * 4)?;
    }
    for _ in 0..r.u16()? {
        r.text()?;
        r.take(16)?;
        let matrix = r.u16()?;
        r.take(matrix)?;
    }
    let mut names = Vec::new();
    for _ in 0..r.u16()? {
        names.push(r.text()?);
        r.take(4)?;
    }
    let has = |n: &str| names.iter().any(|x| x == n);
    let japanese = has("Key: @") && !has("Key: =");
    let keys: Vec<_> = names.iter().map(|n| if japanese { key_on_japanese(n) } else { key_named(n) }).collect();
    let useful = matches!(kind, KEYBOARD | LAPTOP) && keys.iter().flatten().count() >= 20;
    let leds = keys.into_iter().map(|k| k.unwrap_or(RESTING)).collect();
    let saves = SAVES_ANYWAY.iter().any(|(start, end)| name.starts_with(start) && name.trim_end().ends_with(end));
    let live = !saves && direct.is_some_and(|(_, live)| live);
    let showing = live && direct.is_some_and(|(i, _)| i == active);
    Some(useful.then_some(Keyboard { id, name, leds, live, showing }))
}

/// Names go by the place on a US keyboard, whatever is printed on the key. The
/// Japanese editions of some SteelSeries, Roccat and Lenovo models are different.
fn key_on_japanese(led: &str) -> Option<usize> {
    let code = match led {
        "Key: ^" => "Equal",
        "Key: @" => "BracketLeft",
        "Key: [" => "BracketRight",
        "Key: :" => "Quote",
        "Key: ]" => "Backslash",
        _ => return key_named(led),
    };
    KEYS.iter().position(|k| *k == code)
}

/// OpenRGB calls keys things like "Key: A" and "Key: Left Shift".
fn key_named(led: &str) -> Option<usize> {
    let name = led.strip_prefix("Key: ").unwrap_or(led).trim();
    let code = match name {
        "-" => "Minus",
        "=" | "+" => "Equal",
        "[" => "BracketLeft",
        "]" => "BracketRight",
        "\\" | "\\ (ANSI)" => "Backslash",
        ";" => "Semicolon",
        "'" => "Quote",
        "," => "Comma",
        "." => "Period",
        "/" => "Slash",
        "Caps Lock" => "CapsLock",
        "Left Shift" => "ShiftLeft",
        "Right Shift" => "ShiftRight",
        "Left Control" => "ControlLeft",
        "Right Control" => "ControlRight",
        "Left Windows" => "MetaLeft",
        "Left Alt" => "AltLeft",
        "Right Alt" => "AltRight",
        "Right Fn" | "Left Fn" | "Fn" => "Fn",
        "Menu" => "ContextMenu",
        "Enter (ISO)" => "Enter",
        _ => {
            return KEYS.iter().position(|k| {
                let bare = k.strip_prefix("Key").or(k.strip_prefix("Digit")).unwrap_or(k);
                bare.eq_ignore_ascii_case(name)
            })
        }
    };
    KEYS.iter().position(|k| *k == code)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        net::TcpListener,
        sync::{mpsc, Arc, Mutex},
        thread,
    };

    fn text(out: &mut Vec<u8>, s: &str) {
        out.extend((s.len() as u16 + 1).to_le_bytes());
        out.extend(s.as_bytes());
        out.push(0);
    }

    /// Name, flags and colour mode, as in OpenRGB's own code.
    type Mode = (&'static str, u32, u32);
    const LIVE: [Mode; 2] = [("Direct", 1 << 5, 1), ("Static", 1 << 6 | 1 << 9, 2)];
    /// Most EVision, Cherry and Sinowealth keyboards, and MSI's Vigor GK30.
    const SAVING: [Mode; 2] = [("Custom", 1 << 4 | 1 << 5 | 1 << 9, 1), ("Static", 1 << 4 | 1 << 6 | 1 << 9, 2)];

    fn controller(kind: i32, name: &str, leds: &[&str]) -> Vec<u8> {
        with_modes(kind, name, leds, &LIVE, 0)
    }

    /// A controller laid out field by field as the protocol description says, version 3.
    fn with_modes(kind: i32, name: &str, leds: &[&str], modes: &[Mode], active: i32) -> Vec<u8> {
        let mut b = Vec::new();
        b.extend(kind.to_le_bytes());
        for s in [name, "Vendor", "A device", "1.0", "", "HID: x"] {
            text(&mut b, s);
        }
        b.extend((modes.len() as u16).to_le_bytes());
        b.extend(active.to_le_bytes());
        for (i, (mode, flags, coloring)) in modes.iter().enumerate() {
            text(&mut b, mode);
            for v in [i as u32, *flags, 0, 0, 0, 0, 0, 0, 0, 0, 0, *coloring] {
                b.extend(v.to_le_bytes());
            }
            let colors = (*coloring == 2) as u16;
            b.extend(colors.to_le_bytes());
            b.extend(vec![7; colors as usize * 4]);
        }
        b.extend(1u16.to_le_bytes());
        text(&mut b, "Keyboard");
        for v in [2u32, 0, 200, leds.len() as u32] {
            b.extend(v.to_le_bytes());
        }
        b.extend(16u16.to_le_bytes());
        for v in [1u32, 2, 0, 1] {
            b.extend(v.to_le_bytes());
        }
        b.extend((leds.len() as u16).to_le_bytes());
        for l in leds {
            text(&mut b, l);
            b.extend(0u32.to_le_bytes());
        }
        b.extend((leds.len() as u16).to_le_bytes());
        b.extend(vec![0; leds.len() * 4]);
        let mut all = (b.len() as u32 + 4).to_le_bytes().to_vec();
        all.extend(b);
        all
    }

    fn names() -> Vec<String> {
        let mut v: Vec<String> = ('A'..='Z').map(|c| format!("Key: {c}")).collect();
        v.extend(["Key: F1", "Key: Left Shift", "Key: 1", "Key: ;", "Key: Space", "Logo"].map(String::from));
        v
    }

    fn packet(s: &mut TcpStream) -> Option<(u32, u32, Vec<u8>)> {
        let mut h = [0; 16];
        s.read_exact(&mut h).ok()?;
        assert_eq!(&h[..4], b"ORGB");
        let n = |i: usize| u32::from_le_bytes(h[i..i + 4].try_into().unwrap());
        let mut d = vec![0; n(12) as usize];
        s.read_exact(&mut d).ok()?;
        Some((n(4), n(8), d))
    }
    fn answer(s: &mut TcpStream, dev: u32, id: u32, d: &[u8]) {
        let mut o = b"ORGB".to_vec();
        for v in [dev, id, d.len() as u32] {
            o.extend(v.to_le_bytes());
        }
        o.extend(d);
        s.write_all(&o).unwrap();
    }

    type Seen = mpsc::Receiver<(u32, u32, Vec<u8>)>;

    /// Stands in for OpenRGB: a graphics card and a keyboard.
    fn server() -> (String, Seen, mpsc::Sender<()>) {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = l.local_addr().unwrap().to_string();
        let (tx, rx) = mpsc::channel();
        let (change, changed) = mpsc::channel::<()>();
        thread::spawn(move || {
            let (mut s, _) = l.accept().unwrap();
            let mut news = s.try_clone().unwrap();
            thread::spawn(move || {
                if changed.recv().is_ok() {
                    answer(&mut news, 0, DEVICES_CHANGED, &[]);
                }
            });
            let names = names();
            let leds: Vec<&str> = names.iter().map(String::as_str).collect();
            while let Some((dev, id, d)) = packet(&mut s) {
                match id {
                    PROTOCOL_VERSION => answer(&mut s, 0, id, &6u32.to_le_bytes()),
                    CONTROLLER_COUNT => {
                        // News can arrive before an answer.
                        answer(&mut s, 0, 102, &[1, 2, 3]);
                        answer(&mut s, 0, id, &2u32.to_le_bytes());
                    }
                    CONTROLLER_DATA => {
                        assert_eq!(d, 3u32.to_le_bytes());
                        let c = if dev == 0 { controller(2, "Card", &["GPU"]) } else { controller(5, "Board", &leds) };
                        answer(&mut s, dev, id, &c);
                    }
                    _ => tx.send((dev, id, d)).unwrap(),
                }
            }
        });
        (addr, rx, change)
    }

    #[test]
    fn lights_the_keyboard_and_nothing_else() {
        let (addr, seen, change) = server();
        let mut o = OpenRgb::connect(&addr).unwrap();
        assert_eq!(o.name(), "Board (through OpenRGB)");
        let mut frame = [7; super::super::FRAME];
        let g = KEYS.iter().position(|k| *k == "KeyG").unwrap();
        frame[g * 3..g * 3 + 3].copy_from_slice(&[10, 20, 30]);
        o.show(&frame).unwrap();

        let got = || seen.recv_timeout(Duration::from_secs(2)).unwrap();
        assert_eq!(got().1, CLIENT_NAME);
        assert_eq!(got(), (1, CUSTOM_MODE, vec![]));
        let (dev, id, d) = got();
        assert_eq!((dev, id), (1, UPDATE_LEDS));
        assert_eq!(d.len(), 6 + names().len() * 4);
        assert_eq!(u32_of(&d).unwrap() as usize, d.len());
        assert_eq!(d[6 + 6 * 4..6 + 7 * 4], [10, 20, 30, 0]);
        // F1 and the logo rest with the other keys.
        assert_eq!(d[6..].chunks_exact(4).filter(|c| **c == [7, 7, 7, 0]).count(), names().len() - 1);

        assert!(o.idle().is_ok());
        change.send(()).unwrap();
        thread::sleep(Duration::from_millis(100));
        assert!(o.idle().is_err() && o.show(&frame).is_err(), "must look again when devices change");
    }

    /// Stands in for OpenRGB with these keyboards, and passes on whatever isn't a question.
    fn shelf(boards: Vec<Vec<u8>>) -> (String, Seen, Arc<Mutex<Vec<Vec<u8>>>>) {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = l.local_addr().unwrap().to_string();
        let (tx, rx) = mpsc::channel();
        let boards = Arc::new(Mutex::new(boards));
        let shared = boards.clone();
        thread::spawn(move || {
            let (mut s, _) = l.accept().unwrap();
            s.set_nodelay(true).unwrap();
            while let Some((dev, id, d)) = packet(&mut s) {
                match id {
                    PROTOCOL_VERSION => answer(&mut s, 0, id, &5u32.to_le_bytes()),
                    CONTROLLER_COUNT => answer(&mut s, 0, id, &(shared.lock().unwrap().len() as u32).to_le_bytes()),
                    CONTROLLER_DATA => {
                        let b = shared.lock().unwrap()[dev as usize].clone();
                        answer(&mut s, dev, id, &b);
                    }
                    CLIENT_NAME => {}
                    _ => drop(tx.send((dev, id, d))),
                }
            }
        });
        (addr, rx, boards)
    }

    #[test]
    fn a_keyboard_that_saves_every_change_is_sent_nothing() {
        let names = names();
        let leds: Vec<&str> = names.iter().map(String::as_str).collect();
        let modes: [&[Mode]; 5] = [
            &SAVING,
            // Skyloong GK68HE Pro: a Direct that saves.
            &[("Direct", 1 << 4 | 1 << 6 | 1 << 9, 2)],
            &[("Direct", 1 << 5 | 1 << 9, 1)],
            // Alienware and older Sinowealth ones: not marked, but not live either.
            &[("Static", 1 << 4 | 1 << 5 | 1 << 8, 1)],
            &[("Static", 1 << 6, 2), ("Custom", 1 << 5, 1)],
        ];
        for m in modes {
            let (addr, seen, _) = shelf(vec![with_modes(5, "Saver", &leds, m, 0)]);
            let e = OpenRgb::connect(&addr).err().unwrap();
            assert!(e.starts_with(NOT_LIVE) && e.contains("Saver"), "{e}");
            assert!(seen.recv_timeout(Duration::from_millis(150)).is_err(), "something was sent to {m:?}");
        }
    }

    #[test]
    fn those_that_save_in_direct_are_known_by_name() {
        let names = names();
        let leds: Vec<&str> = names.iter().map(String::as_str).collect();
        let live = |name| parse(0, &controller(5, name, &leds), 3).unwrap().unwrap().live;
        for name in ["Skyloong GK104 Pro", "Skyloong GK104 Pro Keyboard", "Mountain Everest 60", "Lenovo Legion 7S Gen 7", "Lenovo Legion 7 Gen 9"] {
            assert!(!live(name), "{name}");
        }
        for name in ["Skyloong GK87", "Mountain Everest", "Lenovo Legion 7 Gen 10", "Kreo Swarm", "Razer Cynosa v2"] {
            assert!(live(name), "{name}");
        }
    }

    #[test]
    fn next_to_a_live_one_only_that_is_lit() {
        let names = names();
        let leds: Vec<&str> = names.iter().map(String::as_str).collect();
        let (addr, seen, _) = shelf(vec![with_modes(5, "Saver", &leds, &SAVING, 0), controller(5, "Board", &leds)]);
        let mut o = OpenRgb::connect(&addr).unwrap();
        assert_eq!(o.name(), "Board (through OpenRGB)");
        o.show(&[9; super::super::FRAME]).unwrap();
        o.finish().unwrap();
        drop(o);
        let sent: Vec<_> = seen.iter().map(|(dev, id, _)| (dev, id)).collect();
        assert_eq!(sent, [(1, CUSTOM_MODE), (1, UPDATE_LEDS), (1, UPDATE_LEDS)]);
    }

    #[test]
    fn stops_when_another_mode_is_picked_in_openrgb() {
        let names = names();
        let leds: Vec<&str> = names.iter().map(String::as_str).collect();
        let modes = [LIVE[0], SAVING[0]];
        let (addr, seen, boards) = shelf(vec![with_modes(5, "Board", &leds, &modes, 0)]);
        let mut o = OpenRgb::connect(&addr).unwrap();
        o.idle().unwrap();
        assert!(!o.fragile());
        boards.lock().unwrap()[0] = with_modes(5, "Board", &leds, &modes, 1);
        assert!(o.idle().is_err(), "noticed while nothing plays");
        assert!(o.fragile(), "three times in a minute is enough");
        assert!(o.finish().is_err(), "and when it's switched off");
        thread::sleep(RECENT);
        assert!(o.show(&[9; super::super::FRAME]).is_err(), "and when playing starts");
        drop(o);
        assert_eq!(seen.iter().map(|(_, id, _)| id).collect::<Vec<_>>(), [CUSTOM_MODE]);
    }

    #[test]
    fn nothing_is_shown_if_the_live_mode_does_not_come_on() {
        let names = names();
        let leds: Vec<&str> = names.iter().map(String::as_str).collect();
        let (addr, seen, _) = shelf(vec![with_modes(5, "Stubborn", &leds, &[LIVE[0], SAVING[0]], 1)]);
        let mut o = OpenRgb::connect(&addr).unwrap();
        assert!(o.show(&[9; super::super::FRAME]).is_err() && o.fragile());
        drop(o);
        assert_eq!(seen.iter().map(|(_, id, _)| id).collect::<Vec<_>>(), [CUSTOM_MODE]);
    }

    #[test]
    fn at_most_one_picture_gets_through_when_that_happens_while_playing() {
        let names = names();
        let leds: Vec<&str> = names.iter().map(String::as_str).collect();
        let modes = [LIVE[0], SAVING[0]];
        let (addr, seen, boards) = shelf(vec![with_modes(5, "Board", &leds, &modes, 0), with_modes(5, "Second", &leds, &modes, 0)]);
        let mut o = OpenRgb::connect(&addr).unwrap();
        let mut play = |n: u8| (0..n).take_while(|i| {
            thread::sleep(Duration::from_millis(33));
            o.show(&[*i; super::super::FRAME]).is_ok()
        }).count();
        assert_eq!(play(20), 20);
        boards.lock().unwrap()[1] = with_modes(5, "Second", &leds, &modes, 1);
        assert!(play(20) <= 1);
        assert!(o.fragile());
        drop(o);
        assert!(seen.iter().filter(|(dev, id, _)| (*dev, *id) == (1, UPDATE_LEDS)).count() <= 21);
    }

    #[test]
    fn key_names_match() {
        let at = |n: &str| key_named(n).map(|i| KEYS[i]);
        assert_eq!(at("Key: A"), Some("KeyA"));
        assert_eq!(at("Key: 1"), Some("Digit1"));
        assert_eq!(at("Key: Escape"), Some("Escape"));
        assert_eq!(at("Key: \\ (ANSI)"), Some("Backslash"));
        assert_eq!(at("Key: Left Shift"), Some("ShiftLeft"));
        assert_eq!(at("Key: F1"), None);
        assert_eq!(at("Logo"), None);
        assert_eq!(at(""), None);
    }

    #[test]
    fn a_change_while_connecting_is_not_missed() {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = l.local_addr().unwrap().to_string();
        thread::spawn(move || {
            let (mut s, _) = l.accept().unwrap();
            let names = names();
            let leds: Vec<&str> = names.iter().map(String::as_str).collect();
            while let Some((dev, id, _)) = packet(&mut s) {
                match id {
                    PROTOCOL_VERSION => answer(&mut s, 0, id, &4u32.to_le_bytes()),
                    CONTROLLER_COUNT => answer(&mut s, 0, id, &1u32.to_le_bytes()),
                    CONTROLLER_DATA => {
                        answer(&mut s, 0, DEVICES_CHANGED, &[]);
                        answer(&mut s, dev, id, &controller(5, "Board", &leds));
                    }
                    _ => {}
                }
            }
        });
        assert!(OpenRgb::connect(&addr).unwrap().show(&[1; super::super::FRAME]).is_err());
    }

    #[test]
    fn laptops_count_and_other_devices_do_not() {
        let names = names();
        let leds: Vec<&str> = names.iter().map(String::as_str).collect();
        let found = |kind| parse(0, &controller(kind, "X", &leds), 3).unwrap().is_some();
        assert!(found(KEYBOARD) && found(LAPTOP));
        assert!(!found(2) && !found(6));
    }

    #[test]
    fn japanese_keyboards_name_some_keys_by_what_they_type() {
        let mut names = names();
        names.extend(["Key: ^", "Key: @", "Key: [", "Key: :", "Key: ]"].map(String::from));
        let at = |names: &[String]| {
            let leds: Vec<&str> = names.iter().map(String::as_str).collect();
            let k = parse(0, &controller(5, "X", &leds), 3).unwrap().unwrap();
            k.leds[k.leds.len() - 5..].iter().map(|k| KEYS[*k]).collect::<Vec<_>>()
        };
        assert_eq!(at(&names), ["Equal", "BracketLeft", "BracketRight", "Quote", "Backslash"]);
        names.insert(0, "Key: =".into());
        assert_eq!(at(&names), ["CapsLock", "CapsLock", "BracketLeft", "CapsLock", "BracketRight"]);
    }

    #[test]
    fn cut_off_data_is_refused_not_crashed_on() {
        let names = names();
        let leds: Vec<&str> = names.iter().map(String::as_str).collect();
        let whole = controller(5, "Board", &leds);
        assert!(parse(0, &whole, 3).unwrap().is_some());
        let colors = 2 + leds.len() * 4;
        for n in 0..whole.len() - colors {
            assert!(parse(0, &whole[..n], 3).is_none(), "{n}");
        }
    }

    #[test]
    fn says_what_to_do_when_openrgb_is_not_running() {
        let e = OpenRgb::connect("127.0.0.1:1").err().unwrap();
        assert!(e.contains("SDK Server"));
    }
}
