#!/usr/bin/env python3
"""Sync the syntax-highlighting rules from microsoft/edit.

Microsoft Edit ships its grammar rules as `.lsh` files under
`crates/lsh/definitions/`. Those rules are compiled into bytecode by the
`lsh` crate at build time and executed by the file reader's highlighter.

This script downloads the rule files for a given upstream ref (default:
the v2.1.0 release that GitCharm's reader references) into
`languages/edit/`, together with the upstream README and MIT license.

Examples:
    scripts/sync_edit_highlights.py              # sync v2.1.0
    scripts/sync_edit_highlights.py --ref latest
    scripts/sync_edit_highlights.py --check      # CI: non-zero if stale
    scripts/sync_edit_highlights.py --source-dir /path/to/edit

Only the rule files are synced; the LSH compiler/runtime itself comes from
the `lsh` crate pinned in Cargo.toml.
"""

from __future__ import annotations

import argparse
import json
import os
import subprocess
import sys
import urllib.error
import urllib.request
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parent.parent
UPSTREAM = "microsoft/edit"
DEFAULT_REF = "v2.1.0"
DEFS_PREFIX = "crates/lsh/definitions/"
DEST_DEFAULT = REPO_ROOT / "languages" / "edit"


def _fetch(url: str) -> bytes:
    headers = {"User-Agent": "gitcharm-desktop-highlight-sync"}
    token = os.environ.get("GITHUB_TOKEN")
    if token:
        headers["Authorization"] = f"Bearer {token}"
    request = urllib.request.Request(url, headers=headers)
    try:
        with urllib.request.urlopen(request, timeout=60) as response:
            return response.read()
    except urllib.error.HTTPError as error:
        raise SystemExit(f"HTTP {error.code} while fetching {url}") from error
    except urllib.error.URLError as error:
        raise SystemExit(f"Could not reach {url}: {error.reason}") from error


def _remote_latest_ref() -> str:
    data = json.loads(
        _fetch(f"https://api.github.com/repos/{UPSTREAM}/releases/latest")
    )
    return data["tag_name"]


def _source_note(ref: str, tree: str) -> str:
    return (
        f"Source: https://github.com/{UPSTREAM}\n"
        f"Ref: {ref}\n"
        f"Tree: {tree}\n"
        "Files: crates/lsh/definitions/*.lsh, README.md, LICENSE\n"
        "\n"
        "Synced by scripts/sync_edit_highlights.py. Do not edit these files by\n"
        "hand — run the script instead. The rules are licensed under the MIT\n"
        "License (see LICENSE).\n"
    )


def collect_remote(ref: str) -> tuple[dict[str, bytes], str]:
    if ref == "latest":
        ref = _remote_latest_ref()
    tree_url = f"https://api.github.com/repos/{UPSTREAM}/git/trees/{ref}?recursive=1"
    tree = json.loads(_fetch(tree_url))
    entries = tree.get("tree", [])
    lsh_paths = sorted(
        entry["path"]
        for entry in entries
        if entry.get("type") == "blob"
        and entry["path"].startswith(DEFS_PREFIX)
        and entry["path"].endswith(".lsh")
    )
    if len(lsh_paths) < 10:
        raise SystemExit(
            f"Upstream tree for {ref!r} returned only {len(lsh_paths)} .lsh files; aborting"
        )
    raw = f"https://raw.githubusercontent.com/{UPSTREAM}/{ref}/"
    files: dict[str, bytes] = {}
    for path in lsh_paths:
        files[Path(path).name] = _fetch(raw + path)
    files["README.md"] = _fetch(raw + DEFS_PREFIX + "README.md")
    files["LICENSE"] = _fetch(raw + "LICENSE")
    return files, _source_note(ref, str(tree.get("sha", "")))


def collect_local(source: Path, ref: str) -> tuple[dict[str, bytes], str]:
    defs = source / "crates" / "lsh" / "definitions"
    if not defs.is_dir():
        raise SystemExit(f"{defs} does not look like a microsoft/edit checkout")
    lsh = sorted(defs.glob("*.lsh"))
    if len(lsh) < 10:
        raise SystemExit(f"Only found {len(lsh)} .lsh files in {defs}")
    files = {path.name: path.read_bytes() for path in lsh}
    files["README.md"] = (defs / "README.md").read_bytes()
    files["LICENSE"] = (source / "LICENSE").read_bytes()
    try:
        tree = subprocess.check_output(
            ["git", "-C", str(source), "rev-parse", "HEAD"], text=True
        ).strip()
    except (OSError, subprocess.CalledProcessError):
        tree = "unknown"
    return files, _source_note(ref, tree)


def sync(files: dict[str, bytes], note: str, dest: Path, check: bool) -> int:
    desired = dict(files)
    desired["SOURCE.txt"] = note.encode()
    existing: dict[str, bytes] = {}
    if dest.is_dir():
        existing = {path.name: path.read_bytes() for path in dest.iterdir() if path.is_file()}
    stale = sorted(
        name for name in existing if name.endswith(".lsh") and name not in desired
    )
    changed = sorted(
        name
        for name, data in desired.items()
        if existing.get(name) != data
    )
    if stale:
        changed.extend(f"delete {name}" for name in stale)

    rule_count = sum(1 for name in files if name.endswith(".lsh"))
    if not changed:
        print(f"{dest}: up to date ({rule_count} rule files)")
        return 0
    for name in changed:
        print(f"  {'remove' if name.startswith('delete ') else 'update'}: {name}")
    if check:
        print(f"{dest}: {len(changed)} change(s) available; run the sync script")
        return 1

    dest.mkdir(parents=True, exist_ok=True)
    for name, data in desired.items():
        (dest / name).write_bytes(data)
    for name in stale:
        (dest / name).unlink()
    print(f"{dest}: synced {rule_count} rule files from {UPSTREAM}")
    return 0


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "--ref",
        default=DEFAULT_REF,
        help=f"upstream git ref (tag/branch), or 'latest' (default: {DEFAULT_REF})",
    )
    parser.add_argument(
        "--source-dir",
        type=Path,
        help="read rules from a local microsoft/edit checkout instead of GitHub",
    )
    parser.add_argument("--check", action="store_true", help="report drift, do not write")
    parser.add_argument("--dest", type=Path, default=DEST_DEFAULT, help=argparse.SUPPRESS)
    args = parser.parse_args()

    if args.source_dir:
        files, note = collect_local(args.source_dir, args.ref)
    else:
        files, note = collect_remote(args.ref)
    return sync(files, note, args.dest, args.check)


if __name__ == "__main__":
    sys.exit(main())
