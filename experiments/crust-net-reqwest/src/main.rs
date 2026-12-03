//! Opt-in reqwest transport experiment. No Cargo/rustc patching and no cache bypass.
//! Caller approves the URL host and verifies SHA-256 independently.
use sha2::{Digest, Sha256};
use std::{env, fs::{self, OpenOptions}, io::{Read, Write}, path::PathBuf, time::{Duration, Instant}};

fn argument(name: &str) -> Result<String, String> {
    let mut args = env::args().skip(1);
    while let Some(arg) = args.next() {
        if arg == name { return args.next().ok_or_else(|| format!("missing value for {name}")); }
    }
    Err(format!("missing argument {name}"))
}

fn run() -> Result<(), String> {
    let url = argument("--url")?;
    let parsed = reqwest::Url::parse(&url).map_err(|e| e.to_string())?;
    if parsed.scheme() != "https" && !(parsed.scheme() == "http"
        && matches!(parsed.host_str(), Some("127.0.0.1" | "[::1]" | "::1"))) {
        return Err("only HTTPS or explicit loopback test HTTP allowed".into());
    }
    if parsed.username() != "" || parsed.password().is_some() || parsed.fragment().is_some() {
        return Err("URL credentials or fragments are unsupported".into());
    }
    let approved_host = argument("--allow-host")?;
    if parsed.host_str() != Some(approved_host.as_str()) {
        return Err("URL host does not match explicit allowlist".into());
    }
    let loopback_testing = env::args().any(|arg| arg == "--allow-loopback-http");
    if parsed.scheme() == "http" && !loopback_testing {
        return Err("HTTP allowed only in explicit loopback tests".into());
    }
    let output = PathBuf::from(argument("--out")?);
    if output.exists() { return Err("refusing to overwrite destination".into()); }
    let expected = argument("--sha256")?.to_ascii_lowercase();
    if expected.len() != 64 || !expected.bytes().all(|c| c.is_ascii_hexdigit()) {
        return Err("bad SHA-256 argument".into());
    }
    let limit: u64 = argument("--max-bytes")?.parse().map_err(|_| "bad byte cap")?;
    let timeout: u64 = argument("--timeout-seconds")?.parse().map_err(|_| "bad timeout")?;
    let client = reqwest::blocking::Client::builder()
        .no_proxy()
        .timeout(Duration::from_secs(timeout))
        .redirect(reqwest::redirect::Policy::none())
        .build().map_err(|e| e.to_string())?;
    let started = Instant::now();
    let mut response = client.get(parsed).header(reqwest::header::ACCEPT_ENCODING, "identity")
        .send().map_err(|e| e.to_string())?;
    if response.status() != reqwest::StatusCode::OK { return Err(format!("HTTP {}", response.status())); }
    if response.content_length().is_some_and(|len| len > limit) { return Err("size limit exceeded".into()); }
    let mut file = OpenOptions::new().write(true).create_new(true).open(&output).map_err(|e| e.to_string())?;
    let result = (|| -> Result<(u64, String), String> {
        let mut sha = Sha256::new();
        let mut count = 0u64;
        let mut buffer = [0u8; 65536];
        loop {
            let n = response.read(&mut buffer).map_err(|e| e.to_string())?;
            if n == 0 { break; }
            count = count.checked_add(n as u64).ok_or("overflow")?;
            if count > limit { return Err("size limit exceeded".into()); }
            sha.update(&buffer[..n]);
            file.write_all(&buffer[..n]).map_err(|e| e.to_string())?;
        }
        file.sync_all().map_err(|e| e.to_string())?;
        let computed = format!("{:x}", sha.finalize());
        if computed != expected { return Err("SHA-256 mismatch".into()); }
        Ok((count, computed))
    })();
    drop(file);
    match result {
        Ok((bytes, hash)) => {
            println!("{{\"backend\":\"reqwest\",\"sha256\":\"{hash}\",\"bytes\":{bytes},\"elapsed_ms\":{},\"verified\":true}}", started.elapsed().as_millis());
            Ok(())
        }
        Err(err) => { let _ = fs::remove_file(output); Err(err) }
    }
}

fn main() {
    if let Err(message) = run() { eprintln!("CRust reqwest: {message}"); std::process::exit(2); }
}
