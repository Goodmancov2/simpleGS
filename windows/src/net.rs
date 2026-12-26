//! Asking and fetching over the internet, with the curl that is part of Windows (and of macOS).
use crate::base::*;
use std::{io::Read, path::Path, process::{Command, Stdio}, time::Duration};

pub struct Answer { pub code: u16, pub body: Vec<u8>, /// when GitHub answers again, in seconds since 1970
    pub again: Option<u64> }

fn curl() -> Command {
    let own = std::env::var("SystemRoot").map(|r| format!("{r}\\System32\\curl.exe")).unwrap_or("/usr/bin/curl".into());
    let mut c = quiet(own);
    c.args(["-q", "--silent", "--location", "--globoff", "--proto", "=https", "--proto-redir", "=https", "--user-agent", "Splat Viewer", "--connect-timeout", "20"]).stdin(Stdio::null()).stderr(Stdio::null());
    c
}
/// `first`: only that many bytes from the start.
pub fn ask(url: &str, first: Option<usize>) -> Try<Answer> {
    let mut c = curl();
    c.args(["--max-time", "60", "--write-out", "\n%{http_code} %header{x-ratelimit-reset}"]);
    if let Some(n) = first { c.args(["--range", &format!("0-{}", n - 1)]); }
    let out = c.args(["--url", url]).output().map_err(|e| format!("The internet can’t be reached. {e}"))?;
    let cut = out.stdout.iter().rposition(|b| *b == b'\n').ok_or("The internet can’t be reached.")?;
    let end = String::from_utf8_lossy(&out.stdout[cut + 1..]).into_owned();
    let mut w = end.split(' ');
    let code = w.next().and_then(|c| c.parse().ok()).unwrap_or(0);
    if !out.status.success() || code == 0 { return Err("The internet can’t be reached. Check your connection.".into()); }
    Ok(Answer { code, again: w.next().and_then(|t| t.trim().parse().ok()), body: out.stdout[..cut].to_vec() })
}
/// Fetches a file and says now and then how many bytes there are. Leaves nothing behind if it doesn't work.
pub fn fetch(url: &str, to: &Path, halt: &Halt, mut part: impl FnMut(u64)) -> Try<()> {
    let mut p = curl().args(["--fail", "--retry", "3", "--speed-limit", "1000", "--speed-time", "60", "--output"]).arg(to).args(["--url", url]).stdout(Stdio::null()).spawn().map_err(|e| e.to_string())?;
    loop {
        match p.try_wait() { Ok(Some(s)) => { if s.success() { return Ok(()); } let _ = std::fs::remove_file(to); return Err("The download was interrupted".into()); } Ok(None) => {} Err(e) => return Err(e.to_string()) }
        if halt.stopped() { let _ = p.kill(); let _ = p.wait(); let _ = std::fs::remove_file(to); return Err("Stopped".into()); }
        part(std::fs::metadata(to).map_or(0, |m| m.len()));
        std::thread::sleep(Duration::from_millis(150));
    }
}

/// One question to a computer at home, in plain HTTP. `take` gets the length and the body as it comes in.
pub fn home<T>(address: &str, method: &str, path: &str, more: &[(&str, &str)], body: &[u8], wait: Duration, take: impl FnOnce(u16, &std::collections::HashMap<String, String>, u64, &mut dyn Read) -> Try<T>) -> Try<T> {
    use std::{io::{BufRead, BufReader, Write}, net::{TcpStream, ToSocketAddrs}};
    let lost = |_| "The connection was interrupted".to_string();
    let to = address.to_socket_addrs().ok().and_then(|mut a| a.find(|a| a.is_ipv4())).ok_or("That isn’t an address")?;
    let mut s = TcpStream::connect_timeout(&to, wait).map_err(|_| "No answer")?;
    let _ = (s.set_read_timeout(Some(Duration::from_secs(30))), s.set_write_timeout(Some(Duration::from_secs(30))), s.set_nodelay(true));
    let mut head = format!("{method} {path} HTTP/1.1\r\nHost: {address}\r\nConnection: close\r\nContent-Length: {}\r\n", body.len());
    for (k, v) in more { head += &format!("{k}: {v}\r\n"); }
    s.write_all((head + "\r\n").as_bytes()).and_then(|_| s.write_all(body)).map_err(lost)?;
    let mut r = BufReader::new(s);
    let mut line = String::new();
    let mut read = |r: &mut BufReader<TcpStream>| -> Try<String> { line.clear(); let n = r.by_ref().take(8192).read_line(&mut line).map_err(lost)?; if n == 0 { return Err("The connection was interrupted".into()); } Ok(line.trim_end().to_string()) };
    let code = read(&mut r)?.split(' ').nth(1).and_then(|c| c.parse().ok()).ok_or("No proper answer")?;
    let mut heads = std::collections::HashMap::new();
    loop { let l = read(&mut r)?; if l.is_empty() { break; } if heads.len() > 100 { return Err("No proper answer".into()); } if let Some((k, v)) = l.split_once(':') { heads.insert(k.trim().to_lowercase(), v.trim().to_string()); } }
    let long = heads.get("content-length").and_then(|v| v.parse().ok()).unwrap_or(0);
    take(code, &heads, long, &mut r.take(long))
}
