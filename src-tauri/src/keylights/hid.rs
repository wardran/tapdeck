//! Talking to keyboards over USB: which reports a device has, and sending them.

use std::{
    collections::{HashMap, HashSet},
    time::Duration,
};

use hidapi::{DeviceInfo, HidApi, HidDevice};

/// Sending and reading feature reports. Tests swap in a pretend keyboard.
pub trait Port: Send {
    /// The first byte is the report's number.
    fn send(&mut self, bytes: &[u8]) -> Result<(), String>;
    fn read(&mut self, report: u8, len: usize) -> Result<Vec<u8>, String>;
}

/// Sending and hearing plain messages. Tests swap in a pretend keyboard.
pub trait Wire: Send {
    /// The first byte is the report's number, or 0 if it has none.
    fn send(&mut self, bytes: &[u8]) -> Result<(), String>;
    /// The same, for feature reports.
    fn set(&mut self, bytes: &[u8]) -> Result<(), String>;
    /// The next message from the keyboard. Empty if none comes in time.
    fn hear(&mut self, wait: Duration) -> Result<Vec<u8>, String>;
}

impl Wire for HidDevice {
    fn send(&mut self, bytes: &[u8]) -> Result<(), String> {
        self.write(bytes).map(|_| ()).map_err(|e| e.to_string())
    }

    fn set(&mut self, bytes: &[u8]) -> Result<(), String> {
        self.send_feature_report(bytes).map_err(|e| e.to_string())
    }

    fn hear(&mut self, wait: Duration) -> Result<Vec<u8>, String> {
        let mut buf = vec![0; 2048];
        let n = self.read_timeout(&mut buf, wait.as_millis() as i32).map_err(|e| e.to_string())?;
        buf.truncate(n);
        Ok(buf)
    }
}

/// One value inside a report.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Field {
    /// The low half of its HID usage.
    pub usage: u16,
    /// In bits, from the start of the report, number included.
    pub at: usize,
    pub bits: usize,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Report {
    pub fields: Vec<Field>,
    /// In bytes, number included.
    pub len: usize,
}

impl Report {
    pub fn all(&self, usage: u16) -> impl Iterator<Item = &Field> {
        self.fields.iter().filter(move |f| f.usage == usage)
    }
    pub fn has(&self, usage: u16) -> bool {
        self.all(usage).next().is_some()
    }
}

/// Reads or writes a little-endian number at a bit position.
pub fn get(bytes: &[u8], f: &Field) -> u32 {
    (0..f.bits.min(32)).fold(0, |v, i| {
        let bit = f.at + i;
        let set = bytes.get(bit / 8).is_some_and(|b| b >> (bit % 8) & 1 == 1);
        v | (set as u32) << i
    })
}
pub fn put(bytes: &mut [u8], f: &Field, value: u32) {
    for i in 0..f.bits.min(32) {
        let bit = f.at + i;
        if let Some(b) = bytes.get_mut(bit / 8) {
            *b = *b & !(1 << (bit % 8)) | ((value >> i & 1) as u8) << (bit % 8);
        }
    }
}

/// The feature reports a device says it has, from its HID descriptor.
pub fn feature_reports(descriptor: &[u8]) -> HashMap<u8, Report> {
    reports(descriptor, 0xb0)
}

/// The messages a device says it takes.
pub fn output_reports(descriptor: &[u8]) -> HashMap<u8, Report> {
    reports(descriptor, 0x90)
}

fn reports(descriptor: &[u8], kind: u8) -> HashMap<u8, Report> {
    let mut out: HashMap<u8, Report> = HashMap::new();
    let mut ends: HashMap<u8, usize> = HashMap::new();
    let (mut id, mut size, mut count) = (0u8, 0usize, 0usize);
    let mut usages: Vec<u16> = Vec::new();
    let mut first = 0u16;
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
            0x08 => usages.push(value as u16),
            // From this usage up to that one.
            0x18 => first = value as u16,
            0x28 => usages.extend((first..=value as u16).take(1024)),
            k if k == kind => {
                let end = ends.entry(id).or_insert(8);
                let report = out.entry(id).or_default();
                // Real reports are far below this. The cap keeps junk from eating memory.
                for n in 0..count.min(4096) {
                    if let Some(&usage) = usages.get(n).or(usages.last()) {
                        report.fields.push(Field { usage, at: *end + n * size, bits: size });
                    }
                }
                *end = end.saturating_add(size.saturating_mul(count));
                report.len = end.div_ceil(8);
            }
            _ => {}
        }
        // Usages belong to the next main item only.
        if matches!(head & 0xfc, 0x80 | 0x90 | 0xa0 | 0xb0 | 0xc0) {
            usages.clear();
        }
        i += 1 + len;
    }
    out
}

/// Windows shows each group of reports as its own device; Linux and macOS show one for all.
#[derive(Default)]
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

pub struct Opened {
    pub usb: Usb,
    pub reports: HashMap<u8, Report>,
    /// At least one part of the device would not open.
    pub refused: bool,
}

/// Opens every matching part of a device and works out which part takes which report.
pub fn open(api: &HidApi, wanted: impl Fn(&DeviceInfo) -> bool) -> Opened {
    let mut out = Opened { usb: Usb::default(), reports: HashMap::new(), refused: false };
    let mut seen = HashSet::new();
    for info in api.device_list().filter(|i| wanted(i)) {
        if !seen.insert(info.path().to_owned()) {
            continue;
        }
        let Ok(device) = info.open_device(api) else {
            out.refused = true;
            continue;
        };
        let mut buf = vec![0; hidapi::MAX_REPORT_DESCRIPTOR_SIZE];
        let Ok(n) = device.get_report_descriptor(&mut buf) else { continue };
        let index = out.usb.devices.len();
        for (id, report) in feature_reports(&buf[..n]) {
            out.usb.route.insert(id, index);
            out.reports.insert(id, report);
        }
        out.usb.devices.push(device);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_go_in_and_come_out_at_any_bit() {
        let mut b = [0xff; 8];
        for (at, bits, v) in [(8, 16, 0x1234), (24, 8, 0xab), (35, 5, 21), (40, 16, 7)] {
            let f = Field { usage: 0, at, bits };
            put(&mut b, &f, v);
            assert_eq!(get(&b, &f), v);
        }
        assert_eq!(b[..4], [0xff, 0x34, 0x12, 0xab]);
        // Past the end is ignored.
        put(&mut b, &Field { usage: 0, at: 600, bits: 8 }, 1);
    }

    #[test]
    fn usages_can_be_given_one_by_one_or_as_a_range() {
        let one_by_one = [0x85, 4, 0x09, 0x51, 0x09, 0x52, 0x09, 0x53, 0x75, 8, 0x95, 3, 0xb1, 2];
        let range = [0x85, 4, 0x19, 0x51, 0x29, 0x53, 0x75, 8, 0x95, 3, 0xb1, 2];
        let r = feature_reports(&range);
        assert_eq!(r, feature_reports(&one_by_one));
        assert_eq!(r[&4].all(0x53).next(), Some(&Field { usage: 0x53, at: 24, bits: 8 }));
    }

    #[test]
    fn junk_does_not_crash_or_fill_memory() {
        feature_reports(&[0xfe, 0xff, 0xb7, 0xff]);
        feature_reports(&[0x19, 0, 0x2a, 0xff, 0xff, 0x19, 9, 0x29, 1, 0x95, 1, 0xb1, 2]);
        let r = feature_reports(&[0x09, 1, 0x77, 0xff, 0xff, 0xff, 0xff, 0x97, 0xff, 0xff, 0xff, 0xff, 0xb1, 2, 0xb1, 2]);
        assert!(r[&0].fields.len() <= 8192);
    }
}
