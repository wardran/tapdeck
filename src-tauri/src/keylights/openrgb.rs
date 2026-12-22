//! Any keyboard OpenRGB supports, through the server in the OpenRGB app.
//! Written from the protocol description that ships with OpenRGB.

use std::{
    io::{ErrorKind, Read, Write},
    net::{SocketAddr, TcpStream},
    time::Duration,
};

use super::{Board, Frame, KEYS};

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
const KEYBOARD: i32 = 5;
const TOO_BIG: usize = 8 << 20;

struct Keyboard {
    id: u32,
    name: String,
    /// For each light, which of `KEYS` it belongs to.
    leds: Vec<Option<usize>>,
}

pub struct OpenRgb {
    stream: TcpStream,
    keyboards: Vec<Keyboard>,
}

impl OpenRgb {
    pub fn connect(address: &str) -> Result<Self, String> {
        let address: SocketAddr = address.parse().map_err(|_| "bad address")?;
        let stream = TcpStream::connect_timeout(&address, Duration::from_millis(400)).map_err(|_| {
            "No keyboard found yet. Plug in a Redragon K617, or open OpenRGB and start its SDK server.".to_string()
        })?;
        let wait = Some(Duration::from_secs(3));
        let _ = stream.set_nodelay(true);
        stream.set_read_timeout(wait).and_then(|_| stream.set_write_timeout(wait)).map_err(|e| e.to_string())?;
        let mut me = Self { stream, keyboards: Vec::new() };

        me.send(0, CLIENT_NAME, b"Tapdeck\0")?;
        me.send(0, PROTOCOL_VERSION, &VERSION.to_le_bytes())?;
        let theirs = u32_of(&me.reply(PROTOCOL_VERSION).map_err(|_| "This OpenRGB is too old. Update it and try again.")?)?;
        let version = theirs.min(VERSION);
        me.send(0, CONTROLLER_COUNT, &[])?;
        let count = u32_of(&me.reply(CONTROLLER_COUNT)?)?;
        for id in 0..count.min(256) {
            me.send(id, CONTROLLER_DATA, &version.to_le_bytes())?;
            let data = me.reply(CONTROLLER_DATA)?;
            if let Some(k) = parse(id, &data, version).ok_or("OpenRGB sent something Tapdeck could not read.")? {
                me.keyboards.push(k);
            }
        }
        if me.keyboards.is_empty() {
            return Err("OpenRGB is running, but it doesn't list a keyboard with a light under each key.".into());
        }
        for id in me.keyboards.iter().map(|k| k.id).collect::<Vec<_>>() {
            me.send(id, CUSTOM_MODE, &[])?;
        }
        Ok(me)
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

    /// The answer to a request. News the server sends in between is skipped.
    fn reply(&mut self, id: u32) -> Result<Vec<u8>, String> {
        for _ in 0..50 {
            let (got, data) = self.packet()?;
            if got == id {
                return Ok(data);
            }
        }
        Err("OpenRGB stopped answering.".into())
    }

    /// Reads any news waiting. If the device list changed, the ids are out of date.
    fn check_news(&mut self) -> Result<(), String> {
        loop {
            self.stream.set_nonblocking(true).map_err(|e| e.to_string())?;
            let waiting = self.stream.peek(&mut [0; 1]);
            self.stream.set_nonblocking(false).map_err(|e| e.to_string())?;
            match waiting {
                Ok(0) => return Err("OpenRGB was closed.".into()),
                Ok(_) => {
                    if self.packet()?.0 == DEVICES_CHANGED {
                        return Err("The list of devices in OpenRGB changed.".into());
                    }
                }
                Err(e) if e.kind() == ErrorKind::WouldBlock => return Ok(()),
                Err(_) => return Err("OpenRGB was closed.".into()),
            }
        }
    }
}

impl Board for OpenRgb {
    fn name(&self) -> String {
        let names: Vec<_> = self.keyboards.iter().map(|k| k.name.as_str()).collect();
        format!("{} (through OpenRGB)", names.join(" and "))
    }

    fn show(&mut self, frame: &Frame) -> Result<(), String> {
        self.check_news()?;
        for i in 0..self.keyboards.len() {
            let k = &self.keyboards[i];
            let size = 6 + k.leds.len() * 4;
            let mut data = Vec::with_capacity(size);
            data.extend((size as u32).to_le_bytes());
            data.extend((k.leds.len() as u16).to_le_bytes());
            for led in &k.leds {
                let c = led.map_or([0; 3], |key| [frame[key * 3], frame[key * 3 + 1], frame[key * 3 + 2]]);
                data.extend([c[0], c[1], c[2], 0]);
            }
            let id = k.id;
            self.send(id, UPDATE_LEDS, &data)?;
        }
        Ok(())
    }

    fn finish(&mut self) -> Result<(), String> {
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
    r.i32()?;
    for _ in 0..modes {
        r.text()?;
        // Value, flags, speed and colour limits, speed, direction, colour mode; brightness from 3
        r.take(if version >= 3 { 48 } else { 36 })?;
        let colors = r.u16()?;
        r.take(colors * 4)?;
    }
    for _ in 0..r.u16()? {
        r.text()?;
        r.take(16)?;
        let matrix = r.u16()?;
        r.take(matrix)?;
    }
    let mut leds = Vec::new();
    for _ in 0..r.u16()? {
        leds.push(key_named(&r.text()?));
        r.take(4)?;
    }
    let useful = kind == KEYBOARD && leds.iter().flatten().count() >= 20;
    Some(useful.then_some(Keyboard { id, name, leds }))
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
    use std::{net::TcpListener, sync::mpsc, thread};

    fn text(out: &mut Vec<u8>, s: &str) {
        out.extend((s.len() as u16 + 1).to_le_bytes());
        out.extend(s.as_bytes());
        out.push(0);
    }

    /// A controller laid out field by field as the protocol description says, version 3.
    fn controller(kind: i32, name: &str, leds: &[&str]) -> Vec<u8> {
        let mut b = Vec::new();
        b.extend(kind.to_le_bytes());
        for s in [name, "Vendor", "A device", "1.0", "", "HID: x"] {
            text(&mut b, s);
        }
        b.extend(2u16.to_le_bytes());
        b.extend(0i32.to_le_bytes());
        for (mode, colors) in [("Direct", 0u16), ("Static", 1)] {
            text(&mut b, mode);
            for v in 0..12u32 {
                b.extend(v.to_le_bytes());
            }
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
        let mut frame = [0; super::super::FRAME];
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
        assert_eq!(d[6..].iter().filter(|b| **b > 0).count(), 3);

        change.send(()).unwrap();
        thread::sleep(Duration::from_millis(100));
        assert!(o.show(&frame).is_err(), "must look again when devices change");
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
        assert!(e.contains("SDK server"));
    }
}
