//! Finds, downloads and installs new versions of Tapdeck.
//!
//! GitHub Actions publishes a release for every new version. This asks GitHub
//! for the latest one, downloads its installer, and runs it only if it is byte
//! for byte the file GitHub lists. The installer then swaps the app and opens it.

use std::{
    fs,
    io::{Read, Write},
    path::{Path, PathBuf},
    sync::Mutex,
    time::Duration,
};

use serde::Serialize;
use serde_json::Value;
use sha2::{Digest, Sha256};

const LATEST: &str = "https://api.github.com/repos/wardran/tapdeck/releases/latest";
const FILES: &str = "https://github.com/wardran/tapdeck/releases/download/";
/// Far above any real installer.
const MOST: u64 = 400 << 20;

/// What the window shows about a new version.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Update {
    pub version: String,
    pub notes: String,
}

#[derive(Clone, Debug, PartialEq)]
struct Found {
    update: Update,
    url: String,
    size: u64,
    sha256: String,
}

#[derive(Default)]
pub struct Updates {
    found: Mutex<Option<Found>>,
    ready: Mutex<Option<(PathBuf, String)>>,
}

/// Where to look. Only test builds can be pointed somewhere else.
fn source() -> (String, String) {
    #[cfg(any(debug_assertions, feature = "test-updates"))]
    if let Ok(base) = std::env::var("TAPDECK_TEST_UPDATES") {
        return (format!("{base}/latest"), format!("{base}/"));
    }
    (LATEST.into(), FILES.into())
}

/// Updating itself needs the Windows installer.
pub fn supported() -> bool {
    cfg!(windows) || source().0 != LATEST
}

fn parts(version: &str) -> Option<[u32; 3]> {
    let mut out = [0; 3];
    let mut it = version.split('.');
    for v in &mut out {
        let part = it.next()?;
        // `parse` alone would also take "+1".
        *v = part.bytes().all(|b| b.is_ascii_digit()).then(|| part.parse().ok())??;
    }
    it.next().is_none().then_some(out)
}

/// The installer in a release, if the release is newer than `current`.
fn read_release(json: &Value, current: &str, files: &str) -> Result<Option<Found>, String> {
    let odd = || "The latest release on GitHub is not one Tapdeck can read.".to_string();
    let version = json["tag_name"].as_str().ok_or_else(odd)?.trim_start_matches('v');
    let (new, old) = (parts(version).ok_or_else(odd)?, parts(current).ok_or_else(odd)?);
    if new <= old || json["draft"] == true || json["prerelease"] == true {
        return Ok(None);
    }
    let asset = json["assets"]
        .as_array()
        .and_then(|a| a.iter().find(|a| a["name"].as_str().is_some_and(|n| n.ends_with("-setup.exe"))))
        .ok_or("The new version has no Windows installer yet. Try again later.")?;
    let url = asset["browser_download_url"].as_str().filter(|u| u.starts_with(files)).ok_or_else(odd)?;
    let size = asset["size"].as_u64().filter(|s| (1..=MOST).contains(s)).ok_or_else(odd)?;
    let sha256 = asset["digest"]
        .as_str()
        .and_then(|d| d.strip_prefix("sha256:"))
        .filter(|d| d.len() == 64 && d.bytes().all(|b| b.is_ascii_hexdigit()))
        .ok_or_else(odd)?;
    Ok(Some(Found {
        update: Update { version: version.into(), notes: json["body"].as_str().unwrap_or("").chars().take(4000).collect() },
        url: url.into(),
        size,
        sha256: sha256.to_lowercase(),
    }))
}

fn agent() -> ureq::Agent {
    ureq::Agent::config_builder()
        .user_agent(concat!("Tapdeck/", env!("CARGO_PKG_VERSION")))
        .timeout_connect(Some(Duration::from_secs(15)))
        .timeout_recv_response(Some(Duration::from_secs(20)))
        .build()
        .into()
}

const OFFLINE: &str = "GitHub can't be reached. Check your internet connection and try again.";

impl Updates {
    /// Asks GitHub. None means this is the latest version.
    pub fn check(&self, current: &str) -> Result<Option<Update>, String> {
        let (latest, files) = source();
        let mut answer = match agent().get(&latest).header("Accept", "application/vnd.github+json").call() {
            Ok(a) => a,
            // No release yet, or none the public can see.
            Err(ureq::Error::StatusCode(404)) => return Ok(None),
            Err(ureq::Error::StatusCode(403 | 429)) => return Err("GitHub is busy. Try again in an hour.".into()),
            Err(_) => return Err(OFFLINE.into()),
        };
        let json: Value = answer.body_mut().read_json().map_err(|_| OFFLINE.to_string())?;
        let found = read_release(&json, current, &files)?;
        let update = found.as_ref().map(|f| f.update.clone());
        *self.found.lock().unwrap() = found;
        Ok(update)
    }

    /// Fetches the installer found last into `folder`. `progress` gets 0 to 1.
    pub fn download(&self, folder: &Path, progress: impl Fn(f64)) -> Result<(), String> {
        let found = self.found.lock().unwrap().clone().ok_or("There is no new version to download.")?;
        let answer = agent().get(&found.url).call().map_err(|_| OFFLINE.to_string())?;
        let mut from = answer.into_body().into_with_config().limit(found.size + 1).reader();

        let disk = |e: std::io::Error| format!("The update could not be saved ({e}).");
        // Whatever an earlier update left behind goes first.
        let _ = fs::remove_dir_all(folder);
        fs::create_dir_all(folder).map_err(disk)?;
        let path = folder.join(format!("Tapdeck-{}-setup.exe", found.update.version));
        let mut to = fs::File::create(&path).map_err(disk)?;
        let mut buf = vec![0; 64 << 10];
        let (mut done, mut told) = (0u64, 0u64);
        loop {
            let n = from.read(&mut buf).map_err(|_| "The download was cut off. Try again.".to_string())?;
            if n == 0 {
                break;
            }
            to.write_all(&buf[..n]).map_err(disk)?;
            done += n as u64;
            if done - told > found.size / 200 {
                told = done;
                progress(done as f64 / found.size as f64);
            }
        }
        to.sync_all().map_err(disk)?;
        drop(to);
        if done != found.size || !is_same(&path, &found.sha256) {
            let _ = fs::remove_file(&path);
            return Err("The download was not complete. Try again.".into());
        }
        *self.ready.lock().unwrap() = Some((path, found.sha256));
        Ok(())
    }

    /// Starts the downloaded installer. The app must close right after.
    pub fn install(&self) -> Result<(), String> {
        let (path, sha256) = self.ready.lock().unwrap().clone().ok_or("There is no update to install.")?;
        // It has been lying on the disk since, so look again.
        if !is_same(&path, &sha256) {
            return Err("The downloaded update has changed. Download it again.".into());
        }
        // Only a progress bar, open the app after, and leave shortcuts as they are.
        std::process::Command::new(&path)
            .args(["/P", "/R", "/UPDATE"])
            .spawn()
            .map(drop)
            .map_err(|e| format!("The installer did not start ({e})."))
    }
}

fn is_same(path: &Path, sha256: &str) -> bool {
    let Ok(mut file) = fs::File::open(path) else { return false };
    let mut hash = Sha256::new();
    let mut buf = vec![0; 64 << 10];
    loop {
        match file.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => hash.update(&buf[..n]),
            Err(_) => return false,
        }
    }
    hash.finalize().iter().map(|b| format!("{b:02x}")).collect::<String>() == sha256
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::{net::TcpListener, sync::atomic::{AtomicUsize, Ordering}};

    const F: &str = "https://example.test/";

    fn release(tag: &str) -> Value {
        json!({
            "tag_name": tag, "draft": false, "prerelease": false, "body": "- New things",
            "assets": [
                { "name": "notes.txt" },
                { "name": "Tapdeck_1.2.0_x64-setup.exe", "size": 5, "digest": format!("sha256:{}", "a".repeat(64)),
                  "browser_download_url": format!("{F}v1.2.0/Tapdeck_1.2.0_x64-setup.exe") },
            ],
        })
    }

    #[test]
    fn only_newer_versions_count() {
        let newer = |tag: &str, now: &str| read_release(&release(tag), now, F).unwrap().is_some();
        assert!(newer("v1.2.0", "1.1.9"));
        assert!(newer("v0.10.0", "0.9.9"));
        assert!(newer("1.0.0", "0.99.99"));
        assert!(!newer("v1.2.0", "1.2.0"));
        assert!(!newer("v1.1.9", "1.2.0"));
        for bad in ["", "v1", "v1.2", "v1.2.3.4", "v1.2.x", "v1.+2.3", "latest"] {
            assert!(read_release(&release(bad), "0.1.0", F).is_err(), "{bad}");
        }
    }

    #[test]
    fn a_release_must_be_complete_and_come_from_the_right_place() {
        let bad = |change: &dyn Fn(&mut Value)| {
            let mut r = release("v1.2.0");
            change(&mut r);
            read_release(&r, "1.0.0", F).is_err()
        };
        assert!(!bad(&|_| {}));
        assert!(bad(&|r| r["assets"][1]["browser_download_url"] = json!("https://elsewhere.test/Tapdeck-setup.exe")));
        assert!(bad(&|r| r["assets"][1]["digest"] = Value::Null));
        assert!(bad(&|r| r["assets"][1]["digest"] = json!("sha256:short")));
        assert!(bad(&|r| r["assets"][1]["size"] = json!(0)));
        assert!(bad(&|r| r["assets"][1]["size"] = json!(u64::MAX)));
        assert!(bad(&|r| r["assets"] = json!([])));
        let mut draft = release("v1.2.0");
        draft["prerelease"] = json!(true);
        assert_eq!(read_release(&draft, "1.0.0", F), Ok(None));
    }

    /// Answers every request with `body`, claiming to be `length` long.
    fn serve(body: Vec<u8>, length: usize) -> String {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let at = format!("http://{}/", l.local_addr().unwrap());
        std::thread::spawn(move || {
            for s in l.incoming().flatten() {
                let mut s = s;
                let _ = s.read(&mut [0; 4096]);
                let _ = write!(s, "HTTP/1.1 200 OK\r\nContent-Length: {length}\r\nConnection: close\r\n\r\n");
                let _ = s.write_all(&body);
            }
        });
        at
    }

    fn updates(url: String, size: usize, sha256: String) -> Updates {
        let update = Update { version: "9.9.9".into(), notes: String::new() };
        Updates { found: Mutex::new(Some(Found { update, url, size: size as u64, sha256 })), ..Default::default() }
    }

    #[test]
    fn a_whole_file_is_kept_and_anything_else_is_thrown_away() {
        let folder = std::env::temp_dir().join(format!("tapdeck-updates-{}", std::process::id()));
        let file: Vec<u8> = (0..700_000u32).map(|i| (i % 251) as u8).collect();
        let sha: String = Sha256::digest(&file).iter().map(|b| format!("{b:02x}")).collect();
        let left = || fs::read_dir(&folder).unwrap().count();

        let u = updates(serve(file.clone(), file.len()), file.len(), sha.clone());
        let calls = AtomicUsize::new(0);
        u.download(&folder, |p| {
            assert!((0.0..=1.0).contains(&p));
            calls.fetch_add(1, Ordering::Relaxed);
        })
        .unwrap();
        assert!(calls.load(Ordering::Relaxed) > 5);
        let path = u.ready.lock().unwrap().clone().unwrap().0;
        assert_eq!(fs::read(&path).unwrap(), file);
        // Changed on the disk after the download: never run.
        fs::write(&path, b"something else").unwrap();
        assert!(u.install().unwrap_err().contains("changed"));

        // Another file of the same size, one cut short, and one that is too long.
        let mut other = file.clone();
        other[5] ^= 1;
        let mut long = file.clone();
        long.extend([0; 10]);
        for (body, length) in [(other, file.len()), (file[..1000].to_vec(), file.len()), (long, file.len() + 10)] {
            let u = updates(serve(body, length), file.len(), sha.clone());
            assert!(u.download(&folder, |_| {}).is_err());
            assert!(u.ready.lock().unwrap().is_none());
            assert!(u.install().is_err());
            assert!(left() <= 1);
        }
        let _ = fs::remove_dir_all(folder);
    }

    #[test]
    fn nothing_found_means_nothing_to_download() {
        assert!(Updates::default().download(Path::new("nowhere"), |_| {}).is_err());
        assert!(Updates::default().install().is_err());
    }
}
