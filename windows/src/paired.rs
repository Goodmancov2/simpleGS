//! The other computer that splats can be made on. Both sides sign everything with a key made from its code (see maker/helper.py).
use crate::{base::*, net};
use serde_json::{Value, json};
use sha2::{Digest, Sha256, digest::Output};
use std::{hash::{BuildHasher, Hasher}, io::{Read, Write}, path::{Path, PathBuf}, time::Duration};

#[derive(Clone)]
pub struct Paired { pub address: String, pub name: String, pub card: String, key: Vec<u8> }
/// It no longer knows of this splat.
pub const GONE: &str = "The other computer no longer has this splat. Try again to send it once more.";

struct Mac { inner: Sha256, outer: Sha256 }
impl Mac {
    fn new(key: &[u8]) -> Mac {
        let mut k = [0u8; 64];
        if key.len() > 64 { k[..32].copy_from_slice(&Sha256::digest(key)); } else { k[..key.len()].copy_from_slice(key); }
        let with = |x: u8| Sha256::new().chain_update(k.map(|b| b ^ x));
        Mac { inner: with(0x36), outer: with(0x5c) }
    }
    fn of(&self, m: &[u8]) -> Output<Sha256> { self.outer.clone().chain_update(self.inner.clone().chain_update(m).finalize()).finalize() }
}
pub fn key(code: &str) -> Option<Vec<u8>> {
    let plain: String = code.to_uppercase().chars().filter(|c| "ABCDEFGHJKMNPQRSTUVWXYZ23456789".contains(*c)).collect();
    if plain.len() != 12 { return None; }
    let m = Mac::new(plain.as_bytes());
    let mut u = m.of(b"simpleGS pairing 1\0\0\0\x01");
    let mut out = u;
    for _ in 1..200_000 { u = m.of(&u); for (a, b) in out.iter_mut().zip(u.iter()) { *a ^= b; } }
    Some(out.to_vec())
}
fn file() -> PathBuf { settings_folder().join("other computer.json") }

impl Paired {
    pub fn now() -> Option<Paired> {
        let v: Value = serde_json::from_slice(&std::fs::read(file()).ok()?).ok()?;
        let t = |k: &str| v[k].as_str().map(String::from);
        let k = t("key")?;
        Some(Paired { address: t("address")?, name: t("name")?, card: t("card")?, key: (0..k.len() / 2).filter_map(|i| u8::from_str_radix(k.get(i * 2..i * 2 + 2)?, 16).ok()).collect() })
    }
    pub fn forget() { let _ = std::fs::remove_file(file()); }
    pub fn pair(address: &str, code: &str) -> Try<Paired> {
        let a = address.trim();
        let a = a.strip_prefix("http://").unwrap_or(a).trim_matches('/');
        let a = if a.contains(':') { a.to_string() } else { format!("{a}:8771") };
        if a.starts_with(':') || a.contains(|c: char| c.is_whitespace() || c == '/' || c.is_control()) { return Err("That isn’t an address. It looks like 192.168.1.20:8771.".into()); }
        let key = key(code).ok_or("The code has 12 letters and numbers, like ABCD-EFGH-JKMN.")?;
        let mut p = Paired { name: a.clone(), address: a, card: String::new(), key };
        let v = p.json("GET", "/about", b"")?;
        p.name = v["name"].as_str().unwrap_or(&p.address).into();
        p.card = v["card"].as_str().unwrap_or("").into();
        write(&file(), json!({"address": p.address, "name": p.name, "card": p.card, "key": hex(&p.key)}).to_string().as_bytes()).map_err(|e| e.to_string())?;
        Ok(p)
    }
    fn sign(&self, parts: &[&str]) -> String { hex(&Mac::new(&self.key).of(parts.join("\n").as_bytes())) }
    /// `take` is only given what the paired computer itself has signed, unless it is a file (then its sum is checked afterwards).
    fn ask<T>(&self, method: &str, path: &str, body: &[u8], take: impl FnOnce(u64, &mut dyn Read, &mut dyn FnMut(&[u8]) -> Try<()>) -> Try<T>) -> Try<T> {
        // its clock, as the two may differ
        let silent = |_| format!("{} doesn’t answer. Check that Splat Helper is open there, and that both computers are on the same network.", self.name);
        let now = net::home(&self.address, "GET", "/hello", &[], b"", Duration::from_secs(8), |_, _, _, r| { let mut b = vec![]; r.read_to_end(&mut b).map_err(|e| e.to_string())?; serde_json::from_slice::<Value>(&b).ok().and_then(|v| v["now"].as_i64()).ok_or("No proper answer".into()) }).map_err(silent)?.to_string();
        let r = std::collections::hash_map::RandomState::new();
        let nonce: String = (0..2u8).map(|i| { let mut h = r.build_hasher(); h.write_u8(i); format!("{:016x}", h.finish()) }).collect();
        let sum = hex(&Sha256::digest(body));
        let head = format!("{now}.{nonce}.{sum}.{}", self.sign(&[method, path, &now, &nonce, &sum]));
        net::home(&self.address, method, path, &[("X-Splat", &head)], body, Duration::from_secs(8), |code, heads, long, r| {
            if code == 401 { return Err("The code doesn’t match the one on the other computer.".into()); }
            let mut check = |d: &[u8]| if heads.get("x-splat-sign").is_some_and(|s| *s == self.sign(&[&nonce, &code.to_string(), &hex(&Sha256::digest(d))])) { Ok(()) } else { Err("The answer didn’t come from the paired computer.".into()) };
            if code != 200 {
                let mut b = vec![];
                r.take(1 << 20).read_to_end(&mut b).map_err(|e| e.to_string())?;
                check(&b)?;
                if code == 404 { return Err(GONE.into()); }
                return Err(serde_json::from_slice::<Value>(&b).ok().and_then(|v| v["error"].as_str().map(String::from)).unwrap_or(format!("{} couldn’t do that.", self.name)));
            }
            take(long, r, &mut check)
        })
    }
    fn json(&self, method: &str, path: &str, body: &[u8]) -> Try<Value> {
        self.ask(method, path, body, |_, r, check| { let mut b = vec![]; r.take(4 << 20).read_to_end(&mut b).map_err(|_| format!("The connection to {} was interrupted.", self.name))?; check(&b)?; Ok(serde_json::from_slice(&b).unwrap_or(Value::Null)) })
    }
    pub fn new_job(&self, name: &str, quality: &str, clips: &Value) -> Try<String> { self.json("POST", "/jobs", json!({"name": name, "quality": quality, "clips": clips}).to_string().as_bytes())?["id"].as_str().map(String::from).ok_or("The other computer gave no proper answer.".into()) }
    pub fn send(&self, photo: &Path, id: &str) -> Try<()> { self.json("PUT", &format!("/jobs/{id}/photos/{}", name(photo)), &std::fs::read(photo).map_err(|e| e.to_string())?).map(|_| ()) }
    pub fn start(&self, id: &str) -> Try<()> { self.json("POST", &format!("/jobs/{id}/start"), b"").map(|_| ()) }
    pub fn state(&self, id: &str) -> Try<Value> { self.json("GET", &format!("/jobs/{id}"), b"") }
    pub fn drop_job(&self, id: &str) { let _ = self.json("DELETE", &format!("/jobs/{id}"), b""); }
    pub fn fetch(&self, id: &str, sum: &str, to: &Path, halt: &Halt, mut part: impl FnMut(f64)) -> Try<()> {
        self.ask("GET", &format!("/jobs/{id}/splat.ply"), b"", |long, r, _| {
            let (mut f, mut b, mut n) = (std::fs::File::create(to).map_err(|e| e.to_string())?, vec![0; 1 << 18], 0u64);
            while n < long { let k = r.read(&mut b).map_err(|e| e.to_string())?; if k == 0 { break; } if halt.stopped() { return Err("Stopped".into()); } f.write_all(&b[..k]).map_err(|e| e.to_string())?; n += k as u64; part(n as f64 / long as f64); }
            Ok(())
        })?;
        if sha256(to).ok().as_deref() != Some(sum) { return Err("The splat was damaged on the way. Try again.".into()); }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn signs_as_others_do() {
        // RFC 4231, case 2
        assert_eq!(hex(&Mac::new(b"Jefe").of(b"what do ya want for nothing?")), "5bdcc146bf60754e6a042426089575c75a003f089d2739839dec58b964ec3843");
        assert_eq!(key("abcd-efgh-jkmn"), key("ABCDEFGHJKMN"));
        assert!(key("ABCD").is_none());
        println!("{}", hex(&key("ABCD-EFGH-JKMN").unwrap()));
    }
}
