import contextlib
import io
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch

import hub


class HubTest(unittest.TestCase):
    def run_cli(self, *args):
        output = io.StringIO()
        with patch("sys.argv", ["hub.py", *args]), contextlib.redirect_stdout(output):
            hub.main()
        return output.getvalue()

    def test_search(self):
        self.assertEqual(len(self.run_cli("search").splitlines()), 10)
        self.assertIn("claude-code-sessions", self.run_cli("search", "CLAUDE", "activity"))
        self.assertNotIn("codex-sessions", self.run_cli("search", "CLAUDE", "activity"))

    def test_search_matches_the_display_name(self):
        result = self.run_cli("search", "On-device", "app", "context")
        self.assertEqual(len(result.splitlines()), 1)
        self.assertIn("jsonl-local-sessions  On-device app context", result)

    def test_linger_builds_from_the_connected_apps_crate(self):
        result = self.run_cli("search", "connected", "apps")
        self.assertEqual(len(result.splitlines()), 1)
        self.assertIn("linger  Linger", result)
        with (hub.HUB / "catalog.json").open(encoding="utf-8") as catalog:
            entry = next(e for e in hub.json.load(catalog) if e["id"] == "linger")
        self.assertTrue((hub.HUB / "adapters" / entry["crate"] / "Cargo.toml").is_file())

    def test_install_one_binary_from_shared_crate(self):
        expected_name = "timneh-adapter-jsonl-local-sessions"
        filename = expected_name + (".exe" if hub.os.name == "nt" else "")

        def build(command, *, check):
            self.assertTrue(check)
            cargo, verb, lock, path, crate, option, binary, root, staging = command
            self.assertEqual((verb, lock, path, option, binary, root),
                             ("install", "--locked", "--path", "--bin", expected_name, "--root"))
            self.assertEqual(Path(crate), hub.HUB / "adapters" / "jsonl-sessions")
            built = Path(staging) / "bin" / filename
            built.parent.mkdir()
            built.write_bytes(b"synthetic adapter")

        with tempfile.TemporaryDirectory() as root:
            target = Path(root) / "bin" / filename
            target.parent.mkdir()
            unrelated = target.parent / "unrelated"
            unrelated.write_bytes(b"keep")
            with patch.object(hub.shutil, "which", return_value="cargo"), \
                    patch.object(hub.subprocess, "run", side_effect=build) as run:
                result = self.run_cli("install", "jsonl-local-sessions", "--root", root)
                self.assertIn(expected_name, result)
                with contextlib.redirect_stderr(io.StringIO()), self.assertRaises(SystemExit):
                    self.run_cli("install", "jsonl-local-sessions", "--root", root)
                run.assert_called_once()
            self.assertEqual(sorted(p.name for p in target.parent.iterdir()),
                             [filename, unrelated.name])
            self.assertEqual(target.read_bytes(), b"synthetic adapter")
            self.assertEqual(unrelated.read_bytes(), b"keep")

    @unittest.skipUnless(hub.shutil.which("cargo"), "cargo builds each adapter to describe it")
    def test_catalog_details_match_each_adapter_manifest(self):
        with (hub.HUB / "catalog.json").open(encoding="utf-8") as catalog:
            entries = hub.json.load(catalog)
        root = hub.HUB.parent
        for entry in entries:
            with self.subTest(adapter=entry["id"]):
                described = hub.subprocess.run(
                    ["cargo", "run", "--locked", "--quiet", "-p", entry["crate"],
                     "--bin", "timneh-adapter-" + entry["id"], "--", "describe"],
                    cwd=root, check=True, capture_output=True, text=True,
                )
                manifest = hub.json.loads(described.stdout)
                suggests = manifest.get("suggests", {})
                self.assertEqual(entry["name"], manifest["title"])
                self.assertEqual(entry["reads"], manifest["reads"])
                self.assertEqual(entry["runs_on"], manifest["runs_on"])
                self.assertEqual(entry["needs"], {key: manifest["needs"].get(key, [])
                                                  for key in ("paths", "hosts", "access")})
                self.assertEqual(entry["kinds"], [kind["kind"] for kind in manifest["kinds"]])
                self.assertEqual(entry["profile"], suggests.get("profile"))
                self.assertEqual(entry["retention_days"], suggests.get("retention_days"))
                offered = manifest["config"]["properties"].get("connectors", {})
                self.assertEqual([c["id"] for c in entry.get("connectors", [])],
                                 offered.get("items", {}).get("enum", []))

    def test_linger_connectors_are_grouped_as_documented(self):
        with (hub.HUB / "catalog.json").open(encoding="utf-8") as catalog:
            entry = next(e for e in hub.json.load(catalog) if e["id"] == "linger")
        groups = []
        for connector in entry["connectors"]:
            self.assertTrue(connector["collects"] and connector["setup"])
            if connector["group"] not in groups:
                groups.append(connector["group"])
        self.assertEqual(groups, ["Mail and chat", "Productivity", "Work", "Media jobs"])

    def test_install_requires_an_exact_id(self):
        with patch.object(hub, "install") as install, \
                contextlib.redirect_stderr(io.StringIO()), self.assertRaises(SystemExit):
            self.run_cli("install", "jsonl")
        install.assert_not_called()


if __name__ == "__main__":
    unittest.main()
