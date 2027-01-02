"""Writes the licenses of all third-party code in the released program into one file.

python tools/licenses/collect.py --target x86_64-pc-windows-msvc --output THIRD-PARTY-LICENSES.txt
python tools/licenses/collect.py --check

Without a license text for each part the script fails. The texts come from the crates
themselves. `texts/` holds those that a crate does not bring along, see `TEXTS`.
"""

import argparse
import html
import json
import re
import subprocess
import sys
import textwrap
from dataclasses import dataclass, field
from pathlib import Path

HERE = Path(__file__).parent
ROOT = HERE.parent.parent

# The targets of .github/workflows/release.yml
TARGETS = (
    "x86_64-pc-windows-msvc",
    "x86_64-unknown-linux-gnu",
    "aarch64-apple-darwin",
    "x86_64-apple-darwin",
)

LICENSE_FILE = re.compile(r"(un)?licen[cs]e|copying|copyright|notice", re.IGNORECASE)
NOT_A_TEXT = {".rs", ".py", ".js", ".json", ".toml", ".html", ".xml", ".yml", ".yaml"}
# Folders with files that do not end up in the program
NOT_SHIPPED = {"tests", "test", "benches", "examples", "assets", "target", "wasm32-uu"}

# License files with unusual names
MORE_FILES = {"epaint_default_fonts": ["fonts/*.txt"]}

# Texts for crates that contain none, and for code of others inside of the crates
TEXTS = {
    "accesskit": "accesskit.txt",
    "block2": "objc2.txt",
    "dispatch": "objc2.txt",
    "ecolor": "egui.txt",
    "egui": "egui.txt",
    "egui-wgpu": "egui.txt",
    "egui-winit": "egui.txt",
    "emath": "egui.txt",
    "embedded-graphics-core": "embedded-graphics.txt",
    "epaint": "egui.txt",
    "manifold3d-sys": "manifold.txt",
    "meshopt": "meshopt.txt",
    "mlua-sys": "mlua.txt",
    "objc-sys": "objc2.txt",
    "objc2": "objc2.txt",
    "objc2-app-kit": "objc2.txt",
    "objc2-core-foundation": "objc2.txt",
    "objc2-core-graphics": "objc2.txt",
    "objc2-encode": "objc2.txt",
    "objc2-foundation": "objc2.txt",
    "objc2-metal": "objc2.txt",
    "objc2-quartz-core": "objc2.txt",
    "profiling": "profiling.txt",
    "spirv": "spirv.txt",
    "ufbx": "ufbx.txt",
    "wayland-protocols-plasma": "wayland-protocols-plasma.txt",
}

# The build script of this crate downloads its library, so nothing in the crate shows when
# the library takes in code of others. After an update, compare texts/manifold.txt with the
# notices in the sources of Manifold (target/*/build/manifold3d-sys-*/out/manifold-src).
REVIEWED = {"manifold3d-sys": "4.0.1"}

# Crates that only the build scripts use, but whose sources get compiled into the program
COMPILED_IN = ("luau0-src",)

# Libraries of Rust that are its own code, and the one that only tests use
RUST_ITSELF = {
    "alloc",
    "compiler_builtins",
    "core",
    "getopts",
    "panic_abort",
    "panic_unwind",
    "proc_macro",
    "profiler_builtins",
    "std",
    "std_detect",
    "sysroot",
    "test",
    "unwind",
}


class Problem(Exception):
    """Something is missing for a complete list."""


@dataclass
class Part:
    """One library in the program."""

    name: str
    version: str
    license: str
    url: str
    authors: list[str] = field(default_factory=list)
    texts: list[str] = field(default_factory=list)


def run(*command):
    done = subprocess.run(command, cwd=ROOT, stdout=subprocess.PIPE, check=True)
    return done.stdout.decode("utf-8")


def read(path):
    data = path.read_bytes()
    try:
        text = data.decode("utf-8-sig")
    except UnicodeDecodeError:
        text = data.decode("cp1252")
    return tidy(text)


def tidy(text):
    lines = [line.rstrip() for line in text.replace("\f", "").splitlines()]
    return "\n".join(lines).strip("\n")


def license_files(folder, more=()):
    """The license files of a crate, also those of code of others in its subfolders."""
    found = []
    for path in sorted(folder.rglob("*")):
        inside = path.relative_to(folder)
        if NOT_SHIPPED.intersection(inside.parts[:-1]) or not path.is_file():
            continue
        named = LICENSE_FILE.match(path.name) and path.suffix.lower() not in NOT_A_TEXT
        if named or any(inside.match(pattern) for pattern in more):
            found.append(path)
    return found


def tree_names(tree):
    """Name and version of each crate in the output of `cargo tree --prefix none`."""
    lines = (line.split() for line in tree.splitlines() if line.strip())
    return {(words[0], words[1].removeprefix("v")) for words in lines}


def crates(target):
    """The crates from elsewhere that the program contains on a target, and its own version."""
    options = ("--locked", "--format-version", "1", "--filter-platform", target)
    packages = json.loads(run("cargo", "metadata", *options))["packages"]
    options = ("--locked", "--target", target, "--edges", "normal", "--prefix", "none")
    shipped = tree_names(run("cargo", "tree", "--package", "clai", *options, "--format", "{p}"))
    parts = []
    for package in packages:
        name, version = package["name"], package["version"]
        if package["source"] is None:
            continue
        if (name, version) not in shipped and name not in COMPILED_IN:
            continue
        if REVIEWED.get(name, version) != version:
            raise Problem(
                f"{name} is now {version}: review texts/{TEXTS[name]}, then update REVIEWED"
            )
        folder = Path(package["manifest_path"]).parent
        texts = [read(path) for path in license_files(folder, MORE_FILES.get(name, ()))]
        if name in TEXTS:
            texts.append(read(HERE / "texts" / TEXTS[name]))
        parts.append(
            Part(
                name,
                version,
                package["license"] or "see the text",
                package["repository"] or f"https://crates.io/crates/{name}",
                [re.sub(r"\s*<.*?>", "", author) for author in package["authors"]],
                texts,
            )
        )
    own = next(package["version"] for package in packages if package["name"] == "clai")
    return parts, own


def xatlas():
    """The library whose sources are in this repository."""
    texts = [
        read(ROOT / "crates/clai-xatlas/vendor/LICENSE"),
        read(HERE / "texts/xatlas.txt"),
    ]
    return Part("xatlas", "", "MIT", "https://github.com/jpcy/xatlas", [], texts)


def standard_library(target):
    """The Rust standard library and the crates in it, from the notices that Rust comes with."""
    docs = Path(run("rustc", "--print", "sysroot").strip()) / "share/doc/rust"
    libraries = Path(run("rustc", "--print", "target-libdir", "--target", target).strip())
    if not libraries.is_dir():
        # For --check, which also runs for targets that are not installed
        libraries = Path(run("rustc", "--print", "target-libdir").strip())
    linked = {path.name.removeprefix("lib").rpartition("-")[0] for path in libraries.glob("*.rlib")}
    linked = {name for name in linked - RUST_ITSELF if not name.startswith("rustc_std_workspace")}
    licenses = {path.stem: read(path) for path in (docs / "licenses").glob("*.txt")}
    page = (docs / "COPYRIGHT-library.html").read_text(encoding="utf-8")
    version = run("rustc", "--version").split()[1]
    url = "https://github.com/rust-lang/rust"
    notices = in_tree_notices(page, licenses)
    parts = [Part("Rust standard library", version, "MIT OR Apache-2.0", url, [], notices)]
    found = crate_notices(page)
    if linked - found.keys():
        # The page does not name all crates, but the one of the compiler does
        found = crate_notices((docs / "COPYRIGHT.html").read_text(encoding="utf-8")) | found
    for name in sorted(linked):
        if name not in found:
            raise Problem(f"no notice for {name} in the Rust standard library")
        crate, names, texts = found[name]
        label = f"{crate} (in the Rust standard library)"
        parts.append(Part(label, "", names, f"https://crates.io/crates/{crate}", [], texts))
    return parts


def in_tree_notices(page, licenses):
    """What a copyright page of Rust says about its own files, and the licenses it names."""
    own = page.partition('<h2 id="in-tree-files">')[2]
    own, marker, _ = own.partition('<h2 id="out-of-tree-dependencies">')
    if not marker:
        raise Problem("the copyright page of the Rust standard library has a new structure")
    lines = (line.strip() for line in html.unescape(re.sub(r"<[^>]+>", "", own)).splitlines())
    used = [text for name, text in sorted(licenses.items()) if name in own]
    return ["\n".join(line for line in lines if line), *used]


def crate_notices(page):
    """Name, license and texts of each crate on a copyright page of Rust, all versions in one."""
    crates = {}
    for section in page.split("<h3>")[1:]:
        title = re.search(r"([\w-]+?)-\d", html.unescape(section.partition("</h3>")[0]))
        names = re.search(r"<b>License:</b>(.*?)</p>", section, re.DOTALL)
        if not title or not names:
            raise Problem("the copyright page of the Rust standard library has a new structure")
        crate = title[1]
        names = html.unescape(names[1]).strip()
        texts = re.findall(r"<pre>(.*?)</pre>", section, re.DOTALL)
        entry = crates.setdefault(crate.replace("-", "_"), (crate, names, []))
        entry[2].extend(tidy(html.unescape(text)) for text in texts)
    return crates


def report(title, parts):
    """The list of all parts, then each different text once."""
    missing = [f"{part.name} {part.version}" for part in parts if not any(part.texts)]
    if missing:
        raise Problem("no license text for " + ", ".join(missing) + ": add it to texts/ and TEXTS")
    texts, users = {}, {}
    lines = [title, "=" * len(title), ""]
    lines += ["The program is built from these libraries. Their license texts follow below.", ""]
    for part in sorted(parts, key=lambda part: (part.name.lower(), part.version)):
        label = f"{part.name} {part.version}".strip()
        numbers = []
        for text in filter(None, part.texts):
            # The same text often differs only in its line breaks
            number, _ = texts.setdefault(" ".join(text.split()), (len(texts) + 1, text))
            if number not in numbers:
                numbers.append(number)
                users.setdefault(number, []).append(label)
        lines.append(f"{label}: {part.license}")
        lines.append(f"    {part.url}")
        if part.authors:
            lines.append(f"    Authors: {', '.join(part.authors)}")
        lines.append(f"    Texts: {', '.join(map(str, numbers))}")
    for number, text in texts.values():
        heading = textwrap.wrap(f"Text {number}, for {', '.join(users[number])}", 80)
        lines += ["", "=" * 80, *heading, "=" * 80, "", text]
    return "\n".join(lines) + "\n"


def collect(target):
    """The finished file for a target and the names of its crates."""
    parts, version = crates(target)
    names = {part.name for part in parts}
    title = f"Third-party software in ClAI {version} for {target}"
    return report(title, [*parts, xatlas(), *standard_library(target)]), names


def main():
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--target", choices=TARGETS)
    parser.add_argument("--output", type=Path)
    parser.add_argument("--check", action="store_true", help="test all targets, write nothing")
    options = parser.parse_args()
    if options.check == bool(options.target and options.output):
        parser.error("use either --check or --target with --output")
    try:
        if options.check:
            names = set().union(*(collect(target)[1] for target in TARGETS))
            unused = sorted(TEXTS.keys() - names)
            if unused:
                raise Problem("not in the program, remove from TEXTS: " + ", ".join(unused))
            print("Each library has its license text.")
        else:
            text, _ = collect(options.target)
            options.output.write_text(text, encoding="utf-8", newline="\n")
    except Problem as problem:
        sys.exit(f"error: {problem}")


if __name__ == "__main__":
    main()
