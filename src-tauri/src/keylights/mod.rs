//! Sends the on-screen lights to a real keyboard.
//!
//! The webview hands over one colour per key. A thread passes the newest one on
//! about 30 times a second, so a slow keyboard can never hold up the music.
//!
//! Two ways out: straight to a Redragon K617 over USB, or through OpenRGB, a
//! separate app that knows hundreds of keyboards.

pub mod k617;
pub mod openrgb;

use std::{
    path::PathBuf,
    sync::{Arc, Condvar, Mutex},
    thread::JoinHandle,
    time::{Duration, Instant},
};

use serde::Serialize;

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
pub const FRAME: usize = KEYS.len() * 3;

/// Red, green and blue for each of `KEYS`.
pub type Frame = [u8; FRAME];

/// A keyboard that can show frames.
pub trait Board: Send {
    fn name(&self) -> String;
    fn show(&mut self, frame: &Frame) -> Result<(), String>;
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
                drop(board);
                // Some K617s are said to restart when they dislike a frame. Trying again
                // and again would leave the user unable to type, so give up quickly.
                lost.retain(|t| t.elapsed() < Duration::from_secs(60));
                lost.push(Instant::now());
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
                if pause(&link, Duration::from_millis(1500)) {
                    return;
                }
            }
        }
    }
}

/// Sends frames until told to stop (None) or something breaks (the reason).
fn stream(link: &Link, board: &mut dyn Board) -> Option<String> {
    let (lock, bell) = &**link;
    let mut shown: Option<Frame> = None;
    let mut sent: Vec<Instant> = Vec::new();
    loop {
        let frame = {
            let mut s = lock.lock().unwrap();
            while !s.fresh && !s.stop {
                s = bell.wait_timeout(s, Duration::from_millis(500)).unwrap().0;
                sent.retain(|t| t.elapsed() < Duration::from_secs(1));
                s.status.rate = sent.len() as u32;
            }
            if s.stop {
                return None;
            }
            s.fresh = false;
            s.frame
        };
        let started = Instant::now();
        if let Some(f) = frame.filter(|f| shown.as_ref() != Some(f)) {
            if let Err(e) = board.show(&f) {
                return Some(e);
            }
            shown = Some(f);
            sent.retain(|t| t.elapsed() < Duration::from_secs(1));
            sent.push(Instant::now());
            lock.lock().unwrap().status.rate = sent.len() as u32;
        }
        if pause(link, FRAME_TIME.saturating_sub(started.elapsed())) {
            return None;
        }
    }
}

/// Your K617 if it is plugged in, any keyboard OpenRGB knows otherwise.
pub fn find_any(saved: PathBuf) -> impl FnMut() -> Result<Box<dyn Board>, String> + Send {
    move || match k617::find(&saved) {
        Ok(Some(k)) => Ok(Box::new(k)),
        Ok(None) => match openrgb::OpenRgb::connect(openrgb::ADDRESS) {
            Ok(o) => Ok(Box::new(o)),
            Err(e) => Err(e),
        },
        Err(e) => Err(e),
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
    }
    impl Board for Fake {
        fn name(&self) -> String {
            "Fake".into()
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
        l.start(move || Ok(Box::new(Fake { log: shared.clone(), fail_after: None, delay: Duration::from_millis(delay) })));
        (l, log)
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
        l.start(move || Ok(Box::new(Fake { log: shared.clone(), fail_after: Some(0), delay: Duration::ZERO })));
        for i in 0..80u8 {
            l.frame(&[i; FRAME]).unwrap();
            std::thread::sleep(Duration::from_millis(50));
        }
        assert_eq!(l.status().phase, Phase::Failed);
        assert_eq!(log.lock().unwrap().frames.len(), 3);
        l.stop();
        assert_eq!(l.status().phase, Phase::Off);
    }
}
