"""One compact block per repo: what it is, license, size, workspace shape, build-tooling signals."""
import json
import os
import re
import subprocess
import sys
from pathlib import Path

ROOT = Path(sys.argv[1])
OUT = Path(sys.argv[2])
SKIP = {".git", "target", "node_modules", "vendor", "third_party"}


def readme_lead(repo: Path) -> str:
    for name in ("README.md", "README.rst", "README", "readme.md", "README.adoc"):
        f = repo / name
        if f.exists():
            text = f.read_text(errors="replace")
            text = re.sub(r"<[^>]+>|!\[[^\]]*\]\([^)]*\)|\[!\[.*?\)\]\(.*?\)", " ", text)
            paras = [p.strip() for p in re.split(r"\n\s*\n", text) if p.strip()]
            for p in paras:
                if p.startswith(("#", "[", "|", "```", "<", "---", "===")) or len(p) < 40:
                    continue
                return re.sub(r"\s+", " ", p)[:420]
    return ""


def license_of(repo: Path) -> str:
    names = [p.name for p in repo.iterdir() if re.match(r"(?i)^(licen[cs]e|copying)", p.name)]
    cargo = repo / "Cargo.toml"
    lic = ""
    if cargo.exists():
        m = re.search(r'^\s*license\s*=\s*"([^"]+)"', cargo.read_text(errors="replace"), re.M)
        lic = m.group(1) if m else ""
    return lic or ",".join(sorted(names)) or "none found"


def shape(repo: Path) -> dict:
    manifests = 0
    rs_lines = 0
    rs_files = 0
    build_rs = 0
    proc_macro = 0
    for top, dirs, files in os.walk(repo):
        dirs[:] = [d for d in dirs if d not in SKIP and not d.startswith(".")]
        for f in files:
            if f == "Cargo.toml":
                manifests += 1
                try:
                    if "proc-macro = true" in (Path(top) / f).read_text(errors="replace"):
                        proc_macro += 1
                except OSError:
                    pass
            elif f == "build.rs":
                build_rs += 1
            elif f.endswith(".rs"):
                rs_files += 1
                if rs_files <= 20000:
                    try:
                        with open(os.path.join(top, f), "rb") as h:
                            rs_lines += h.read().count(b"\n")
                    except OSError:
                        pass
    cfg = repo / ".cargo" / "config.toml"
    if not cfg.exists():
        cfg = repo / ".cargo" / "config"
    cfg_text = cfg.read_text(errors="replace") if cfg.exists() else ""
    root_toml = (repo / "Cargo.toml").read_text(errors="replace") if (repo / "Cargo.toml").exists() else ""
    levers = []
    for key, pat in [("linker", r"linker|fuse-ld|mold|lld"), ("rustflags", r"rustflags"),
                     ("codegen-units", r"codegen-units"), ("lto", r"\blto\b"), ("debug", r"^\s*debug\s*="),
                     ("split-debuginfo", r"split-debuginfo"), ("incremental", r"incremental"),
                     ("hakari", r"hakari|workspace-hack"), ("resolver", r"resolver\s*="),
                     ("profile.dev.package", r"profile\.dev\.package"), ("alias", r"\[alias\]")]:
        if re.search(pat, cfg_text + "\n" + root_toml, re.M):
            levers.append(key)
    nextest = (repo / ".config" / "nextest.toml").exists()
    commits = subprocess.run(["git", "-C", str(repo), "rev-list", "--count", "HEAD"], capture_output=True,
                             text=True).stdout.strip()
    last = subprocess.run(["git", "-C", str(repo), "log", "-1", "--format=%cs"], capture_output=True,
                          text=True).stdout.strip()
    return {"manifests": manifests, "rs_files": rs_files, "rs_lines": rs_lines, "build_rs": build_rs,
            "proc_macro_crates": proc_macro, "levers": levers, "nextest_config": nextest,
            "commits": commits, "last_commit": last}


rows = []
for repo in sorted(p for p in ROOT.iterdir() if p.is_dir() and not p.name.startswith(".")):
    row = {"repo": repo.name, "about": readme_lead(repo), "license": license_of(repo)}
    row.update(shape(repo))
    rows.append(row)
OUT.write_text(json.dumps(rows, indent=1, ensure_ascii=False))
print(len(rows), "repos")
