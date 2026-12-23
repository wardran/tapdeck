//! Razer keyboards, through the Chroma service that comes with Razer Synapse.
//! Uses Razer's published REST interface.

use std::time::{Duration, Instant};

use serde_json::{json, Value};

use super::{http::Local, Board, Frame, KEYS, RESTING};

const PORT: u16 = 54235;
const ROWS: usize = 6;
const COLUMNS: usize = 22;

/// Row and column of each of `KEYS`, from RzChromaSDKTypes.h (RZKEY_...).
#[rustfmt::skip]
const PLACE: [u16; KEYS.len()] = [
    0x0001, 0x0102, 0x0103, 0x0104, 0x0105, 0x0106, 0x0107, 0x0108, 0x0109, 0x010a, 0x010b, 0x010c, 0x010d, 0x010e,
    0x0201, 0x0202, 0x0203, 0x0204, 0x0205, 0x0206, 0x0207, 0x0208, 0x0209, 0x020a, 0x020b, 0x020c, 0x020d, 0x020e,
    0x0301, 0x0302, 0x0303, 0x0304, 0x0305, 0x0306, 0x0307, 0x0308, 0x0309, 0x030a, 0x030b, 0x030c, 0x030e,
    0x0401, 0x0403, 0x0404, 0x0405, 0x0406, 0x0407, 0x0408, 0x0409, 0x040a, 0x040b, 0x040c, 0x040e,
    0x0501, 0x0502, 0x0503, 0x0507, 0x050b, 0x050c, 0x050d, 0x050e,
];
/// Synapse drops an app it hasn't heard this from for 15 seconds.
const HEARTBEAT: Duration = Duration::from_secs(1);

pub struct Razer {
    http: Local,
    path: String,
    last: Option<Value>,
    beat: Instant,
}

impl Razer {
    pub fn connect() -> Result<Self, String> {
        Self::at(PORT)
    }

    fn at(port: u16) -> Result<Self, String> {
        let hello = json!({
            "title": "Tapdeck",
            "description": "Turns your keyboard into a launchpad",
            "author": { "name": "Tapdeck", "contact": "https://tapdeck.invalid" },
            "device_supported": ["keyboard"],
            "category": "application",
        });
        let (_, reply) = Local::new(port)
            .call("POST", "/razer/chromasdk", Some(&hello))
            .map_err(|_| "Razer's lighting service isn't running. Open Razer Synapse, with Chroma Connect turned on.")?;
        let (port, path) = reply["uri"].as_str().and_then(local).ok_or("Razer Synapse didn't let Tapdeck use the lights.")?;
        Ok(Self { http: Local::new(port), path, last: None, beat: Instant::now() })
    }

    fn put(&mut self, what: &str, body: Option<&Value>) -> Result<(), String> {
        let path = format!("{}/{what}", self.path);
        match self.http.call("PUT", &path, body) {
            Ok((200, _)) => Ok(()),
            _ => Err("Razer Synapse stopped answering.".into()),
        }
    }

    fn heartbeat(&mut self) -> Result<(), String> {
        self.beat = Instant::now();
        self.put("heartbeat", None)
    }
}

/// Port and path of the session address, which must be on this computer.
fn local(uri: &str) -> Option<(u16, String)> {
    let rest = uri.strip_prefix("http://")?;
    let (host, path) = rest.split_once('/').unwrap_or((rest, ""));
    let (name, port) = host.split_once(':')?;
    (name == "localhost" || name == "127.0.0.1").then_some(())?;
    Some((port.parse().ok()?, format!("/{}", path.trim_end_matches('/'))))
}

fn effect(frame: &Frame) -> Value {
    let colour = |key: usize| frame[key * 3] as u32 | (frame[key * 3 + 1] as u32) << 8 | (frame[key * 3 + 2] as u32) << 16;
    let mut grid = [[colour(RESTING); COLUMNS]; ROWS];
    for (key, at) in PLACE.iter().enumerate() {
        grid[(at >> 8) as usize][(at & 0xff) as usize] = colour(key);
    }
    json!({ "effect": "CHROMA_CUSTOM", "param": grid.map(|r| r.to_vec()).to_vec() })
}

impl Board for Razer {
    fn name(&self) -> String {
        "Razer keyboard (through Synapse)".into()
    }

    fn pace(&self) -> Duration {
        Duration::from_millis(50)
    }

    fn show(&mut self, frame: &Frame) -> Result<(), String> {
        let e = effect(frame);
        self.put("keyboard", Some(&e))?;
        self.last = Some(e);
        // Someone can play for minutes without a quiet moment.
        if self.beat.elapsed() >= HEARTBEAT {
            self.heartbeat()?;
        }
        Ok(())
    }

    /// Synapse can miss the first picture while it is still getting ready, so the
    /// current one goes along.
    fn idle(&mut self) -> Result<(), String> {
        self.heartbeat()?;
        match self.last.clone() {
            Some(e) => self.put("keyboard", Some(&e)),
            None => Ok(()),
        }
    }

    fn finish(&mut self) -> Result<(), String> {
        self.http.call("DELETE", &self.path, None).map(|_| ())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::keylights::http::stub;
    use std::{collections::HashSet, sync::OnceLock};

    #[test]
    fn speaks_the_way_razer_describes() {
        static AT: OnceLock<u16> = OnceLock::new();
        let (port, seen) = stub::serve(|_, p| {
            stub::ok(&if p == "/razer/chromasdk" {
                format!("{{\"sessionid\":1,\"uri\":\"http://localhost:{}/chromasdk\"}}", AT.get().unwrap())
            } else {
                "{\"result\":0}".into()
            })
        });
        AT.set(port).unwrap();
        let mut k = Razer::at(port).unwrap();
        let (m, p, hello) = seen.recv().unwrap();
        assert_eq!((m.as_str(), p.as_str()), ("POST", "/razer/chromasdk"));
        assert_eq!(hello["device_supported"][0], "keyboard");

        let mut frame = [0; super::super::FRAME];
        let g = KEYS.iter().position(|k| *k == "KeyG").unwrap();
        frame[g * 3..g * 3 + 3].copy_from_slice(&[1, 2, 3]);
        k.show(&frame).unwrap();
        let (m, p, e) = seen.recv().unwrap();
        assert_eq!((m.as_str(), p.as_str()), ("PUT", "/chromasdk/keyboard"));
        assert_eq!(e["param"].as_array().unwrap().len(), 6);
        assert!(e["param"].as_array().unwrap().iter().all(|r| r.as_array().unwrap().len() == 22));
        assert_eq!(e["param"][3][6], 0x030201, "G sits at 0x0306, blue first");

        k.idle().unwrap();
        assert_eq!(seen.recv().unwrap().1, "/chromasdk/heartbeat");
        assert_eq!(seen.recv().unwrap().2, e);
        k.finish().unwrap();
        assert_eq!(seen.recv().unwrap().0, "DELETE");
        assert_eq!(PLACE.iter().collect::<HashSet<_>>().len(), KEYS.len());
    }

    #[test]
    fn stays_connected_while_the_lights_never_rest() {
        static AT: OnceLock<u16> = OnceLock::new();
        let (port, seen) = stub::serve(|_, _| stub::ok(&format!("{{\"result\":0,\"uri\":\"http://localhost:{}/chromasdk\"}}", AT.get().unwrap())));
        AT.set(port).unwrap();
        let mut k = Razer::at(port).unwrap();
        for i in 0..24 {
            k.show(&[i; super::super::FRAME]).unwrap();
            std::thread::sleep(Duration::from_millis(100));
        }
        assert_eq!(seen.try_iter().filter(|(_, p, _)| p == "/chromasdk/heartbeat").count(), 2);
    }

    #[test]
    fn only_follows_addresses_on_this_computer() {
        assert_eq!(local("http://localhost:58943/chromasdk"), Some((58943, "/chromasdk".into())));
        for bad in ["http://example.com:80/x", "https://localhost:1/x", "http://localhost.evil:1/x", "http://localhost/x", ""] {
            assert_eq!(local(bad), None, "{bad}");
        }
    }
}
