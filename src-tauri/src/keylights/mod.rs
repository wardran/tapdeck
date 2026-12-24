//! Sends the on-screen lights to a real keyboard.
//!
//! The webview hands over one colour per key. A thread passes the newest one on
//! about 30 times a second, so a slow keyboard can never hold up the music.
//!
//! Some keyboards are lit straight over USB: a few from Redragon, Wooting's, Keychron's,
//! those with Vial, and any that follows the open lighting standard. The others go
//! through an app that knows its keyboards: OpenRGB, Razer Synapse or SteelSeries GG.

mod hid;
mod http;
mod lamparray;
mod openrgb;
mod qmk;
mod razer;
mod redragon;
mod steelseries;
mod wooting;

use std::{
    path::PathBuf,
    sync::{Arc, Condvar, Mutex},
    thread::JoinHandle,
    time::{Duration, Instant},
};

use hidapi::HidApi;
use serde::{Deserialize, Serialize};

/// The keys a frame has a colour for, as browser key codes. `KEYS` in
/// `src/lib/keylights.svelte.ts` must list the same ones in the same order.
#[rustfmt::skip]
pub const KEYS: [&str; 61] = [
    "Escape", "Digit1", "Digit2", "Digit3", "Digit4", "Digit5", "Digit6", "Digit7", "Digit8",
    "Digit9", "Digit0", "Minus", "Equal", "Backspace",
    "Tab", "KeyQ", "KeyW", "KeyE", "KeyR", "KeyT", "KeyY", "KeyU", "KeyI", "KeyO", "KeyP",
    "BracketLeft", "BracketRight", "Backslash",
    "CapsLock", "KeyA", "KeyS", "KeyD", "KeyF", "KeyG", "KeyH", "KeyJ", "KeyK", "KeyL",
    "Semicolon", "Quote", "Enter",
    "ShiftLeft", "KeyZ", "KeyX", "KeyC", "KeyV", "KeyB", "KeyN", "KeyM", "Comma", "Period",
    "Slash", "ShiftRight",
    "ControlLeft", "MetaLeft", "AltLeft", "Space", "AltRight", "Fn", "ContextMenu", "ControlRight",
];
/// The standard USB code each of `KEYS` types. Fn has none.
#[rustfmt::skip]
const USB_CODE: [u8; KEYS.len()] = [
    41, 30, 31, 32, 33, 34, 35, 36, 37, 38, 39, 45, 46, 42,
    43, 20, 26, 8, 21, 23, 28, 24, 12, 18, 19, 47, 48, 49,
    57, 4, 22, 7, 9, 10, 11, 13, 14, 15, 51, 52, 40,
    225, 29, 27, 6, 25, 5, 17, 16, 54, 55, 56, 229,
    224, 227, 226, 44, 230, 0, 101, 228,
];
pub const FRAME: usize = KEYS.len() * 3;
/// Caps Lock, among `KEYS`. Tapdeck never plays on it, so it carries the resting
/// light, for F keys, arrows and whatever else a keyboard has.
pub const RESTING: usize = 28;

/// Red, green and blue for each of `KEYS`.
pub type Frame = [u8; FRAME];

/// A keyboard that can show frames.
pub trait Board: Send {
    fn name(&self) -> String;
    /// The shortest time between frames.
    fn pace(&self) -> Duration {
        FRAME_TIME
    }
    fn show(&mut self, frame: &Frame) -> Result<(), String>;
    /// Whether an error can mean that the lights made the keyboard itself restart.
    fn fragile(&self) -> bool {
        false
    }
    /// Called about once a second while nothing changes.
    fn idle(&mut self) -> Result<(), String> {
        Ok(())
    }
    /// Gives the keyboard its own lighting back.
    fn finish(&mut self) -> Result<(), String>;
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Phase {
    Off,
    Looking,
    On,
    Failed,
}

#[derive(Clone, Debug, Serialize)]
pub struct Status {
    phase: Phase,
    /// The keyboard's name, once found.
    device: String,
    /// What went wrong, in words for the user.
    message: String,
    /// Frames sent in the last second.
    rate: u32,
}

impl Status {
    fn new(phase: Phase) -> Self {
        Self { phase, device: String::new(), message: String::new(), rate: 0 }
    }
}

struct Shared {
    frame: Option<Frame>,
    fresh: bool,
    stop: bool,
    status: Status,
}

type Link = Arc<(Mutex<Shared>, Condvar)>;

const FRAME_TIME: Duration = Duration::from_millis(33);

pub struct KeyLights {
    link: Link,
    thread: Mutex<Option<JoinHandle<()>>>,
}

impl Default for KeyLights {
    fn default() -> Self {
        let shared = Shared { frame: None, fresh: false, stop: true, status: Status::new(Phase::Off) };
        Self { link: Arc::new((Mutex::new(shared), Condvar::new())), thread: Mutex::new(None) }
    }
}

impl KeyLights {
    /// `find` returns the keyboard, or a sentence on why there is none.
    pub fn start<F>(&self, find: F)
    where
        F: FnMut() -> Result<Box<dyn Board>, String> + Send + 'static,
    {
        self.stop();
        {
            let mut s = self.link.0.lock().unwrap();
            s.stop = false;
            s.status = Status::new(Phase::Looking);
        }
        let link = self.link.clone();
        *self.thread.lock().unwrap() = Some(std::thread::spawn(move || run(link, find)));
    }

    /// Returns once the keyboard has its own lighting back.
    pub fn stop(&self) {
        let thread = self.thread.lock().unwrap().take();
        let (lock, bell) = &*self.link;
        lock.lock().unwrap().stop = true;
        bell.notify_all();
        if let Some(t) = thread {
            let _ = t.join();
        }
        let mut s = lock.lock().unwrap();
        s.fresh = false;
        s.status = Status::new(Phase::Off);
    }

    pub fn frame(&self, bytes: &[u8]) -> Result<(), String> {
        let frame: Frame = bytes.try_into().map_err(|_| format!("a frame is {FRAME} bytes"))?;
        let (lock, bell) = &*self.link;
        let mut s = lock.lock().unwrap();
        s.frame = Some(frame);
        s.fresh = true;
        bell.notify_all();
        Ok(())
    }

    pub fn status(&self) -> Status {
        self.link.0.lock().unwrap().status.clone()
    }
}

/// Waits up to `time`. True means it is time to stop.
fn pause(link: &Link, time: Duration) -> bool {
    let until = Instant::now() + time;
    let mut s = link.0.lock().unwrap();
    while !s.stop {
        let left = until.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return false;
        }
        s = link.1.wait_timeout(s, left).unwrap().0;
    }
    true
}

fn run<F: FnMut() -> Result<Box<dyn Board>, String>>(link: Link, mut find: F) {
    let set = |f: &dyn Fn(&mut Status)| f(&mut link.0.lock().unwrap().status);
    let mut lost: Vec<Instant> = Vec::new();
    loop {
        let mut board = match find() {
            Ok(b) => b,
            Err(message) => {
                set(&|s| *s = Status { message: message.clone(), ..Status::new(Phase::Looking) });
                if pause(&link, Duration::from_secs(2)) {
                    return;
                }
                continue;
            }
        };
        let name = board.name();
        set(&|s| *s = Status { device: name.clone(), ..Status::new(Phase::On) });
        // A keyboard that was just plugged in needs the current picture, not the next change.
        {
            let mut s = link.0.lock().unwrap();
            s.fresh = s.frame.is_some();
        }

        match stream(&link, board.as_mut()) {
            None => {
                let _ = board.finish();
                return;
            }
            Some(problem) => {
                // Some Redragons are said to restart when they dislike a frame. Trying again
                // and again would leave the user unable to type, so give up quickly.
                // An app that closes or looks for devices does no harm, so wait for that one.
                lost.retain(|t| t.elapsed() < Duration::from_secs(60));
                let fragile = board.fragile();
                if fragile {
                    lost.push(Instant::now());
                }
                drop(board);
                if lost.len() >= 3 {
                    set(&|s| {
                        *s = Status {
                            device: name.clone(),
                            message: format!("The keyboard kept dropping out, so its lights were switched off. {problem}"),
                            ..Status::new(Phase::Failed)
                        }
                    });
                    return;
                }
                set(&|s| *s = Status { message: problem.clone(), ..Status::new(Phase::Looking) });
                if pause(&link, Duration::from_millis(if fragile { 1500 } else { 300 })) {
                    return;
                }
            }
        }
    }
}

/// Sends frames until told to stop (None) or something breaks (the reason).
fn stream(link: &Link, board: &mut dyn Board) -> Option<String> {
    const QUIET: Duration = Duration::from_millis(900);
    let (lock, bell) = &**link;
    let pace = board.pace();
    let mut shown: Option<Frame> = None;
    let mut sent: Vec<Instant> = Vec::new();
    let mut spoke = Instant::now();
    loop {
        let frame = {
            let mut s = lock.lock().unwrap();
            while !s.fresh && !s.stop && spoke.elapsed() < QUIET {
                s = bell.wait_timeout(s, QUIET.saturating_sub(spoke.elapsed())).unwrap().0;
            }
            if s.stop {
                return None;
            }
            s.fresh = false;
            s.frame
        };
        let started = Instant::now();
        let new = frame.filter(|f| shown.as_ref() != Some(f));
        let result = match &new {
            Some(f) => board.show(f),
            None if spoke.elapsed() >= QUIET => board.idle(),
            None => Ok(()),
        };
        if let Err(e) = result {
            return Some(e);
        }
        if new.is_some() || spoke.elapsed() >= QUIET {
            spoke = Instant::now();
        }
        if new.is_some() {
            shown = new;
            sent.push(Instant::now());
        }
        sent.retain(|t| t.elapsed() < Duration::from_secs(1));
        lock.lock().unwrap().status.rate = sent.len() as u32;
        if pause(link, pace.saturating_sub(started.elapsed())) {
            return None;
        }
    }
}

/// How to reach the keyboard, as picked in Settings.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Route {
    Auto,
    Redragon,
    Wooting,
    Keychron,
    Vial,
    Standard,
    Razer,
    SteelSeries,
    OpenRgb,
}

const RAZER: u16 = 0x1532;
const STEELSERIES: u16 = 0x1038;

type Found = Result<Box<dyn Board>, String>;

/// Looks for a keyboard. `saved` is where a Redragon's own lighting is kept safe.
pub fn finder(route: Route, saved: PathBuf) -> impl FnMut() -> Found + Send {
    move || {
        let api = HidApi::new().map_err(|e| format!("USB devices can't be read ({e})."))?;
        let maker = |id: u16| api.device_list().any(|d| d.vendor_id() == id);
        let redragon = || -> Option<Found> { redragon::find(&api, &saved).map(|k| k.map(|k| Box::new(k) as _)).transpose() };
        let wooting = || -> Option<Found> { wooting::find(&api).map(|k| k.map(|k| Box::new(k) as _)).transpose() };
        let keychron = || -> Option<Found> { qmk::keychron(&api).map(|k| k.map(|k| Box::new(k) as _)).transpose() };
        let vial = || -> Option<Found> { qmk::vial(&api).map(|k| k.map(|k| Box::new(k) as _)).transpose() };
        let standard = || -> Option<Found> { lamparray::find(&api).map(|k| k.map(|k| Box::new(k) as _)).transpose() };
        let razer = || -> Found { Ok(Box::new(razer::Razer::connect()?)) };
        let steelseries = || -> Found { Ok(Box::new(steelseries::SteelSeries::connect()?)) };
        let openrgb = || -> Found { Ok(Box::new(openrgb::OpenRgb::connect(openrgb::ADDRESS)?)) };
        match route {
            Route::Redragon => redragon().unwrap_or_else(|| Err("No supported Redragon keyboard is plugged in.".into())),
            Route::Wooting => wooting().unwrap_or_else(|| Err("No Wooting keyboard is plugged in.".into())),
            Route::Keychron => keychron().unwrap_or_else(|| Err("No Keychron or Lemokey with QMK is plugged in with its cable.".into())),
            Route::Vial => vial().unwrap_or_else(|| Err("No keyboard with Vial is plugged in with its cable.".into())),
            Route::Standard => standard().unwrap_or_else(|| {
                Err("No plugged-in keyboard offers the open lighting standard. On Windows, the ones that do are listed in Settings, under Personalisation, then Dynamic Lighting.".into())
            }),
            Route::Razer => razer(),
            Route::SteelSeries => steelseries(),
            Route::OpenRgb => openrgb(),
            Route::Auto => {
                // OpenRGB only answers when someone started its server, so that comes before guessing.
                let mut problem = None;
                // Most people don't have it running, so only a keyboard it can't light is worth a word.
                let openrgb = || Some(openrgb()).filter(|f| !matches!(f, Err(e) if !e.starts_with(openrgb::NOT_LIVE)));
                for look in [&redragon as &dyn Fn() -> Option<Found>, &wooting, &keychron, &vial, &openrgb, &standard] {
                    match look() {
                        Some(Ok(k)) => return Ok(k),
                        Some(Err(e)) => problem = problem.or(Some(e)),
                        None => {}
                    }
                }
                for (id, connect) in [(STEELSERIES, &steelseries as &dyn Fn() -> Found), (RAZER, &razer)] {
                    if maker(id) {
                        match connect() {
                            Ok(k) => return Ok(k),
                            Err(e) => problem = problem.or(Some(e)),
                        }
                    }
                }
                Err(problem.unwrap_or_else(|| "No keyboard with lights found yet. Pick yours in the list to see what it needs.".into()))
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Default)]
    struct Log {
        frames: Vec<Frame>,
        finished: usize,
    }
    struct Fake {
        log: Arc<Mutex<Log>>,
        fail_after: Option<usize>,
        delay: Duration,
        fragile: bool,
    }
    impl Board for Fake {
        fn name(&self) -> String {
            "Fake".into()
        }
        fn fragile(&self) -> bool {
            self.fragile
        }
        fn show(&mut self, frame: &Frame) -> Result<(), String> {
            std::thread::sleep(self.delay);
            let mut log = self.log.lock().unwrap();
            log.frames.push(*frame);
            match self.fail_after {
                Some(0) => Err("gone".into()),
                Some(n) => {
                    self.fail_after = Some(n - 1);
                    Ok(())
                }
                None => Ok(()),
            }
        }
        fn finish(&mut self) -> Result<(), String> {
            self.log.lock().unwrap().finished += 1;
            Ok(())
        }
    }

    fn lights(delay: u64) -> (KeyLights, Arc<Mutex<Log>>) {
        let log = Arc::new(Mutex::new(Log::default()));
        let l = KeyLights::default();
        let shared = log.clone();
        l.start(move || Ok(Box::new(Fake { log: shared.clone(), fail_after: None, delay: Duration::from_millis(delay), fragile: true })));
        (l, log)
    }

    #[test]
    fn codes_are_right() {
        let code = |k: &str| USB_CODE[KEYS.iter().position(|x| *x == k).unwrap()];
        for (i, c) in ('A'..='Z').enumerate() {
            assert_eq!(code(&format!("Key{c}")), 4 + i as u8);
        }
        for (i, c) in "1234567890".chars().enumerate() {
            assert_eq!(code(&format!("Digit{c}")), 30 + i as u8);
        }
        assert_eq!((code("Enter"), code("Space"), code("Fn")), (40, 44, 0));
        assert_eq!(USB_CODE.iter().collect::<std::collections::HashSet<_>>().len(), KEYS.len());
    }

    #[test]
    fn a_quiet_keyboard_hears_from_us_every_second() {
        struct Counts(Arc<Mutex<usize>>);
        impl Board for Counts {
            fn name(&self) -> String {
                String::new()
            }
            fn show(&mut self, _: &Frame) -> Result<(), String> {
                Ok(())
            }
            fn idle(&mut self) -> Result<(), String> {
                *self.0.lock().unwrap() += 1;
                Ok(())
            }
            fn finish(&mut self) -> Result<(), String> {
                Ok(())
            }
        }
        let n = Arc::new(Mutex::new(0));
        let l = KeyLights::default();
        let c = n.clone();
        l.start(move || Ok(Box::new(Counts(c.clone()))));
        for _ in 0..60 {
            l.frame(&[7; FRAME]).unwrap();
            std::thread::sleep(Duration::from_millis(50));
        }
        l.stop();
        assert!((2..=3).contains(&*n.lock().unwrap()));
    }

    #[test]
    fn a_slow_keyboard_gets_the_newest_frame_and_never_holds_up_the_app() {
        let (l, log) = lights(60);
        let started = Instant::now();
        for i in 0..200u8 {
            l.frame(&[i; FRAME]).unwrap();
            std::thread::sleep(Duration::from_millis(1));
        }
        assert!(started.elapsed() < Duration::from_millis(600), "sending frames blocked");
        std::thread::sleep(Duration::from_millis(250));
        l.stop();
        let log = log.lock().unwrap();
        assert!(log.frames.len() < 12, "{} frames", log.frames.len());
        assert_eq!(log.frames.last().unwrap()[0], 199);
        assert_eq!(log.finished, 1);
    }

    #[test]
    fn repeats_are_not_sent_and_the_rate_is_capped() {
        let (l, log) = lights(0);
        for i in 0..100u8 {
            l.frame(&[i / 50; FRAME]).unwrap();
            std::thread::sleep(Duration::from_millis(2));
        }
        l.stop();
        assert_eq!(log.lock().unwrap().frames.len(), 2);

        let (l, log) = lights(0);
        for i in 0..200u8 {
            l.frame(&[i; FRAME]).unwrap();
            std::thread::sleep(Duration::from_millis(5));
        }
        l.stop();
        let n = log.lock().unwrap().frames.len();
        assert!((20..=33).contains(&n), "{n} frames in a second");
    }

    #[test]
    fn a_keyboard_that_keeps_dropping_out_is_left_alone() {
        let log = Arc::new(Mutex::new(Log::default()));
        let l = KeyLights::default();
        let shared = log.clone();
        l.start(move || Ok(Box::new(Fake { log: shared.clone(), fail_after: Some(0), delay: Duration::ZERO, fragile: true })));
        for i in 0..80u8 {
            l.frame(&[i; FRAME]).unwrap();
            std::thread::sleep(Duration::from_millis(50));
        }
        assert_eq!(l.status().phase, Phase::Failed);
        assert_eq!(log.lock().unwrap().frames.len(), 3);
        l.stop();
        assert_eq!(l.status().phase, Phase::Off);
    }

    #[test]
    fn an_app_that_comes_and_goes_is_waited_for() {
        let log = Arc::new(Mutex::new(Log::default()));
        let l = KeyLights::default();
        let shared = log.clone();
        l.start(move || Ok(Box::new(Fake { log: shared.clone(), fail_after: Some(0), delay: Duration::ZERO, fragile: false })));
        for i in 0..100u8 {
            l.frame(&[i; FRAME]).unwrap();
            std::thread::sleep(Duration::from_millis(50));
        }
        assert_ne!(l.status().phase, Phase::Failed);
        assert!(log.lock().unwrap().frames.len() > 3);
        l.stop();
    }
}
