//! CRust 12.1 — compiling within the RAM there is: measure what each crate takes, keep heavy crates from
//! starting together, and say which settings bring a crate's memory down.
//!
//! * `ram-watch`: beside a build, samples every `rustc` in /proc and records each crate's peak memory (VmHWM),
//!   the build's peak of all compilers together, the lowest available memory and the swap it reached. Works
//!   through sccache (it watches the compilers, not cargo's children). Results merge into a RAM profile.
//! * `crust-ram-gate` (this binary under that name, as `RUSTC_WRAPPER`): before a crate known to be heavy starts,
//!   waits until its peak fits in the available memory beside what the other running compilers still claim.
//!   Light crates never wait, so `-j8` keeps its speed and the build doesn't swap or get killed. Never blocks
//!   forever (`CRUST_RAM_MAX_WAIT_S`, default 600) and runs alone when nothing else compiles.
//! * `ram-plan`: the heaviest crates, the job count the measured peaks allow, and per crate the profile lines that
//!   lower its peak (codegen units, debug info, optimisation), each with its trade-off. CRust applies nothing.
//!
//! Linux only for measuring (/proc); elsewhere the gate passes straight through.
use serde_json::{json, Map, Value};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

pub const GATE_NAME: &str = "crust-ram-gate";
/// A crate never seen before is assumed light: it never waits.
const UNKNOWN_PEAK: u64 = 256 << 20;
/// Crates at or above this peak are gated; lighter ones start at once.
const HEAVY: u64 = 1 << 30;
const KEEP_BUILDS: usize = 20;

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}
fn gib(b: u64) -> f64 {
    (b as f64 / 1073741824.0 * 100.0).round() / 100.0
}

/// Where the profile lives: `CRUST_RAM_PROFILE`, or ~/.cache/crust/ram-profile.json.
pub fn default_profile() -> PathBuf {
    if let Some(p) = std::env::var_os("CRUST_RAM_PROFILE") {
        return PathBuf::from(p);
    }
    let home = std::env::var_os("HOME").map(PathBuf::from).unwrap_or_else(std::env::temp_dir);
    home.join(".cache/crust/ram-profile.json")
}

/// A `/proc/meminfo` or `/proc/<pid>/status` field in bytes.
fn kb_field(text: &str, name: &str) -> Option<u64> {
    text.lines()
        .find(|l| l.starts_with(name) && l[name.len()..].starts_with(':'))
        .and_then(|l| l[name.len() + 1..].split_whitespace().next())
        .and_then(|v| v.parse::<u64>().ok())
        .map(|kb| kb * 1024)
}

#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Mem {
    pub total: u64,
    pub available: u64,
    pub swap_used: u64,
}

pub fn parse_meminfo(text: &str) -> Mem {
    let swap_total = kb_field(text, "SwapTotal").unwrap_or(0);
    let swap_free = kb_field(text, "SwapFree").unwrap_or(0);
    Mem {
        total: kb_field(text, "MemTotal").unwrap_or(0),
        available: kb_field(text, "MemAvailable").unwrap_or(0),
        swap_used: swap_total.saturating_sub(swap_free),
    }
}

fn meminfo() -> Option<Mem> {
    fs::read_to_string("/proc/meminfo").ok().map(|t| parse_meminfo(&t)).filter(|m| m.total > 0)
}

/// The crate a rustc command line compiles (`--crate-name X`), build scripts named apart.
pub fn crate_of(args: &[String]) -> Option<String> {
    let at = args.iter().position(|a| a == "--crate-name")?;
    let name = args.get(at + 1)?.clone();
    if name == "build_script_build" {
        // the package is in the source path: …/<pkg>-<ver>/build.rs or …/crates/<pkg>/build.rs
        let src = args.iter().find(|a| a.ends_with("build.rs"))?;
        let pkg = Path::new(src).parent()?.file_name()?.to_string_lossy().to_string();
        return Some(format!("{pkg} (build script)"));
    }
    Some(name)
}

/// The linkers a cargo build runs (cargo's cc driver, then mold or lld): the final link of a big binary is often
/// the build's single largest peak.
const LINKERS: &[&str] = &["mold", "ld.mold", "ld.lld", "lld", "ld", "ld.gold", "cc", "clang", "gcc"];

/// A link's output (`-o …/deps/macrocrawler-1a2b3c4d`) as `link macrocrawler`; a linker run with no `-o` (a
/// compiler probe, a C object for a build script) is not a link of the build.
pub fn link_of(args: &[String]) -> Option<String> {
    let at = args.iter().position(|a| a == "-o")?;
    let out = Path::new(args.get(at + 1)?).file_name()?.to_string_lossy().to_string();
    if out.ends_with(".o") || out.ends_with(".rlib") {
        return None;
    }
    let name = match out.rsplit_once('-') {
        Some((stem, hash)) if hash.len() == 16 && hash.chars().all(|c| c.is_ascii_hexdigit()) => stem.to_string(),
        _ => out,
    };
    Some(format!("link {name}"))
}

/// One running compiler or linker: pid, crate (or `link <binary>`), current and peak resident bytes.
#[derive(Debug, Clone, PartialEq)]
pub struct Compiler {
    pub pid: u32,
    pub krate: String,
    pub rss: u64,
    pub hwm: u64,
}

fn compilers() -> Vec<Compiler> {
    let Ok(entries) = fs::read_dir("/proc") else { return Vec::new() };
    let mut out = Vec::new();
    for e in entries.flatten() {
        let Some(pid) = e.file_name().to_str().and_then(|s| s.parse::<u32>().ok()) else { continue };
        let dir = e.path();
        let Ok(comm) = fs::read_to_string(dir.join("comm")) else { continue };
        let comm = comm.trim();
        let linker = LINKERS.contains(&comm);
        if comm != "rustc" && !linker {
            continue;
        }
        let Ok(raw) = fs::read(dir.join("cmdline")) else { continue };
        let args: Vec<String> = raw.split(|b| *b == 0).map(|a| String::from_utf8_lossy(a).to_string()).collect();
        let found = if linker { link_of(&args) } else { crate_of(&args) };
        let Some(krate) = found else { continue };
        let Ok(status) = fs::read_to_string(dir.join("status")) else { continue };
        out.push(Compiler {
            pid,
            krate,
            rss: kb_field(&status, "VmRSS").unwrap_or(0),
            hwm: kb_field(&status, "VmHWM").unwrap_or(0),
        });
    }
    out
}

// ---- the profile -------------------------------------------------------------------------------------------

pub fn load(path: &Path) -> Value {
    fs::read_to_string(path)
        .ok()
        .and_then(|t| serde_json::from_str::<Value>(&t).ok())
        .filter(|v| v["crates"].is_object())
        .unwrap_or_else(|| json!({"schema": "crust.ram_profile.v1", "crates": {}, "builds": []}))
}

fn save(path: &Path, profile: &Value) -> Result<(), String> {
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    }
    let tmp = path.with_extension("json.tmp");
    fs::write(&tmp, serde_json::to_string_pretty(profile).unwrap_or_default()).map_err(|e| e.to_string())?;
    fs::rename(&tmp, path).map_err(|e| e.to_string())
}

/// The peak a crate reached in earlier builds (the highest seen), or None.
pub fn predicted(profile: &Value, krate: &str) -> Option<u64> {
    profile["crates"][krate]["peak_bytes"].as_u64()
}

/// One watched build folded into the profile: each crate keeps its highest peak; the build's own numbers are
/// appended (the last KEEP_BUILDS).
pub fn merge(profile: &mut Value, peaks: &BTreeMap<String, u64>, build: Value) {
    let at = now();
    let crates = profile["crates"].as_object_mut().expect("profile crates");
    for (krate, peak) in peaks {
        let entry = crates.entry(krate.clone()).or_insert_with(|| json!({"peak_bytes": 0, "builds": 0}));
        let old = entry["peak_bytes"].as_u64().unwrap_or(0);
        entry["peak_bytes"] = json!(old.max(*peak));
        entry["last_bytes"] = json!(peak);
        entry["builds"] = json!(entry["builds"].as_u64().unwrap_or(0) + 1);
        entry["last_seen"] = json!(at);
    }
    if !profile["builds"].is_array() {
        profile["builds"] = json!([]);
    }
    let builds = profile["builds"].as_array_mut().expect("builds");
    builds.push(build);
    let extra = builds.len().saturating_sub(KEEP_BUILDS);
    builds.drain(..extra);
}

// ---- ram-watch -----------------------------------------------------------------------------------------------

pub struct WatchConfig {
    pub profile: PathBuf,
    pub interval: Duration,
    /// Stop when this process ends (the build's cargo).
    pub until_pid: Option<u32>,
    /// Or after this long.
    pub seconds: Option<u64>,
    pub json: bool,
}

fn alive(pid: u32) -> bool {
    Path::new(&format!("/proc/{pid}")).exists()
}

pub fn watch(cfg: &WatchConfig) -> Result<Value, String> {
    let start = Instant::now();
    let first = meminfo().ok_or("ram-watch needs Linux's /proc/meminfo")?;
    let (mut peaks, mut seen) = (BTreeMap::<String, u64>::new(), std::collections::HashSet::new());
    // how long each crate compiled (first to last sample it was seen in)
    let mut spans = BTreeMap::<String, (Instant, Instant)>::new();
    let (mut peak_together, mut peak_running) = (0u64, 0usize);
    let (mut min_available, mut swap_peak) = (first.available, first.swap_used);
    let mut heavy_overlap = 0u64; // samples with two or more heavy compilers at once
    loop {
        let running = compilers();
        let together: u64 = running.iter().map(|c| c.rss).sum();
        peak_together = peak_together.max(together);
        peak_running = peak_running.max(running.len());
        if running.iter().filter(|c| c.rss >= HEAVY).count() >= 2 {
            heavy_overlap += 1;
        }
        for c in &running {
            seen.insert(c.pid);
            let p = peaks.entry(c.krate.clone()).or_default();
            *p = (*p).max(c.hwm);
            let t = Instant::now();
            spans.entry(c.krate.clone()).and_modify(|s| s.1 = t).or_insert((t, t));
        }
        if let Some(m) = meminfo() {
            min_available = min_available.min(m.available);
            swap_peak = swap_peak.max(m.swap_used);
        }
        let done = match (cfg.until_pid, cfg.seconds) {
            (Some(pid), _) if !alive(pid) => true,
            (_, Some(s)) if start.elapsed() >= Duration::from_secs(s) => true,
            (None, None) => start.elapsed() >= Duration::from_secs(3600),
            _ => false,
        };
        if done {
            break;
        }
        std::thread::sleep(cfg.interval);
    }
    let build = json!({
        "at": now(), "seconds": start.elapsed().as_secs(), "compilers_seen": seen.len(),
        "crates": peaks.len(), "peak_together_bytes": peak_together, "most_at_once": peak_running,
        "min_available_bytes": min_available, "swap_peak_bytes": swap_peak,
        "swap_grew_bytes": swap_peak.saturating_sub(first.swap_used), "mem_total_bytes": first.total,
        "heavy_overlap_seconds": heavy_overlap * cfg.interval.as_millis() as u64 / 1000,
    });
    let mut profile = load(&cfg.profile);
    if !peaks.is_empty() {
        merge(&mut profile, &peaks, build.clone());
        for (krate, (from, to)) in &spans {
            let entry = &mut profile["crates"][krate.as_str()];
            let seconds = to.duration_since(*from).as_secs_f64().max(cfg.interval.as_secs_f64());
            let seconds = (seconds * 10.0).round() / 10.0;
            entry["seconds"] = json!(entry["seconds"].as_f64().unwrap_or(0.0).max(seconds));
        }
        save(&cfg.profile, &profile)?;
    }
    let mut top: Vec<(&String, &u64)> = peaks.iter().collect();
    top.sort_by(|a, b| b.1.cmp(a.1));
    Ok(json!({
        "kind": "ram_watch", "profile": cfg.profile.display().to_string(), "build": build,
        "heaviest": top.iter().take(10).map(|(k, b)| json!({"crate": k, "gib": gib(**b)})).collect::<Vec<_>>(),
    }))
}

// ---- the gate ------------------------------------------------------------------------------------------------

/// What the gate decides for one crate, given its predicted peak, the available memory, the reserve kept free,
/// and what the running compilers may still take (their predicted peak above what they hold now).
pub fn admit(predicted: u64, available: u64, reserve: u64, still_claimed: u64, others_running: usize) -> bool {
    predicted < HEAVY || others_running == 0 || predicted + reserve + still_claimed <= available
}

/// What the running compilers may still take: each one's predicted peak above its resident memory now.
pub fn still_claimed(profile: &Value, running: &[Compiler]) -> u64 {
    running
        .iter()
        .map(|c| predicted(profile, &c.krate).unwrap_or(UNKNOWN_PEAK).saturating_sub(c.rss))
        .sum()
}

fn env_u64(name: &str, default: u64) -> u64 {
    std::env::var(name).ok().and_then(|v| v.trim().parse().ok()).unwrap_or(default)
}

fn gate_log(line: &str) {
    let Some(dir) = default_profile().parent().map(Path::to_path_buf) else { return };
    let _ = fs::create_dir_all(&dir);
    use std::io::Write;
    if let Ok(mut f) = fs::OpenOptions::new().create(true).append(true).open(dir.join("ram-gate.log")) {
        let _ = writeln!(f, "{} {line}", now());
    }
}

/// As `RUSTC_WRAPPER`: `crust-ram-gate <rustc> <args…>`. Waits while a heavy crate wouldn't fit, then runs
/// `CRUST_RAM_NEXT` (another wrapper such as sccache) or rustc itself, and returns its exit code.
pub fn gate(argv: &[String]) -> i32 {
    let Some((rustc, args)) = argv.split_first() else {
        eprintln!("{GATE_NAME}: used as RUSTC_WRAPPER, it needs the rustc path and its arguments");
        return 2;
    };
    if let Some(krate) = crate_of(args) {
        let profile = load(&default_profile());
        let want = predicted(&profile, &krate).unwrap_or(UNKNOWN_PEAK);
        let reserve = env_u64("CRUST_RAM_RESERVE_MB", 2048) << 20;
        let max_wait = Duration::from_secs(env_u64("CRUST_RAM_MAX_WAIT_S", 600));
        let started = Instant::now();
        let mut waited = false;
        while let Some(mem) = meminfo() {
            let running: Vec<Compiler> = compilers().into_iter().filter(|c| c.pid != std::process::id()).collect();
            let claimed = still_claimed(&profile, &running);
            if admit(want, mem.available, reserve, claimed, running.len()) {
                break;
            }
            if started.elapsed() >= max_wait {
                gate_log(&format!("{krate}: waited {} s, starting anyway", started.elapsed().as_secs()));
                break;
            }
            waited = true;
            // staggered, so two waiting heavy crates don't both see the same free memory and start together
            std::thread::sleep(Duration::from_millis(400 + u64::from(std::process::id() % 400)));
        }
        if waited {
            gate_log(&format!("{krate}: {:.2} GiB, waited {:.1} s for memory", gib(want), started.elapsed().as_secs_f64()));
        }
    }
    let next = std::env::var("CRUST_RAM_NEXT").ok().filter(|v| !v.trim().is_empty());
    let mut cmd = match &next {
        Some(wrapper) => {
            let mut c = Command::new(wrapper);
            c.arg(rustc);
            c
        }
        None => Command::new(rustc),
    };
    match cmd.args(args).status() {
        Ok(status) => status.code().unwrap_or(1),
        Err(e) => {
            eprintln!("{GATE_NAME}: could not start {}: {e}", next.as_deref().unwrap_or(rustc));
            1
        }
    }
}

// ---- ram-plan ------------------------------------------------------------------------------------------------

/// Peak memory levers for one heavy crate, as profile lines, with what each costs.
fn levers(krate: &str, peak: u64, profile_name: &str) -> Vec<Value> {
    if let Some(binary) = krate.strip_prefix("link ") {
        return vec![json!({
            "lever": "lighter final link",
            "lines": format!("[profile.{profile_name}]\nstrip = \"debuginfo\"\n# or split-debuginfo = \"unpacked\""),
            "effect": format!("the linker of {binary} holds every object's debug sections at once; without them \
                it holds far less (mold is already the lightest linker)"),
            "cost": "no debug info in the binary (backtraces keep function names)",
        })];
    }
    let package = krate.trim_end_matches(" (build script)").replace('_', "-");
    let section = format!("[profile.{profile_name}.package.{package}]");
    let mut out = vec![json!({
        "lever": "fewer codegen units",
        "lines": format!("{section}\ncodegen-units = 4"),
        "effect": "LLVM works on fewer pieces at once: lower peak memory for this crate",
        "cost": "this crate's codegen runs less in parallel (longer if it is on the critical path)",
    })];
    if peak >= 2 * HEAVY {
        out.push(json!({
            "lever": "no debug info",
            "lines": format!("{section}\ndebug = 0"),
            "effect": "debug info is often a third of a big crate's memory and disk",
            "cost": "no line numbers for this crate in a debugger or backtrace",
        }));
        out.push(json!({
            "lever": "lighter optimisation",
            "lines": format!("{section}\nopt-level = 1"),
            "effect": "fewer LLVM passes hold less at once",
            "cost": "slower code in this crate: only where it is not hot at run time",
        }));
    }
    out
}

pub fn plan(profile_path: &Path, profile_name: &str, jobs_now: Option<usize>, top: usize) -> Result<Value, String> {
    plan_with(profile_path, profile_name, jobs_now, top, meminfo().unwrap_or_default())
}

/// [`plan`] for a given machine's memory (the tests' machine is not this one).
pub fn plan_with(profile_path: &Path, profile_name: &str, jobs_now: Option<usize>, top: usize, mem: Mem)
    -> Result<Value, String> {
    let profile = load(profile_path);
    let mut crates: Vec<(String, u64)> = profile["crates"]
        .as_object()
        .map(|m| m.iter().filter_map(|(k, v)| v["peak_bytes"].as_u64().map(|b| (k.clone(), b))).collect())
        .unwrap_or_default();
    if crates.is_empty() {
        return Err(format!(
            "no RAM profile yet at {}: run `cargo crust ram-watch --until-pid <cargo's pid>` beside one build",
            profile_path.display()
        ));
    }
    crates.sort_by(|a, b| b.1.cmp(&a.1));
    let builds = profile["builds"].as_array().cloned().unwrap_or_default();
    let last = builds.last().cloned().unwrap_or(Value::Null);
    let total = if mem.total > 0 { mem.total } else { last["mem_total_bytes"].as_u64().unwrap_or(0) };
    let reserve = 2048u64 << 20;
    // a job slot needs what a typical crate takes; the heavy ones are gated apart
    let mut light: Vec<u64> = crates.iter().map(|c| c.1).filter(|b| *b < HEAVY).collect();
    light.sort_unstable();
    let p90 = light.get(light.len() * 9 / 10).copied().unwrap_or(UNKNOWN_PEAK).max(UNKNOWN_PEAK);
    let heaviest = crates[0].1;
    let by_memory = ((total.saturating_sub(reserve + heaviest)) / p90).max(1) as usize;
    let threads = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(1);
    // more jobs than CPU threads gain nothing: memory only limits below that
    let safe_jobs = by_memory.min(threads.max(1));
    let memory_bound = by_memory < threads;
    let heavy: Vec<&(String, u64)> = crates.iter().filter(|c| c.1 >= HEAVY).collect();
    let mut hints = Vec::new();
    let swap_grew = builds.iter().filter_map(|b| b["swap_grew_bytes"].as_u64()).max().unwrap_or(0);
    let low = builds.iter().filter_map(|b| b["min_available_bytes"].as_u64()).min().unwrap_or(u64::MAX);
    let overlap = builds.iter().filter_map(|b| b["heavy_overlap_seconds"].as_u64()).max().unwrap_or(0);
    if swap_grew > 256 << 20 || low < reserve {
        hints.push(format!(
            "a watched build pushed {:.2} GiB into swap and left {:.2} GiB available at its lowest: put the RAM \
             gate in front of rustc (below), so heavy crates wait instead of swapping",
            gib(swap_grew),
            gib(if low == u64::MAX { 0 } else { low })
        ));
    }
    if overlap > 0 {
        hints.push(format!(
            "heavy crates (≥ 1 GiB each) compiled at the same time for {overlap} s: the gate staggers them"
        ));
    }
    if let Some(j) = jobs_now {
        if j > safe_jobs {
            hints.push(format!(
                "jobs = {j}, but {:.1} GiB of RAM holds about {safe_jobs} typical compilers ({:.2} GiB each) beside \
                 the heaviest crate: keep {j} with the gate, or lower jobs to {safe_jobs} without it",
                gib(total),
                gib(p90)
            ));
        }
    }
    if !memory_bound && swap_grew <= 256 << 20 && (low == u64::MAX || low >= reserve) {
        hints.push(format!(
            "memory is not what limits this machine's builds: {by_memory} typical compilers fit beside the heaviest \
             crate, more than its {threads} CPU threads; the gate stays off until a build runs short"
        ));
    }
    if heaviest >= total / 4 && total > 0 {
        hints.push(format!(
            "{} alone peaks at {:.2} GiB, a quarter of the machine: its levers (below) lower every build's peak",
            crates[0].0,
            gib(heaviest)
        ));
    }
    Ok(json!({
        "kind": "ram_plan", "profile": profile_path.display().to_string(), "profile_name": profile_name,
        "mem_total_gib": gib(total), "mem_available_gib": gib(mem.available), "crates_measured": crates.len(),
        "builds_watched": builds.len(), "last_build": last,
        "typical_crate_gib": gib(p90), "heaviest_gib": gib(heaviest), "safe_jobs_without_gate": safe_jobs,
        "heavy_crates": heavy.len(), "jobs_by_memory": by_memory, "cpu_threads": threads, "memory_bound": memory_bound,
        "heaviest": crates.iter().take(top).map(|(k, b)| {
            let mut row = Map::new();
            row.insert("crate".into(), json!(k));
            row.insert("gib".into(), json!(gib(*b)));
            if let Some(s) = profile["crates"][k.as_str()]["seconds"].as_f64() { row.insert("seconds".into(), json!(s)); }
            if *b >= HEAVY { row.insert("levers".into(), json!(levers(k, *b, profile_name))); }
            Value::Object(row)
        }).collect::<Vec<_>>(),
        "gate": {
            "how": format!("ln -sf \"$(command -v cargo-crust)\" ~/.local/bin/{GATE_NAME}; then build with \
                RUSTC_WRAPPER={GATE_NAME} CRUST_RAM_NEXT=sccache (or without CRUST_RAM_NEXT when no sccache)"),
            "env": {"CRUST_RAM_RESERVE_MB": "memory kept free (default 2048)",
                    "CRUST_RAM_MAX_WAIT_S": "longest a crate waits (default 600)",
                    "CRUST_RAM_PROFILE": "the profile (default ~/.cache/crust/ram-profile.json)"},
        },
        "hints": hints,
    }))
}

pub fn render_plan(v: &Value) {
    println!("CRust 12.1 — compiling within the RAM ({} crates measured over {} build(s))",
        v["crates_measured"], v["builds_watched"]);
    println!("RAM {} GiB, {} GiB available now · typical crate {} GiB · heaviest {} GiB · {} heavy crate(s) ≥ 1 GiB",
        v["mem_total_gib"], v["mem_available_gib"], v["typical_crate_gib"], v["heaviest_gib"], v["heavy_crates"]);
    println!("Safe jobs without the gate: {}", v["safe_jobs_without_gate"]);
    println!("Heaviest crates:");
    for c in v["heaviest"].as_array().into_iter().flatten() {
        let took = c["seconds"].as_f64().map(|s| format!(" · {s:.0} s")).unwrap_or_default();
        println!("  {:>6} GiB  {}{took}", c["gib"], c["crate"].as_str().unwrap_or("?"));
        for l in c["levers"].as_array().into_iter().flatten() {
            println!("             · {}: {} (cost: {})", l["lever"].as_str().unwrap_or(""),
                l["effect"].as_str().unwrap_or(""), l["cost"].as_str().unwrap_or(""));
        }
    }
    for h in v["hints"].as_array().into_iter().flatten().filter_map(Value::as_str) {
        println!("  hint: {h}");
    }
    println!("Gate: {}", v["gate"]["how"].as_str().unwrap_or(""));
}

pub fn render_watch(v: &Value) {
    let b = &v["build"];
    println!("CRust 12.1 — RAM watched for {} s: {} compilers, {} crates · together at most {} GiB ({} at once) · \
        lowest available {} GiB · swap grew {} GiB",
        b["seconds"], b["compilers_seen"], b["crates"], gib(b["peak_together_bytes"].as_u64().unwrap_or(0)),
        b["most_at_once"], gib(b["min_available_bytes"].as_u64().unwrap_or(0)),
        gib(b["swap_grew_bytes"].as_u64().unwrap_or(0)));
    for c in v["heaviest"].as_array().into_iter().flatten() {
        println!("  {:>6} GiB  {}", c["gib"], c["crate"].as_str().unwrap_or("?"));
    }
    println!("profile: {}", v["profile"].as_str().unwrap_or("?"));
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(v: &[&str]) -> Vec<String> {
        v.iter().map(|x| x.to_string()).collect()
    }

    #[test]
    fn meminfo_is_read_in_bytes() {
        let m = parse_meminfo("MemTotal:       40942304 kB\nMemAvailable:   27097692 kB\nSwapTotal: 2097148 kB\nSwapFree: 1048574 kB\n");
        assert_eq!(m.total, 40942304 * 1024);
        assert_eq!(m.available, 27097692 * 1024);
        assert_eq!(m.swap_used, 1048574 * 1024);
        assert_eq!(kb_field("VmHWM:\t  2048 kB\nVmRSS: 1024 kB", "VmHWM"), Some(2048 * 1024));
        assert_eq!(kb_field("VmHWMx: 1 kB", "VmHWM"), None);
    }

    #[test]
    fn the_crate_comes_from_the_command_line() {
        assert_eq!(crate_of(&s(&["--edition=2021", "--crate-name", "public_data_core", "src/lib.rs"])).as_deref(),
            Some("public_data_core"));
        assert_eq!(crate_of(&s(&["--crate-name", "build_script_build", "/r/crates/servo-x/build.rs"])).as_deref(),
            Some("servo-x (build script)"));
        assert_eq!(crate_of(&s(&["-vV"])), None);
    }

    #[test]
    fn a_link_is_named_by_its_binary() {
        assert_eq!(link_of(&s(&["-fuse-ld=mold", "-o", "/t/release/deps/macrocrawler-1a2b3c4d5e6f7a8b", "x.o"])).as_deref(),
            Some("link macrocrawler"));
        assert_eq!(link_of(&s(&["-c", "-o", "/t/build/x/out/shader.o", "a.c"])), None, "a C object is no link");
        assert_eq!(link_of(&s(&["--version"])), None);
        assert!(levers("link macrocrawler", 3 << 30, "release")[0]["lines"].as_str().unwrap().contains("strip"));
    }

    #[test]
    fn light_crates_never_wait_and_heavy_ones_wait_for_room() {
        let g = 1u64 << 30;
        assert!(admit(200 << 20, 0, 2 * g, 50 * g, 7), "light: always");
        assert!(admit(6 * g, g, 2 * g, 0, 0), "alone: always (it could never fit otherwise)");
        assert!(!admit(6 * g, 9 * g, 2 * g, 3 * g, 3), "6 + 2 + 3 > 9");
        assert!(admit(6 * g, 11 * g, 2 * g, 3 * g, 3));
    }

    #[test]
    fn running_compilers_claim_only_what_they_have_yet_to_take() {
        let profile = json!({"crates": {"big": {"peak_bytes": 5u64 << 30}}});
        let running = vec![
            Compiler { pid: 1, krate: "big".into(), rss: 2 << 30, hwm: 2 << 30 },
            Compiler { pid: 2, krate: "new".into(), rss: 300 << 20, hwm: 300 << 20 },
        ];
        assert_eq!(still_claimed(&profile, &running), 3 << 30); // unknown "new" already above its 256 MB guess
    }

    #[test]
    fn a_profile_keeps_each_crates_highest_peak_and_the_last_builds() {
        let mut p = load(Path::new("/no/such/profile.json"));
        let mut peaks = BTreeMap::new();
        peaks.insert("a".to_string(), 3u64 << 30);
        for i in 0..(KEEP_BUILDS + 3) {
            merge(&mut p, &peaks, json!({"n": i}));
        }
        peaks.insert("a".to_string(), 1u64 << 30);
        merge(&mut p, &peaks, json!({"n": "last"}));
        assert_eq!(predicted(&p, "a"), Some(3 << 30));
        assert_eq!(p["crates"]["a"]["last_bytes"], 1u64 << 30);
        assert_eq!(p["builds"].as_array().unwrap().len(), KEEP_BUILDS);
        assert_eq!(p["builds"][KEEP_BUILDS - 1]["n"], "last");
    }

    #[test]
    fn the_plan_names_heavy_crates_with_their_levers() {
        let dir = std::env::temp_dir().join(format!("crust-ram-{}", std::process::id()));
        let path = dir.join("p.json");
        let mut p = load(&path);
        let mut peaks = BTreeMap::new();
        peaks.insert("script_engine".to_string(), 7u64 << 30);
        peaks.insert("serde".to_string(), 300u64 << 20);
        merge(&mut p, &peaks, json!({"swap_grew_bytes": 1u64 << 30, "min_available_bytes": 1u64 << 30,
            "heavy_overlap_seconds": 12, "mem_total_bytes": 16u64 << 30}));
        save(&path, &p).unwrap();
        let laptop = Mem { total: 16 << 30, available: 10 << 30, swap_used: 0 };
        let v = plan_with(&path, "release", Some(64), 5, laptop).unwrap();
        assert!(v["safe_jobs_without_gate"].as_u64().unwrap() < 64);
        assert!(v["jobs_by_memory"].as_u64().unwrap() < 64);
        assert_eq!(v["heaviest"][0]["crate"], "script_engine");
        let levers = v["heaviest"][0]["levers"].as_array().unwrap();
        assert!(levers.iter().any(|l| l["lines"].as_str().unwrap().contains("[profile.release.package.script-engine]")));
        assert!(v["heaviest"][1].get("levers").is_none(), "a light crate gets no levers");
        let hints = v["hints"].as_array().unwrap();
        assert!(hints.iter().any(|h| h.as_str().unwrap().contains("swap")));
        assert!(hints.iter().any(|h| h.as_str().unwrap().contains("jobs = 64")));
        fs::remove_dir_all(&dir).unwrap();
        assert!(plan(&path, "release", None, 5).is_err(), "no profile: says how to make one");
    }
}
