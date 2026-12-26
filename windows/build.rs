//! The version (from the Mac app's Info.plist, so there is one number for both), and for Windows the icon and the details
//! that Explorer shows. They go in as an object file made here, so that no resource compiler is needed.
use std::{env, fs, path::PathBuf};

fn main() {
    println!("cargo::rerun-if-changed=../Info.plist");
    println!("cargo::rerun-if-changed=icon.png");
    println!("cargo::rerun-if-changed=app.manifest");
    let plist = fs::read_to_string("../Info.plist").expect("Info.plist");
    let version = plist.split("<key>CFBundleShortVersionString</key>").nth(1).and_then(|t| t.split("<string>").nth(1)).and_then(|t| t.split("</string>").next()).expect("a version").trim().to_string();
    println!("cargo::rustc-env=APP_VERSION={version}");
    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") { return; }
    let o = PathBuf::from(env::var("OUT_DIR").unwrap()).join("details.o");
    fs::write(&o, object(&version)).unwrap();
    println!("cargo::rustc-link-arg-bins={}", o.display());
}

/// A number for all files this is built from, so that release.sh can tell whether the program is up to date (sources.py).
fn sources() -> String {
    let mut all = vec![];
    for d in ["src", "../src", "../maker"] { for f in fs::read_dir(d).unwrap().flatten() { let p = f.path(); if p.extension().is_some_and(|e| e == "rs" || e == "py" || e == "wgsl") { all.push((format!("{d}/{}", f.file_name().to_string_lossy()), p)); } } }
    for f in ["build.rs", "Cargo.toml", "Cargo.lock", "app.manifest", "icon.png", "../Cargo.toml", "../Info.plist", "../helper/windows/setup.ps1"] { all.push((f.into(), f.into())); }
    all.sort();
    let mut n = 0xcbf2_9ce4_8422_2325u64;
    for (name, p) in all { println!("cargo::rerun-if-changed={name}"); for b in name.bytes().chain(fs::read(p).unwrap()) { n = (n ^ b as u64).wrapping_mul(0x100_0000_01b3); } }
    format!("sources {n:016x}")
}

const ENGLISH: u32 = 0x409;
/// (kind, name, contents) of everything that goes in.
fn all(version: &str) -> Vec<(u32, u32, Vec<u8>)> {
    let png = fs::read("icon.png").unwrap();
    // one picture for every size: Windows makes the small ones from it
    let mut group = vec![0, 0, 1, 0, 1, 0, 0, 0, 0, 0, 1, 0, 32, 0];
    group.extend((png.len() as u32).to_le_bytes());
    group.extend(1u16.to_le_bytes());
    vec![(3, 1, png), (14, 1, group), (16, 1, about(version)), (24, 1, fs::read("app.manifest").unwrap())]
}
fn wide(t: &str) -> Vec<u8> { t.encode_utf16().chain([0]).flat_map(u16::to_le_bytes).collect() }
/// One block of the version details, with others in it.
fn block(key: &str, value: Vec<u8>, count: u16, is_text: u16, inside: Vec<Vec<u8>>) -> Vec<u8> {
    let mut b = vec![0, 0];
    b.extend(count.to_le_bytes()); b.extend(is_text.to_le_bytes()); b.extend(wide(key));
    let even = |b: &mut Vec<u8>| while b.len() % 4 != 0 { b.push(0) };
    even(&mut b); b.extend(value);
    for i in inside { even(&mut b); b.extend(i); }
    let n = (b.len() as u16).to_le_bytes();
    (b[0], b[1]) = (n[0], n[1]);
    b
}
fn about(version: &str) -> Vec<u8> {
    let mut n = version.split('.').map(|p| p.parse::<u32>().unwrap_or(0));
    let mut next = || n.next().unwrap_or(0);
    let (high, low) = (next() << 16 | next(), next() << 16);
    let fixed: Vec<u8> = [0xFEEF04BD, 0x10000, high, low, high, low, 0x3F, 0, 0x40004, 1, 0, 0, 0].iter().flat_map(|v: &u32| v.to_le_bytes()).collect();
    let line = |k: &str, v: &str| block(k, wide(v), v.encode_utf16().count() as u16 + 1, 1, vec![]);
    let texts = block("040904B0", vec![], 0, 1, vec![line("Comments", &sources()), line("CompanyName", "simpleGS"), line("FileDescription", "Splat Viewer"), line("FileVersion", version), line("OriginalFilename", "Splat Viewer.exe"), line("ProductName", "Splat Viewer"), line("ProductVersion", version)]);
    let codes: Vec<u8> = [0x409u16, 0x4B0].iter().flat_map(|v| v.to_le_bytes()).collect();
    block("VS_VERSION_INFO", fixed, 52, 0, vec![block("StringFileInfo", vec![], 0, 1, vec![texts]), block("VarFileInfo", vec![], 0, 1, vec![block("Translation", codes, 4, 0, vec![])])])
}
/// An object file with nothing but a .rsrc section: a tree of kind, name and language, then where each one is, then all of them.
fn object(version: &str) -> Vec<u8> {
    let all = all(version);
    let n = all.len();
    let u = |v: &mut Vec<u8>, x: u32| v.extend(x.to_le_bytes());
    let dir = |v: &mut Vec<u8>, count: usize| { v.extend([0; 14]); v.extend((count as u16).to_le_bytes()); };
    // root, then for each a table with its name, then one with its language
    let (names, langs, entries) = (16 + 8 * n, 16 + 8 * n + 24 * n, 16 + 8 * n + 48 * n);
    let mut s = vec![];
    dir(&mut s, n);
    for (i, a) in all.iter().enumerate() { u(&mut s, a.0); u(&mut s, 0x8000_0000 | (names + 24 * i) as u32); }
    for (i, a) in all.iter().enumerate() { dir(&mut s, 1); u(&mut s, a.1); u(&mut s, 0x8000_0000 | (langs + 24 * i) as u32); }
    for i in 0..n { dir(&mut s, 1); u(&mut s, ENGLISH); u(&mut s, (entries + 16 * i) as u32); }
    let mut at = entries + 16 * n;
    for a in &all { u(&mut s, at as u32); u(&mut s, a.2.len() as u32); u(&mut s, 0); u(&mut s, 0); at += a.2.len().next_multiple_of(8); }
    for a in &all { s.extend(&a.2); s.resize(s.len().next_multiple_of(8), 0); }

    let mut o = vec![];
    let relocations = 20 + 40 + s.len();
    // the header: 64-bit, one section, where the symbols are, one symbol
    o.extend(0x8664u16.to_le_bytes()); o.extend(1u16.to_le_bytes()); u(&mut o, 0); u(&mut o, (relocations + 10 * n) as u32); u(&mut o, 1); o.extend([0; 4]);
    // the section
    o.extend(b".rsrc\0\0\0"); u(&mut o, 0); u(&mut o, 0); u(&mut o, s.len() as u32); u(&mut o, 60); u(&mut o, relocations as u32); u(&mut o, 0); o.extend((n as u16).to_le_bytes()); o.extend([0; 2]); u(&mut o, 0x4030_0040);
    o.extend(&s);
    // each address is counted from the start of the program, which only the linker knows
    for i in 0..n { u(&mut o, (entries + 16 * i) as u32); u(&mut o, 0); o.extend(3u16.to_le_bytes()); }
    // the symbol they are counted from, and an empty list of long names
    o.extend(b".rsrc\0\0\0"); u(&mut o, 0); o.extend(1u16.to_le_bytes()); o.extend(0u16.to_le_bytes()); o.push(3); o.push(0);
    u(&mut o, 4);
    o
}
