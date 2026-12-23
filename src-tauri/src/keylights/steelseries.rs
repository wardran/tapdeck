//! SteelSeries keyboards, through GameSense, part of SteelSeries GG.
//! Uses SteelSeries' published interface. Each key gets its own rule, named by
//! its USB code, so the right key lights on every model.

use std::{fs, path::PathBuf, time::Duration};

use serde_json::{json, Map, Value};

use super::{http::Local, Board, Frame, KEYS, USB_CODE};

const GAME: &str = "TAPDECK";
const EVENT: &str = "LIGHTS";

pub struct SteelSeries {
    http: Local,
    last: Option<Value>,
}

/// SteelSeries GG writes its address here while it runs.
fn address_file() -> PathBuf {
    let base = if cfg!(target_os = "macos") {
        PathBuf::from("/Library/Application Support")
    } else {
        PathBuf::from(std::env::var_os("PROGRAMDATA").unwrap_or_else(|| "C:/ProgramData".into())).join("SteelSeries")
    };
    base.join("SteelSeries Engine 3").join("coreProps.json")
}

fn port_in(text: &str) -> Option<u16> {
    let v: Value = serde_json::from_str(text).ok()?;
    let (host, port) = v["address"].as_str()?.rsplit_once(':')?;
    (host == "127.0.0.1" || host == "localhost").then_some(())?;
    port.parse().ok()
}

fn slot(key: usize) -> String {
    format!("key-{}", USB_CODE[key])
}

impl SteelSeries {
    pub fn connect() -> Result<Self, String> {
        const CLOSED: &str = "SteelSeries GG isn't running. Open it and try again.";
        let text = fs::read_to_string(address_file()).map_err(|_| CLOSED)?;
        Self::at(port_in(&text).ok_or(CLOSED)?).map_err(|e| if e.is_empty() { CLOSED.into() } else { e })
    }

    fn at(port: u16) -> Result<Self, String> {
        let mut me = Self { http: Local::new(port), last: None };
        me.post("game_metadata", &json!({ "game": GAME, "game_display_name": "Tapdeck", "developer": "Tapdeck" }))?;
        let handlers: Vec<_> = (0..KEYS.len())
            .filter(|k| USB_CODE[*k] != 0)
            .map(|k| {
                json!({
                    "device-type": "rgb-per-key-zones",
                    "custom-zone-keys": [USB_CODE[k]],
                    "mode": "context-color",
                    "context-frame-key": slot(k),
                })
            })
            .collect();
        me.post("bind_game_event", &json!({ "game": GAME, "event": EVENT, "value_optional": true, "handlers": handlers }))?;
        Ok(me)
    }

    fn post(&mut self, what: &str, body: &Value) -> Result<(), String> {
        match self.http.call("POST", &format!("/{what}"), Some(body)) {
            Ok((200, _)) => Ok(()),
            Ok((code, _)) => Err(format!("SteelSeries GG refused the lights (code {code}). Update it and try again.")),
            Err(_) => Err("SteelSeries GG stopped answering.".into()),
        }
    }
}

impl Board for SteelSeries {
    fn name(&self) -> String {
        "SteelSeries keyboard (through SteelSeries GG)".into()
    }

    fn pace(&self) -> Duration {
        Duration::from_millis(50)
    }

    fn show(&mut self, frame: &Frame) -> Result<(), String> {
        let colours: Map<String, Value> = (0..KEYS.len())
            .filter(|k| USB_CODE[*k] != 0)
            .map(|k| (slot(k), json!({ "red": frame[k * 3], "green": frame[k * 3 + 1], "blue": frame[k * 3 + 2] })))
            .collect();
        let event = json!({ "game": GAME, "event": EVENT, "data": { "frame": colours } });
        self.post("game_event", &event)?;
        self.last = Some(event);
        Ok(())
    }

    fn idle(&mut self) -> Result<(), String> {
        match self.last.clone() {
            Some(e) => self.post("game_event", &e),
            None => self.post("game_heartbeat", &json!({ "game": GAME })),
        }
    }

    fn finish(&mut self) -> Result<(), String> {
        self.post("stop_game", &json!({ "game": GAME }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::keylights::http::stub;

    #[test]
    fn gives_every_key_its_own_colour() {
        let (port, seen) = stub::serve(|_, _| stub::ok("{}"));
        let mut k = SteelSeries::at(port).unwrap();
        assert_eq!(seen.recv().unwrap().1, "/game_metadata");
        let (_, p, bind) = seen.recv().unwrap();
        assert_eq!(p, "/bind_game_event");
        assert_eq!(bind["handlers"].as_array().unwrap().len(), 60);
        assert_eq!(bind["value_optional"], true);

        let mut frame = [0; super::super::FRAME];
        let g = KEYS.iter().position(|k| *k == "KeyG").unwrap();
        frame[g * 3..g * 3 + 3].copy_from_slice(&[1, 2, 3]);
        k.show(&frame).unwrap();
        let (_, p, e) = seen.recv().unwrap();
        assert_eq!(p, "/game_event");
        // G types USB code 10. Its rule and its colour must use the same name.
        let rule = bind["handlers"].as_array().unwrap().iter().find(|h| h["custom-zone-keys"][0] == 10).unwrap();
        let name = rule["context-frame-key"].as_str().unwrap();
        assert_eq!(e["data"]["frame"][name], json!({ "red": 1, "green": 2, "blue": 3 }));

        k.idle().unwrap();
        assert_eq!(seen.recv().unwrap().2, e);
        k.finish().unwrap();
        assert_eq!(seen.recv().unwrap().1, "/stop_game");
    }

    #[test]
    fn finds_the_address() {
        assert_eq!(port_in(r#"{"address":"127.0.0.1:51248"}"#), Some(51248));
        assert_eq!(port_in(r#"{"address":"10.0.0.9:51248"}"#), None);
        assert_eq!(port_in("nope"), None);
    }

    #[test]
    fn says_so_when_refused() {
        let (port, _seen) = stub::serve(|_, _| "HTTP/1.1 400 Bad\r\nContent-Length: 0\r\n\r\n".into());
        assert!(SteelSeries::at(port).err().unwrap().contains("400"));
    }
}
