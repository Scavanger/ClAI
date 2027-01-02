"""Run the tests with: python -m unittest discover tools/licenses"""

import tempfile
import unittest
from pathlib import Path

import collect

PAGE = """
<h2>Table of Contents</h2> <a href="#in-tree-files">In-tree files</a>
<h2 id="in-tree-files">In-tree files</h2>
<p><b>File/Directory:</b> <code>.</code></p>
<p><b>License:</b> MIT</p>
<h2 id="out-of-tree-dependencies">Out-of-tree dependencies</h2>
<h3>📦 cfg-if-1.0.4</h3>
<p><b>License:</b> MIT OR Apache-2.0</p>
<details><pre>
Permission for &#34;cfg-if&#34;
    </pre></details>
<h3>📦 cfg-if-1.0.0</h3>
<p><b>License:</b> MIT</p>
<details><pre>An older text</pre></details>
"""


def part(name, *texts):
    return collect.Part(name, "1.0", "MIT", "https://example.com", [], list(texts))


class Files(unittest.TestCase):
    def found(self, *paths, more=()):
        with tempfile.TemporaryDirectory() as folder:
            for path in paths:
                file = Path(folder, path)
                file.parent.mkdir(parents=True, exist_ok=True)
                file.write_text("text")
            files = collect.license_files(Path(folder), more)
            return [file.relative_to(folder).as_posix() for file in files]

    def test_finds_the_usual_names_also_in_subfolders(self):
        names = ["COPYING.LIB", "LICENSE-MIT", "NOTICE", "UNLICENSE", "licence.md"]
        names.append("third-party/LICENSE")
        self.assertCountEqual(self.found(*names, "README.md", "src/lib.rs"), names)

    def test_skips_sources_and_files_of_tests(self):
        self.assertEqual(self.found("src/copying.rs", "tests/font/LICENSE.txt"), [])

    def test_finds_files_with_unusual_names_on_request(self):
        paths = ("fonts/OFL.txt", "fonts/Hack.ttf")
        self.assertEqual(self.found(*paths, more=["fonts/*.txt"]), ["fonts/OFL.txt"])


class Crates(unittest.TestCase):
    def test_reads_the_output_of_cargo_tree(self):
        tree = "clai v0.8.0 (/clai)\nserde v1.0.2\nsyn v2.0.1 (proc-macro) (*)\n\nserde v1.0.2 (*)\n"
        names = {("clai", "0.8.0"), ("serde", "1.0.2"), ("syn", "2.0.1")}
        self.assertEqual(collect.tree_names(tree), names)

    def test_all_fixed_texts_exist(self):
        files = {path.name for path in (collect.HERE / "texts").iterdir()}
        self.assertEqual(files, {*collect.TEXTS.values(), "xatlas.txt"})


class StandardLibrary(unittest.TestCase):
    def test_reads_its_own_notices(self):
        licenses = {"MIT": "the MIT text", "ISC": "the ISC text"}
        notes, *texts = collect.in_tree_notices(PAGE, licenses)
        self.assertEqual(notes, "In-tree files\nFile/Directory: .\nLicense: MIT")
        self.assertEqual(texts, ["the MIT text"])

    def test_joins_the_versions_of_a_crate(self):
        texts = ['Permission for "cfg-if"', "An older text"]
        expected = {"cfg_if": ("cfg-if", "MIT OR Apache-2.0", texts)}
        self.assertEqual(collect.crate_notices(PAGE), expected)

    def test_notices_a_changed_page(self):
        with self.assertRaises(collect.Problem):
            collect.in_tree_notices("<h1>New</h1>", {})
        with self.assertRaises(collect.Problem):
            collect.crate_notices("<h3>new</h3>")


class Report(unittest.TestCase):
    def test_writes_the_same_text_once(self):
        report = collect.report("Title", [part("b", "one\ntext"), part("a", "one text", "other")])
        self.assertEqual(report.count("Text 1, for a 1.0, b 1.0\n"), 1)
        self.assertEqual(report.count("one text"), 1)
        self.assertNotIn("one\ntext", report)
        self.assertIn("a 1.0: MIT\n    https://example.com\n    Texts: 1, 2\n", report)

    def test_fails_without_a_text(self):
        with self.assertRaisesRegex(collect.Problem, "b 1.0"):
            collect.report("Title", [part("a", "text"), part("b"), part("c", "")])


if __name__ == "__main__":
    unittest.main()
