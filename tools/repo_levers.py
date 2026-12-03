"""Every repo's real build settings: root Cargo.toml [profile.*] + [workspace] resolver, .cargo/config(.toml)
[build]/[target]/[env]/[alias], rust-toolchain, nextest config. Values, not just presence."""
import json
import sys
import tomllib
from pathlib import Path

ROOT = Path(sys.argv[1])
OUT = Path(sys.argv[2])


def load(path: Path) -> dict:
    try:
        return tomllib.loads(path.read_text(errors="replace"))
    except (OSError, tomllib.TOMLDecodeError) as exc:
        return {"__error__": f"{type(exc).__name__}: {exc}"[:160]}


rows = []
for repo in sorted(p for p in ROOT.iterdir() if p.is_dir() and not p.name.startswith(".")):
    row: dict = {"repo": repo.name}
    cargo = repo / "Cargo.toml"
    if cargo.exists():
        data = load(cargo)
        row["profiles"] = data.get("profile", {})
        ws = data.get("workspace", {})
        row["resolver"] = ws.get("resolver") or data.get("package", {}).get("resolver")
        row["members"] = len(ws.get("members", []) or [])
        row["workspace_deps"] = len(ws.get("dependencies", {}) or {})
        row["workspace_lints"] = sorted((ws.get("lints") or {}).keys())
        if "__error__" in data:
            row["cargo_error"] = data["__error__"]
    for name in ("config.toml", "config"):
        cfg = repo / ".cargo" / name
        if cfg.exists():
            data = load(cfg)
            row["cargo_config"] = {k: data[k] for k in ("build", "target", "env", "alias", "profile", "net",
                                                          "unstable", "__error__") if k in data}
            break
    for name in ("rust-toolchain.toml", "rust-toolchain"):
        tc = repo / name
        if tc.exists():
            text = tc.read_text(errors="replace")
            row["toolchain"] = load(tc).get("toolchain", {}) if name.endswith(".toml") else {"channel": text.strip()}
            break
    nx = repo / ".config" / "nextest.toml"
    if nx.exists():
        data = load(nx)
        row["nextest"] = {"profiles": sorted((data.get("profile") or {}).keys()),
                          "test_groups": sorted((data.get("test-groups") or {}).keys())}
    rows.append(row)
OUT.write_text(json.dumps(rows, indent=1, ensure_ascii=False, default=str))
print(len(rows))
