//! Just enough HTTP to talk to lighting apps on this computer. It only ever
//! connects to 127.0.0.1.

use std::{
    io::{BufRead, BufReader, Read, Write},
    net::{Ipv4Addr, SocketAddr, TcpStream},
    time::Duration,
};

use serde_json::Value;

const TOO_BIG: usize = 1 << 20;

pub struct Local {
    port: u16,
    open: Option<BufReader<TcpStream>>,
}

impl Local {
    pub fn new(port: u16) -> Self {
        Self { port, open: None }
    }

    /// Sends JSON and returns the status and whatever JSON came back.
    pub fn call(&mut self, method: &str, path: &str, body: Option<&Value>) -> Result<(u16, Value), String> {
        let reused = self.open.is_some();
        match self.once(method, path, body) {
            // The app may have closed an idle connection. That is worth one fresh try.
            Err(_) if reused => {
                self.open = None;
                self.once(method, path, body)
            }
            other => other,
        }
        .inspect_err(|_| self.open = None)
    }

    fn once(&mut self, method: &str, path: &str, body: Option<&Value>) -> Result<(u16, Value), String> {
        let e = |e: std::io::Error| e.to_string();
        if self.open.is_none() {
            let at = SocketAddr::from((Ipv4Addr::LOCALHOST, self.port));
            let s = TcpStream::connect_timeout(&at, Duration::from_millis(400)).map_err(e)?;
            s.set_read_timeout(Some(Duration::from_secs(3))).map_err(e)?;
            s.set_write_timeout(Some(Duration::from_secs(3))).map_err(e)?;
            let _ = s.set_nodelay(true);
            self.open = Some(BufReader::new(s));
        }
        let r = self.open.as_mut().unwrap();
        let body = body.map(Value::to_string).unwrap_or_default();
        let request = format!(
            "{method} {path} HTTP/1.1\r\nHost: localhost:{}\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}",
            self.port,
            body.len()
        );
        r.get_mut().write_all(request.as_bytes()).map_err(e)?;

        let mut status = 0;
        let (mut length, mut chunked, mut close) = (None, false, false);
        for n in 0..200 {
            let line = line(r)?;
            if n == 0 {
                status = line.split(' ').nth(1).and_then(|c| c.parse().ok()).ok_or("not HTTP")?;
                continue;
            }
            if line.is_empty() {
                if status == 100 {
                    return Err("unexpected reply".into());
                }
                break;
            }
            let Some((name, value)) = line.split_once(':') else { continue };
            let value = value.trim().to_ascii_lowercase();
            match name.to_ascii_lowercase().as_str() {
                "content-length" => length = value.parse::<usize>().ok(),
                "transfer-encoding" => chunked = value.contains("chunked"),
                "connection" => close = value.contains("close"),
                _ => {}
            }
        }
        let mut data = Vec::new();
        if chunked {
            loop {
                let size = usize::from_str_radix(line(r)?.split(';').next().unwrap_or("").trim(), 16).map_err(|_| "bad reply")?;
                if data.len() + size > TOO_BIG {
                    return Err("reply too long".into());
                }
                let at = data.len();
                data.resize(at + size, 0);
                r.read_exact(&mut data[at..]).map_err(e)?;
                line(r)?;
                if size == 0 {
                    break;
                }
            }
        } else if let Some(n) = length {
            if n > TOO_BIG {
                return Err("reply too long".into());
            }
            data.resize(n, 0);
            r.read_exact(&mut data).map_err(e)?;
        } else if status != 204 && status != 304 {
            r.take(TOO_BIG as u64).read_to_end(&mut data).map_err(e)?;
            close = true;
        }
        if close {
            self.open = None;
        }
        Ok((status, serde_json::from_slice(&data).unwrap_or(Value::Null)))
    }
}

fn line(r: &mut BufReader<TcpStream>) -> Result<String, String> {
    let mut out = Vec::new();
    r.take(8192).read_until(b'\n', &mut out).map_err(|e| e.to_string())?;
    if !out.ends_with(b"\n") {
        return Err("the connection closed".into());
    }
    Ok(String::from_utf8_lossy(&out).trim_end().to_string())
}

/// A stand-in for a lighting app. `reply` turns each request into raw bytes.
#[cfg(test)]
pub mod stub {
    use super::*;
    use std::{net::TcpListener, sync::mpsc};

    pub type Seen = (String, String, Value);

    pub fn serve(reply: impl Fn(&str, &str) -> String + Send + 'static) -> (u16, mpsc::Receiver<Seen>) {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = l.local_addr().unwrap().port();
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            for s in l.incoming() {
                let mut r = BufReader::new(s.unwrap());
                while let Ok(first) = line(&mut r) {
                    let mut parts = first.split(' ');
                    let (m, p) = (parts.next().unwrap().to_string(), parts.next().unwrap().to_string());
                    let mut n = 0;
                    loop {
                        let h = line(&mut r).unwrap();
                        if h.is_empty() {
                            break;
                        }
                        if let Some(v) = h.strip_prefix("Content-Length: ") {
                            n = v.parse().unwrap();
                        }
                    }
                    let mut b = vec![0; n];
                    r.read_exact(&mut b).unwrap();
                    let _ = tx.send((m.clone(), p.clone(), serde_json::from_slice(&b).unwrap_or(Value::Null)));
                    let out = reply(&m, &p);
                    r.get_mut().write_all(out.as_bytes()).unwrap();
                    if out.contains("Connection: close") || !out.contains("ength") && !out.contains("chunked") {
                        break;
                    }
                }
            }
        });
        (port, rx)
    }

    pub fn ok(json: &str) -> String {
        format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n{json}", json.len())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_every_kind_of_reply() {
        let (port, _seen) = stub::serve(|_, p| match p {
            "/chunks" => "HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n4\r\n{\"a\"\r\n3;x=1\r\n:1}\r\n0\r\n\r\n".into(),
            "/close" => "HTTP/1.1 200 OK\r\nConnection: close\r\n\r\n{\"a\":2}".into(),
            "/empty" => "HTTP/1.1 400 Bad\r\nContent-Length: 0\r\n\r\n".into(),
            _ => stub::ok("{\"a\":3}"),
        });
        let mut h = Local::new(port);
        for _ in 0..2 {
            assert_eq!(h.call("GET", "/chunks", None).unwrap().1["a"], 1);
            assert_eq!(h.call("GET", "/close", None).unwrap().1["a"], 2);
            assert_eq!(h.call("PUT", "/", Some(&Value::Null)).unwrap().1["a"], 3);
            assert_eq!(h.call("GET", "/empty", None).unwrap(), (400, Value::Null));
        }
        assert!(Local::new(1).call("GET", "/", None).is_err());
    }
}
