//! Keyboards that follow the open "HID Lighting and Illumination" standard, from
//! any maker. Windows calls it Dynamic Lighting. The keyboard itself says how
//! many lights it has and which key each one sits under.
//!
//! Report numbers and layouts differ per keyboard, so they are found by what
//! each value means, following chapter 26 of the USB HID Usage Tables.

use std::{collections::HashMap, time::Duration};

use hidapi::HidApi;

use super::{
    hid::{self, get, put, Port, Report},
    Board, Frame, RESTING, USB_CODE,
};

const PAGE: u16 = 0x59;
const LAMP_ARRAY: u16 = 0x01;

const LAMP_COUNT: u16 = 0x03;
const KIND: u16 = 0x07;
const MIN_INTERVAL: u16 = 0x08;
const LAMP_ID: u16 = 0x21;
const RED_LEVELS: u16 = 0x28;
const INPUT_BINDING: u16 = 0x2d;
const RED: u16 = 0x51;
const INTENSITY: u16 = 0x54;
const UPDATE_FLAGS: u16 = 0x55;
const RANGE_START: u16 = 0x61;
const AUTONOMOUS: u16 = 0x71;

const KEYBOARD: u32 = 1;
const MOST_LAMPS: u32 = 1000;

struct Lamp {
    id: u32,
    /// Which of `KEYS` it shows.
    key: usize,
    /// Highest value for red, green and blue.
    top: [u32; 3],
}

struct Reports {
    control: (u8, Report),
    update: (u8, Report),
}

pub struct LampArray<P: Port> {
    port: P,
    name: String,
    /// Those of `KEYS` come first. The others only ever show the resting light.
    lamps: Vec<Lamp>,
    keys: usize,
    rest: Option<[u8; 3]>,
    reports: Reports,
    pace: Duration,
}

impl<P: Port> LampArray<P> {
    /// None means this is something other than a keyboard with a light under each key.
    pub fn new(mut port: P, found: &HashMap<u8, Report>, name: String) -> Result<Option<Self>, String> {
        let with = |has: &dyn Fn(&Report) -> bool| found.iter().find(|(_, r)| has(r)).map(|(id, r)| (*id, r.clone()));
        let (Some(about), Some(ask), Some(answer), Some(update), Some(control)) = (
            with(&|r| r.has(KIND) && r.has(LAMP_COUNT)),
            with(&|r| r.has(LAMP_ID) && r.fields.len() == 1),
            with(&|r| r.has(INPUT_BINDING) && r.has(LAMP_ID)),
            with(&|r| r.has(LAMP_ID) && r.has(RED) && !r.has(RANGE_START)),
            with(&|r| r.has(AUTONOMOUS)),
        ) else {
            return Ok(None);
        };
        let one = |r: &Report, bytes: &[u8], usage: u16| r.all(usage).next().map_or(0, |f| get(bytes, f));

        let bytes = port.read(about.0, about.1.len)?;
        if one(&about.1, &bytes, KIND) != KEYBOARD {
            return Ok(None);
        }
        let count = one(&about.1, &bytes, LAMP_COUNT).min(MOST_LAMPS);
        let pace = Duration::from_micros(one(&about.1, &bytes, MIN_INTERVAL) as u64)
            .clamp(super::FRAME_TIME, Duration::from_millis(200));

        let (mut lamps, mut others) = (Vec::new(), Vec::new());
        for id in 0..count {
            let mut question = vec![0; ask.1.len];
            question[0] = ask.0;
            put(&mut question, &ask.1.fields[0], id);
            port.send(&question)?;
            let bytes = port.read(answer.0, answer.1.len)?;
            if one(&answer.1, &bytes, LAMP_ID) != id {
                continue;
            }
            let binding = one(&answer.1, &bytes, INPUT_BINDING);
            let key = USB_CODE.iter().position(|c| *c as u32 == binding && binding != 0);
            let top = [0, 1, 2].map(|c| match one(&answer.1, &bytes, RED_LEVELS + c) {
                // Eight bits can't say 256, so 255 stands for the full range.
                n @ 2..=254 => n - 1,
                _ => 255,
            });
            match key {
                Some(key) => lamps.push(Lamp { id, key, top }),
                None => others.push(Lamp { id, key: RESTING, top }),
            }
        }
        let keys = lamps.len();
        if keys < 20 {
            return Ok(None);
        }
        lamps.append(&mut others);
        let mut me = Self { port, name, lamps, keys, rest: None, reports: Reports { control, update }, pace };
        me.autonomous(false)?;
        Ok(Some(me))
    }

    /// On: the keyboard runs its own effects. Off: it waits for ours.
    fn autonomous(&mut self, on: bool) -> Result<(), String> {
        let (id, r) = &self.reports.control;
        let mut b = vec![0; r.len];
        b[0] = *id;
        for f in r.all(AUTONOMOUS) {
            put(&mut b, f, on as u32);
        }
        self.port.send(&b)
    }
}

impl<P: Port> Board for LampArray<P> {
    fn name(&self) -> String {
        self.name.clone()
    }

    fn pace(&self) -> Duration {
        self.pace
    }

    fn fragile(&self) -> bool {
        true
    }

    fn show(&mut self, frame: &Frame) -> Result<(), String> {
        let (id, r) = &self.reports.update;
        let ids: Vec<_> = r.all(LAMP_ID).collect();
        let channels: Vec<Vec<_>> = (RED..=INTENSITY).map(|u| r.all(u).collect()).collect();
        // The keyboard remembers, so the others only need telling when their light changes.
        let rest = [0, 1, 2].map(|c| frame[RESTING * 3 + c]);
        let lamps = if self.rest == Some(rest) { &self.lamps[..self.keys] } else { &self.lamps[..] };
        let batches = lamps.chunks(ids.len());
        let last = batches.len() - 1;
        for (n, lamps) in batches.enumerate() {
            let mut b = vec![0; r.len];
            b[0] = *id;
            for f in r.all(LAMP_COUNT) {
                put(&mut b, f, lamps.len() as u32);
            }
            // The keyboard shows everything at once when the last batch arrives.
            for f in r.all(UPDATE_FLAGS) {
                put(&mut b, f, (n == last) as u32);
            }
            for (i, lamp) in lamps.iter().enumerate() {
                put(&mut b, ids[i], lamp.id);
                for c in 0..3 {
                    if let Some(f) = channels[c].get(i) {
                        put(&mut b, f, frame[lamp.key * 3 + c] as u32 * lamp.top[c] / 255);
                    }
                }
                if let Some(f) = channels[3].get(i) {
                    put(&mut b, f, 255);
                }
            }
            self.port.send(&b).map_err(|e| format!("{} stopped answering ({e}).", self.name))?;
        }
        self.rest = Some(rest);
        Ok(())
    }

    fn finish(&mut self) -> Result<(), String> {
        self.autonomous(true)
    }
}

pub fn find(api: &HidApi) -> Result<Option<LampArray<hid::Usb>>, String> {
    let mut problem = None;
    for info in api.device_list().filter(|i| i.usage_page() == PAGE && i.usage() == LAMP_ARRAY) {
        let name = info.product_string().filter(|n| !n.trim().is_empty()).unwrap_or("RGB keyboard").trim().to_string();
        let found = hid::open(api, |i| i.path() == info.path() && i.usage_page() == PAGE);
        let busy = format!("{name} is plugged in, but Tapdeck can't reach its lights. Close other lighting apps and try again.");
        if found.refused {
            problem = Some(busy);
            continue;
        }
        match LampArray::new(found.usb, &found.reports, name) {
            Ok(Some(k)) => return Ok(Some(k)),
            Ok(None) => {}
            // It may be a mouse. The keyboard can come after it.
            Err(_) => problem = Some(busy),
        }
    }
    problem.map_or(Ok(None), Err)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::keylights::KEYS;
    use std::sync::{Arc, Mutex};

    /// Microsoft's reference layout for these keyboards, item by item.
    fn descriptor() -> Vec<u8> {
        let mut d = vec![0x05, 0x59, 0x09, 0x01, 0xa1, 0x01];
        let mut item = |b: &[u8]| d.extend(b);
        let feature = [0xb1, 0x02];
        let group = |id: u8, usage: u8| vec![0x85, id, 0x09, usage, 0xa1, 0x02];
        item(&group(1, 0x02));
        item(&[0x09, 0x03, 0x95, 1, 0x75, 16]);
        item(&feature);
        item(&[0x09, 4, 0x09, 5, 0x09, 6, 0x09, 7, 0x09, 8, 0x95, 5, 0x75, 32]);
        item(&feature);
        item(&[0xc0]);
        item(&group(2, 0x20));
        item(&[0x09, 0x21, 0x95, 1, 0x75, 16]);
        item(&feature);
        item(&[0xc0]);
        item(&group(3, 0x22));
        item(&[0x09, 0x21]);
        item(&feature);
        item(&[0x09, 0x23, 0x09, 0x24, 0x09, 0x25, 0x09, 0x27, 0x09, 0x26, 0x95, 5, 0x75, 32]);
        item(&feature);
        item(&[0x09, 0x28, 0x09, 0x29, 0x09, 0x2a, 0x09, 0x2b, 0x09, 0x2c, 0x09, 0x2d, 0x95, 6, 0x75, 8]);
        item(&feature);
        item(&[0xc0]);
        item(&group(4, 0x50));
        item(&[0x09, 0x03, 0x95, 1]);
        item(&feature);
        item(&[0x09, 0x55]);
        item(&feature);
        item(&[0x09, 0x21, 0x95, 8, 0x75, 16]);
        item(&feature);
        for _ in 0..8 {
            item(&[0x09, 0x51, 0x09, 0x52, 0x09, 0x53, 0x09, 0x54]);
        }
        item(&[0x95, 32, 0x75, 8]);
        item(&feature);
        item(&[0xc0]);
        item(&group(5, 0x60));
        item(&[0x09, 0x55, 0x95, 1]);
        item(&feature);
        item(&[0x09, 0x61, 0x09, 0x62, 0x95, 2, 0x75, 16]);
        item(&feature);
        item(&[0x09, 0x51, 0x09, 0x52, 0x09, 0x53, 0x09, 0x54, 0x95, 4, 0x75, 8]);
        item(&feature);
        item(&[0xc0]);
        item(&group(6, 0x70));
        item(&[0x09, 0x71, 0x95, 1]);
        item(&feature);
        item(&[0xc0, 0xc0]);
        d
    }

    /// A 70-light keyboard: 61 keys, the rest a light bar.
    #[derive(Clone)]
    struct Pretend {
        kind: u32,
        asked: u16,
        lit: Arc<Mutex<HashMap<u16, [u8; 4]>>>,
        shown: Arc<Mutex<usize>>,
        own: Arc<Mutex<Option<u8>>>,
    }
    impl Port for Pretend {
        fn send(&mut self, b: &[u8]) -> Result<(), String> {
            match b[0] {
                2 => self.asked = u16::from_le_bytes([b[1], b[2]]),
                4 => {
                    assert_eq!(b.len(), 51);
                    for i in 0..b[1] as usize {
                        let id = u16::from_le_bytes([b[3 + i * 2], b[4 + i * 2]]);
                        self.lit.lock().unwrap().insert(id, b[19 + i * 4..23 + i * 4].try_into().unwrap());
                    }
                    *self.shown.lock().unwrap() += b[2] as usize;
                }
                6 => *self.own.lock().unwrap() = Some(b[1]),
                n => panic!("report {n}"),
            }
            Ok(())
        }
        fn read(&mut self, report: u8, len: usize) -> Result<Vec<u8>, String> {
            let mut b = vec![0; len];
            b[0] = report;
            match report {
                1 => {
                    assert_eq!(len, 23);
                    b[1] = 70;
                    b[15..19].copy_from_slice(&self.kind.to_le_bytes());
                    b[19..23].copy_from_slice(&40_000u32.to_le_bytes());
                }
                3 => {
                    assert_eq!(len, 29);
                    b[1..3].copy_from_slice(&self.asked.to_le_bytes());
                    b[23..27].copy_from_slice(&[255, 255, 16, 1]);
                    b[28] = USB_CODE.get(self.asked as usize).copied().unwrap_or(0);
                }
                n => panic!("report {n}"),
            }
            Ok(b)
        }
    }
    fn pretend(kind: u32) -> Pretend {
        Pretend { kind, asked: 0, lit: Default::default(), shown: Default::default(), own: Default::default() }
    }

    #[test]
    fn lights_each_key_by_what_it_types() {
        let reports = hid::feature_reports(&descriptor());
        // Sizes from the table in Microsoft's sample, plus one for the report number.
        for (id, len) in [(1, 23), (2, 3), (3, 29), (4, 51), (5, 10), (6, 2)] {
            assert_eq!(reports[&id].len, len, "report {id}");
        }
        let port = pretend(KEYBOARD);
        let mut k = LampArray::new(port.clone(), &reports, "Test".into()).unwrap().unwrap();
        assert_eq!(*port.own.lock().unwrap(), Some(0), "takes over");
        assert_eq!(k.pace(), Duration::from_millis(40));

        let mut frame = [51; super::super::FRAME];
        let g = KEYS.iter().position(|k| *k == "KeyG").unwrap();
        frame[g * 3..g * 3 + 3].copy_from_slice(&[255, 100, 255]);
        k.show(&frame).unwrap();
        let lit = std::mem::take(&mut *port.lit.lock().unwrap());
        assert_eq!(lit.len(), 70, "the first picture reaches every light");
        assert_eq!(lit[&(g as u16)], [255, 100, 15, 255]);
        assert_eq!(lit.values().filter(|c| **c == [51, 51, 3, 255]).count(), 69, "the light bar rests as well");
        assert_eq!(*port.shown.lock().unwrap(), 1, "shown once per frame");

        // 60 keys: Fn has no code, so it rests with the light bar, and that hasn't changed.
        frame[g * 3] = 0;
        k.show(&frame).unwrap();
        assert_eq!(std::mem::take(&mut *port.lit.lock().unwrap()).len(), 60);
        k.show(&[9; super::super::FRAME]).unwrap();
        assert_eq!(port.lit.lock().unwrap().len(), 70);

        k.finish().unwrap();
        assert_eq!(*port.own.lock().unwrap(), Some(1), "gives it back");
    }

    #[test]
    fn leaves_mice_and_other_things_alone() {
        let reports = hid::feature_reports(&descriptor());
        let port = pretend(2);
        assert!(LampArray::new(port.clone(), &reports, "Mouse".into()).unwrap().is_none());
        assert_eq!(*port.own.lock().unwrap(), None);
        assert!(LampArray::new(port, &HashMap::new(), "Nothing".into()).unwrap().is_none());
    }
}
