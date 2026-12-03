//! CRust 12.7 — `speed` and `time`: SpeedMeistro's capabilities for Rust code (APIPlanner's SpeedMeistro checks
//! Python; this checks Rust, and its findings go to the same Speed Lane through `api-p crust speed --lane`).
//!
//! `speed` reads the source (no build) for the runtime patterns that make a Rust program slow in ways the
//! compiler never warns about:
//! * `blocking-in-async`: std::fs, thread::sleep, a blocking `Command::output`/`status`, reqwest::blocking inside
//!   async code: the tokio worker thread stops for every task on it (tokio's docs: use tokio::fs,
//!   tokio::time::sleep, spawn_blocking);
//! * `await-in-loop`: a request awaited per loop item: N round trips one after another (SpeedMeistro's N+1);
//!   join_all / buffer_unordered runs them side by side;
//! * `regex-in-loop`: `Regex::new` inside a loop compiles the pattern every pass (regex's docs: compile once,
//!   in a LazyLock/OnceLock);
//! * `linear-membership`: `vec.contains(…)` inside a loop on a Vec: a linear search per item (a HashSet);
//! * `lock-across-await`: a std Mutex guard alive across `.await`: every other task waiting on that lock stalls
//!   (or the future isn't Send);
//! * `collect-to-count`: `.collect::<Vec<_>>().len()` allocates a Vec to count it (`.count()`).
//!
//! `time` runs a command N times and gives the median, as SpeedMeistro's `run` does.
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Instant;

#[derive(Clone, Copy, PartialEq, Debug)]
enum Block {
    Fn,
    AsyncFn,
    AsyncCode,
    Blocking,
    Loop,
    Other,
}

/// The code of a line without its `//` comment and with string contents blanked (so `"for {"` is no loop).
fn code_of(line: &str) -> String {
    let mut out = String::with_capacity(line.len());
    let (mut in_str, mut prev) = (false, ' ');
    let chars: Vec<char> = line.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if !in_str && c == '/' && chars.get(i + 1) == Some(&'/') {
            break;
        }
        if c == '"' && prev != '\\' {
            in_str = !in_str;
            out.push('"');
        } else if in_str {
            out.push(' ');
        } else {
            out.push(c);
        }
        prev = if c == '\\' && prev == '\\' { ' ' } else { c };
        i += 1;
    }
    out
}

fn kind_before_brace(text: &str) -> Block {
    let t = text.trim_start();
    let words = |w: &str| t.starts_with(w) || t.contains(&format!(" {w}"));
    if text.contains("spawn_blocking") {
        Block::Blocking
    } else if text.contains("async fn ") {
        Block::AsyncFn
    } else if text.contains("async move") || text.trim_end().ends_with("async") || text.contains("async {") {
        Block::AsyncCode
    } else if text.contains("fn ") {
        Block::Fn
    } else if t.starts_with("while let") && text.contains(".await") {
        // a worker loop (`while let Some(job) = rx.recv().await`): one job at a time on purpose
        Block::Other
    } else if t.starts_with("for ") || t.starts_with("while ") || t.starts_with("loop") || words("for ") && text.contains(" in ") {
        Block::Loop
    } else {
        Block::Other
    }
}

pub struct Finding {
    pub check: &'static str,
    pub line: usize,
    pub text: String,
}

const FIX: &[(&str, &str)] = &[
    ("blocking-in-async", "use tokio::fs / tokio::time::sleep / tokio::process, or move the call into tokio::task::spawn_blocking"),
    ("await-in-loop", "collect the futures and await them together (futures::future::join_all, or stream::iter(..).buffer_unordered(n))"),
    ("regex-in-loop", "compile it once: static RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(..).unwrap())"),
    ("linear-membership", "build a HashSet once before the loop and test membership in it"),
    ("lock-across-await", "end the guard before the .await (a block, or drop(guard)), or use tokio::sync::Mutex"),
    ("collect-to-count", "use .count() instead of collecting into a Vec to take its len()"),
];

/// Does this `let` keep a std lock guard (the line ends right after `.lock()` and its unwrap), rather than use
/// it for one call (`.lock().unwrap().push(x);` drops it at the `;`)? `.lock().await` is tokio's, fine.
pub fn holds_guard(t: &str) -> bool {
    let Some(at) = t.find(".lock()") else { return false };
    let tail = &t[at + ".lock()".len()..];
    matches!(tail, ";" | ".unwrap();" | "?;") || (tail.starts_with(".expect(") && tail.ends_with(");") && tail.matches('.').count() == 1)
}

/// The speed findings of one file's source.
pub fn check_source(src: &str) -> Vec<Finding> {
    let mut out = Vec::new();
    let mut stack: Vec<Block> = Vec::new();
    let mut vecs: Vec<(usize, String)> = Vec::new(); // (fn depth, name) of Vec bindings in open fns
    let mut guards: Vec<(usize, String)> = Vec::new(); // (stack depth at let, guard name)
    let lines: Vec<String> = src.lines().map(code_of).collect();
    for (n, raw) in src.lines().enumerate() {
        let line = lines[n].clone();
        let t = line.trim();
        let fn_at = stack.iter().rposition(|b| matches!(b, Block::Fn | Block::AsyncFn));
        let in_fn = |k: &[Block]| stack[fn_at.map(|i| i + 1).unwrap_or(0)..].iter().any(|b| k.contains(b));
        let in_async = (fn_at.is_some_and(|i| stack[i] == Block::AsyncFn) || in_fn(&[Block::AsyncCode]))
            && !in_fn(&[Block::Blocking]);
        // a loop counts only inside the same task: an `async move` block in a loop is a task of its own
        // (`supervisor.spawn(name, async move { … })`), and its awaits don't run one after another
        let task_at = stack.iter().rposition(|b| matches!(b, Block::Fn | Block::AsyncFn | Block::AsyncCode));
        let in_loop = stack[task_at.map(|i| i + 1).unwrap_or(0)..].contains(&Block::Loop);
        let mut add = |check: &'static str| out.push(Finding { check, line: n + 1, text: raw.trim().chars().take(160).collect() });
        // heavy file work only: deleting trees, reading and writing files, copying, listing; a metadata,
        // canonicalize or exists call is one quick syscall
        let blocking_fs = ["std::fs::remove_dir_all", "std::fs::read", "std::fs::write", "std::fs::copy",
            "std::fs::create_dir_all", "std::fs::File::open", "std::fs::File::create", "std::fs::remove_file",
            "std::fs::read_dir"].iter().any(|p| t.contains(p));
        if in_async && (blocking_fs || ["thread::sleep(", "reqwest::blocking", ".read_line("].iter().any(|p| t.contains(p)))
            || in_async && t.contains("Command::new(") && (t.contains(".output()") || t.contains(".status()")) && !t.contains(".await")
        {
            add("blocking-in-async");
        }
        // a request: an HTTP builder's `.send().await`, a fetch, a query; not a channel's `tx.send(x).await` nor
        // a pacer that waits on purpose
        let request = [".send().await", "fetch(", "fetch_", ".query(", "query_", ".execute("].iter().any(|p| t.contains(p))
            && !["tx.send", "sender.send", "pacer", "wait_for_slot", "sleep("].iter().any(|p| t.contains(p));
        if in_async && in_loop && t.contains(".await") && request {
            add("await-in-loop");
        }
        // a literal pattern recompiled every pass; a loop compiling a list of configured patterns once is fine
        if in_loop && (t.contains("Regex::new(\"") || t.contains("Regex::new(r\"") || t.contains("Regex::new(r#")) {
            add("regex-in-loop");
        }
        // the quadratic dedupe: `if !v.contains(x) { v.push(x) }` in a loop, on a Vec
        if in_loop {
            let ahead: String = lines.iter().skip(n).take(4).map(|l| l.as_str()).collect::<Vec<_>>().join("\n");
            // a list capped at a few items (`v.len() < 5`, a break at `v.len() >= 5`) never grows quadratic
            let around: String = lines.iter().skip(n.saturating_sub(1)).take(8).map(|l| l.as_str()).collect::<Vec<_>>().join("\n");
            for (_, name) in &vecs {
                let capped = around.contains(&format!("{name}.len() <")) || around.contains(&format!("{name}.len() >="));
                if t.contains(&format!("!{name}.contains(")) && ahead.contains(&format!("{name}.push(")) && !capped {
                    add("linear-membership");
                    break;
                }
            }
        }
        if t.contains(".collect::<Vec<") && t.contains(">>().len()") {
            add("collect-to-count");
        }
        if in_async && t.contains(".await") && !guards.is_empty() && !t.contains(".lock().await") {
            add("lock-across-await");
            guards.clear(); // one finding per guard
        }
        // bindings made on this line
        if let Some(rest) = t.strip_prefix("let ") {
            let rest = rest.trim_start_matches("mut ");
            let name: String = rest.chars().take_while(|c| c.is_alphanumeric() || *c == '_').collect();
            if !name.is_empty() {
                // declared a Vec: `: Vec<…>` or an initializer that starts as one (not a chain ending in collect)
                let init = rest.split_once('=').map(|(_, r)| r.trim_start()).unwrap_or("");
                let typed = rest.split_once('=').map(|(l, _)| l.contains(": Vec<")).unwrap_or(false);
                if typed || init.starts_with("vec![") || init.starts_with("Vec::new()") || init.starts_with("Vec::with_capacity") {
                    vecs.push((fn_at.unwrap_or(0), name.clone()));
                }
                if in_async && holds_guard(t) {
                    guards.push((stack.len(), name));
                }
            }
        }
        if t.contains("drop(") {
            guards.retain(|(_, g)| !t.contains(&format!("drop({g})")));
        }
        // braces: open with the kind the text before them says, close pops
        let mut before = String::new();
        for c in line.chars() {
            match c {
                '{' => {
                    stack.push(kind_before_brace(&before));
                    before.clear();
                }
                '}' => {
                    stack.pop();
                    guards.retain(|(d, _)| *d <= stack.len());
                    if !stack.iter().any(|b| matches!(b, Block::Fn | Block::AsyncFn)) {
                        vecs.clear();
                    }
                }
                _ => before.push(c),
            }
        }
    }
    out
}

fn rust_files(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(dir) else { return };
    for e in entries.flatten() {
        let path = e.path();
        let Ok(kind) = e.file_type() else { continue };
        if kind.is_dir() {
            let name = path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
            if name == "target" || name == "tests" || name == "benches" || name.starts_with('.') {
                continue; // test and bench code isn't the program's runtime
            }
            rust_files(&path, out);
        } else if path.extension().is_some_and(|x| x == "rs") {
            out.push(path);
        }
    }
}

/// Speed findings over every `.rs` under `root` (tests and benches left out), ranked by file.
pub fn analyze(root: &Path, top: usize) -> Value {
    let mut files = Vec::new();
    rust_files(root, &mut files);
    let mut by_check: BTreeMap<&'static str, Vec<Value>> = BTreeMap::new();
    let mut by_file: BTreeMap<String, usize> = BTreeMap::new();
    for f in &files {
        let Ok(src) = fs::read_to_string(f) else { continue };
        // a #[cfg(test)] module at the end of a file is test code too
        let src = src.split("\n#[cfg(test)]").next().unwrap_or(&src);
        let rel = f.strip_prefix(root).unwrap_or(f).display().to_string();
        for x in check_source(src) {
            *by_file.entry(rel.clone()).or_default() += 1;
            by_check.entry(x.check).or_default().push(json!({"file": rel, "line": x.line, "code": x.text}));
        }
    }
    let mut files_ranked: Vec<(String, usize)> = by_file.into_iter().collect();
    files_ranked.sort_by(|a, b| b.1.cmp(&a.1));
    let total: usize = by_check.values().map(Vec::len).sum();
    json!({
        "kind": "speed", "root": root.display().to_string(), "files_read": files.len(), "findings": total,
        "checks": FIX.iter().map(|(id, fix)| {
            let list = by_check.get(id).cloned().unwrap_or_default();
            json!({"check": id, "found": list.len(), "fix": fix, "items": list.into_iter().take(top).collect::<Vec<_>>()})
        }).collect::<Vec<_>>(),
        "worst_files": files_ranked.iter().take(top).map(|(f, n)| json!({"file": f, "findings": n})).collect::<Vec<_>>(),
    })
}

pub fn render(v: &Value) {
    println!("CRust 12.7 — speed (SpeedMeistro's checks for Rust): {} findings in {} files under {}",
        v["findings"], v["files_read"], v["root"].as_str().unwrap_or("?"));
    for c in v["checks"].as_array().into_iter().flatten() {
        println!("\n[{}] {} · fix: {}", c["check"].as_str().unwrap_or("?"), c["found"], c["fix"].as_str().unwrap_or(""));
        for i in c["items"].as_array().into_iter().flatten().take(6) {
            println!("    {}:{}  {}", i["file"].as_str().unwrap_or("?"), i["line"], i["code"].as_str().unwrap_or(""));
        }
    }
    println!("\nWorst files:");
    for f in v["worst_files"].as_array().into_iter().flatten().take(8) {
        println!("  {:>4}  {}", f["findings"], f["file"].as_str().unwrap_or("?"));
    }
}

/// Runs `argv` `runs` times; the median, fastest and slowest in milliseconds, and the exit codes.
pub fn time(argv: &[String], runs: usize) -> Result<Value, String> {
    let (cmd, args) = argv.split_first().ok_or("time needs a command after --")?;
    let mut ms = Vec::new();
    let mut codes = Vec::new();
    for _ in 0..runs.max(1) {
        let start = Instant::now();
        let status = std::process::Command::new(cmd).args(args)
            .stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null())
            .status().map_err(|e| format!("{cmd} did not run: {e}"))?;
        ms.push(start.elapsed().as_secs_f64() * 1000.0);
        codes.push(status.code().unwrap_or(-1));
    }
    let mut sorted = ms.clone();
    sorted.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let round = |x: f64| (x * 10.0).round() / 10.0;
    Ok(json!({"kind": "time", "command": argv.join(" "), "runs": ms.len(),
              "median_ms": round(sorted[sorted.len() / 2]), "min_ms": round(sorted[0]),
              "max_ms": round(sorted[sorted.len() - 1]), "exit_codes": codes,
              "all_ok": codes.iter().all(|c| *c == 0)}))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn checks(src: &str) -> Vec<&'static str> {
        check_source(src).into_iter().map(|f| f.check).collect()
    }

    #[test]
    fn blocking_calls_count_only_inside_async_code_and_not_in_spawn_blocking() {
        let src = "async fn a() {\n    let p = std::fs::Permissions::from_mode(0o700);\n    let t = std::fs::read_to_string(\"x\");\n    tokio::task::spawn_blocking(move || {\n        std::thread::sleep(d);\n    });\n}\nfn b() {\n    std::fs::read(\"y\");\n}\n";
        assert_eq!(checks(src), vec!["blocking-in-async"]);
        assert_eq!(check_source(src)[0].line, 3);
    }

    #[test]
    fn a_request_awaited_per_item_and_a_regex_per_pass_are_found() {
        let src = "async fn crawl(urls: Vec<String>) {\n    for u in urls {\n        let r = client.get(&u).send().await;\n        let re = Regex::new(\"a+\").unwrap();\n        tx.send(r).await;\n        let c = Regex::new(pattern);\n    }\n    while let Some(job) = rx.recv().await {\n        fetch_one(job).await;\n    }\n}\n";
        assert_eq!(checks(src), vec!["await-in-loop", "regex-in-loop"], "a channel send, a configured pattern and a worker loop are fine");
    }

    #[test]
    fn vec_membership_in_a_loop_and_collect_to_count_are_found() {
        let src = "fn f(items: &[u32]) -> usize {\n    let mut seen = Vec::new();\n    let set: BTreeSet<u32> = items.iter().copied().collect::<Vec<_>>().into_iter().collect();\n    for i in items {\n        if !seen.contains(i) {\n            seen.push(*i);\n        }\n        if !set.contains(i) { }\n    }\n    items.iter().filter(|x| **x > 1).collect::<Vec<_>>().len()\n}\n";
        assert_eq!(checks(src), vec!["linear-membership", "collect-to-count"]);
    }

    #[test]
    fn a_std_lock_guard_alive_across_await_is_found_and_a_dropped_one_is_not() {
        let held = "async fn f(m: &std::sync::Mutex<u32>) {\n    let g = m.lock().unwrap();\n    tick().await;\n}\n";
        assert_eq!(checks(held), vec!["lock-across-await"]);
        let dropped = "async fn f(m: &std::sync::Mutex<u32>) {\n    let g = m.lock().unwrap();\n    drop(g);\n    tick().await;\n}\n";
        assert!(checks(dropped).is_empty());
        let scoped = "async fn f(m: &std::sync::Mutex<u32>) {\n    {\n        let g = m.lock().unwrap();\n    }\n    tick().await;\n}\n";
        assert!(checks(scoped).is_empty());
    }

    #[test]
    fn only_a_kept_guard_is_a_guard() {
        assert!(holds_guard("let g = m.lock().unwrap();"));
        assert!(holds_guard("let g = m.lock().expect(\"  \");"));
        assert!(!holds_guard("let n = m.lock().unwrap().len();"));
        assert!(!holds_guard("let g = m.lock().await;"));
    }

    #[test]
    fn a_task_spawned_per_item_is_no_sequential_await_and_a_quick_syscall_is_no_stall() {
        let src = "async fn run(jobs: Vec<Job>) {\n    for job in jobs {\n        supervisor.spawn(name, async move {\n            let a = fetcher.fetch_attempt(&job.url).await;\n        });\n    }\n    let m = std::fs::symlink_metadata(p);\n    let c = std::fs::canonicalize(p);\n}\n";
        assert!(checks(src).is_empty(), "{:?}", checks(src));
    }

    #[test]
    fn a_capped_list_is_no_quadratic_dedupe() {
        let src = "fn f(links: &[String]) {\n    let mut out = Vec::new();\n    for l in links {\n        if !out.contains(l) {\n            out.push(l.clone());\n        }\n        if out.len() >= 5 {\n            break;\n        }\n    }\n}\n";
        assert!(checks(src).is_empty(), "{:?}", checks(src));
    }

    #[test]
    fn strings_and_comments_are_not_code() {
        assert!(checks("async fn f() {\n    let s = \"std::fs::read\"; // std::fs::write\n}\n").is_empty());
    }

    #[test]
    fn time_gives_the_median_of_the_runs() {
        let v = time(&["true".to_string()], 3).unwrap();
        assert_eq!(v["runs"], 3);
        assert!(v["all_ok"].as_bool().unwrap());
        assert!(time(&[], 3).is_err());
    }
}
