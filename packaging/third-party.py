#!/usr/bin/env python3
"""Writes THIRD_PARTY_LICENSES.txt: the licence texts of everything built into
the Linux and Windows programs."""
import json
import pathlib
import subprocess

ROOT = pathlib.Path(__file__).resolve().parent.parent
TARGETS = ["x86_64-unknown-linux-gnu", "x86_64-pc-windows-msvc"]
NAMES = ("license", "licence", "copying", "notice", "unlicense", "ofl", "ufl")


def shipped():
    """Crates linked into the program for any target, without test-only ones."""
    found = {}
    for target in TARGETS:
        data = json.loads(subprocess.check_output(
            ["cargo", "metadata", "--format-version", "1", "--locked", "--filter-platform", target], cwd=ROOT))
        packages = {p["id"]: p for p in data["packages"]}
        nodes = {n["id"]: n for n in data["resolve"]["nodes"]}
        todo, seen = [data["resolve"]["root"]], set()
        while todo:
            node = todo.pop()
            if node in seen:
                continue
            seen.add(node)
            todo += [d["pkg"] for d in nodes[node]["deps"] if any(k["kind"] is None for k in d["dep_kinds"])]
        for node in seen - {data["resolve"]["root"]}:
            found[node] = packages[node]
    return sorted(found.values(), key=lambda p: (p["name"], p["version"]))


def texts(package):
    folder = pathlib.Path(package["manifest_path"]).parent
    files = sorted(f for f in folder.rglob("*") if f.is_file() and f.name.lower().startswith(NAMES))
    return [(f.relative_to(folder).as_posix(), f.read_text(errors="replace").replace("\r\n", "\n").strip())
            for f in files
            # A crate offered under a choice of licences is used under the
            # permissive one, so the other's text is not reproduced.
            if "gpl" not in f.name.lower()]


def upstream(package):
    """Some projects publish crates without the licence file their repository
    has; copies of those are kept in packaging/licenses."""
    repository = (package.get("repository") or "").lower()
    for owner, name in [("emilk/egui", "egui"), ("accesskit/accesskit", "accesskit"), ("aclysma/profiling", "profiling")]:
        if owner in repository:
            return [(f"{name}-MIT.txt", kept(f"{name}-MIT.txt"))]
    return []


def kept(name):
    return (ROOT / "packaging/licenses" / name).read_text().replace("\r\n", "\n").strip()


def main():
    crates = shipped()
    # Many crates carry the very same text: print each once, with its users.
    by_text, bare = {}, []
    for crate in crates:
        label = f'{crate["name"]} {crate["version"]} ({crate.get("license") or "see files"})'
        found = texts(crate) or upstream(crate)
        if not found:
            bare.append((label, crate))
        for _, text in found:
            by_text.setdefault(text, []).append(label)
    out = ["SumTimer is built from the following open-source components.", ""]
    inter = (ROOT / "assets/LICENSE.txt").read_text().strip()
    by_text.setdefault(inter, []).append("Inter font (OFL-1.1)")
    # Code that is in the program but is not named by any crate's licence files.
    by_text.setdefault(kept("accesskit-chromium.txt"), []).append("Parts of AccessKit, derived from Chromium (BSD-3-Clause)")
    by_text.setdefault(kept("rust-MIT.txt"), []).append("The Rust standard library (MIT OR Apache-2.0)")
    # Crates the standard library itself is built from, for crash reports.
    for name in ["addr2line", "gimli", "object", "rustc-demangle"]:
        by_text.setdefault(kept(f"std-{name}-MIT.txt"), []).append(f"{name}, inside the Rust standard library (MIT)")
    by_text.setdefault("This software is based in part on the work of the Independent JPEG Group.",
                       []).append("JPEG support")
    for text, users in sorted(by_text.items(), key=lambda item: sorted(set(item[1]))):
        out += ["=" * 78, *sorted(set(users)), "-" * 78, text, ""]
    if bare:
        out += ["=" * 78, "Published without a licence file; used under the licence named:", "-" * 78]
        out += [f'{label}: by {", ".join(c["authors"]) or "its authors"}, {c.get("repository") or ""}'
                for label, c in bare]
    (ROOT / "THIRD_PARTY_LICENSES.txt").write_text("\n".join(out).rstrip() + "\n", newline="\n")
    print(f"{len(crates)} crates, {len(bare)} without a licence file")


if __name__ == "__main__":
    main()
