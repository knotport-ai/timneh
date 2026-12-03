"""Exercise the account reader setup from a freshly unpacked skill."""

import io
import json
from pathlib import Path
import re
import shutil
import subprocess
import sys
import tempfile
import unittest
import zipfile

import package_skill


class AccountReaderSetupTests(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name).resolve()
        with zipfile.ZipFile(io.BytesIO(package_skill.build())) as archive:
            archive.extractall(self.root / "installed")
        self.skill = self.root / "installed" / "timneh"
        self.setup_helper = self.skill / "scripts" / "codex-cloud-account-setup.py"
        self.reader = self.root / "reader's files"
        self.reader.mkdir(mode=0o700)
        self.input = self.root / "input.json"
        self.source = "00000000-0000-4000-8000-000000000001"
        self.collector = "00000000-0000-4000-8000-000000000002"
        self.gateway = "https://node.example"
        self.cli = self.root / "timneh"
        self.write_cli(profile="Sessions")
        self.config = {
            "timnehPath": str(self.cli), "gateway": self.gateway, "exportSourceId": self.source,
            "nodeAddress": "owner@node.example", "collectorId": self.collector, "profile": "Sessions",
            "accountBinding": "approved-account", "notBefore": 1700000002,
            "privateReferences": [
                {"id": "00000000-0000-4000-8000-000000000003", "createdAt": 1700000000},
                {"id": "00000000-0000-4000-8000-000000000004", "createdAt": 1700000001},
            ],
        }
        self.write_private(self.input, self.config)
        self.write_private(self.reader / "enrollment.json", {
            "version": 1, "url": self.gateway, "source": self.source,
            "key": "timneh_collector_fixture",
        })

    def write_cli(self, profile):
        result = {"items": [{
            "id": self.source, "collector_id": self.collector, "adapter": "provider-session-export",
            "status": "active", "profile": profile,
        }]}
        expected = ["call", "source_list", f"collector={self.collector}", "node=owner@node.example",
                    "--node", self.gateway, "--json"]
        self.cli.write_text("#!/bin/sh\n"
                            f'[ "$*" = "{ " ".join(expected) }" ] || exit 1\n'
                            f"printf '%s\\n' '{json.dumps(result)}'\n")
        self.cli.chmod(0o700)

    @staticmethod
    def write_private(path, data):
        path.write_text(json.dumps(data))
        path.chmod(0o600)

    def run_setup(self):
        return subprocess.run([sys.executable, "-I", str(self.setup_helper), "setup",
                               str(self.reader), str(self.input)], capture_output=True, text=True)

    def load(self):
        return subprocess.run([sys.executable, "-I", str(self.reader / self.setup_helper.name),
                               "load", str(self.reader)], capture_output=True, text=True)

    def test_pins_fresh_install_and_reuses_the_same_owner_only_setup(self):
        self.assertEqual(self.run_setup().returncode, 0)
        settings = self.reader / "settings.json"
        before = settings.read_bytes()
        self.assertEqual(self.run_setup().returncode, 0)
        self.assertEqual(settings.read_bytes(), before)
        self.assertTrue(all(path.stat().st_mode & 0o777 == 0o600 for path in self.reader.iterdir()))
        result = self.load()
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertNotIn("timneh_collector_fixture", result.stdout)
        payload = json.loads(result.stdout)
        self.assertEqual(payload["options"]["exportSourceId"], self.source)
        self.assertEqual(payload["options"]["notBefore"], self.config["notBefore"])
        self.assertEqual(payload["privateReferences"], self.config["privateReferences"])
        self.assertIn("function scanCodexCloudAccount", payload["scripts"][1])

        self.config["notBefore"] += 1
        self.write_private(self.input, self.config)
        self.assertNotEqual(self.run_setup().returncode, 0)
        self.assertEqual(settings.read_bytes(), before)

    def test_refuses_destination_drift_and_changed_helpers(self):
        self.write_cli(profile="Another profile")
        self.assertNotEqual(self.run_setup().returncode, 0)
        self.assertFalse((self.reader / "settings.json").exists())

        self.write_cli(profile="Sessions")
        self.assertEqual(self.run_setup().returncode, 0)
        self.write_cli(profile="Another profile")
        self.assertNotEqual(self.load().returncode, 0)

        self.write_cli(profile="Sessions")
        (self.reader / "codex-cloud-scan-state.py").write_text("changed")
        self.assertNotEqual(self.load().returncode, 0)

    @unittest.skipUnless(shutil.which("node"), "Node.js is unavailable")
    def test_installed_playbook_runs_and_surfaces_a_failed_cloud_read(self):
        self.assertEqual(self.run_setup().returncode, 0)
        playbook = (self.skill / "playbooks" / "cloud-account.md").read_text()
        invocation = re.search(r"```js\n(.*?)```", playbook, re.DOTALL).group(1)
        invocation = invocation.replace('"PRIVATE_DIRECTORY"', json.dumps(str(self.reader)))
        canaries = json.dumps(self.config["privateReferences"])
        script = f"""
const {{ spawnSync }} = require("node:child_process");
const canaries = {canaries};
const result = (data) => ({{ content: [{{ text: JSON.stringify(data) }}] }});
const text = (data) => process.stdout.write(JSON.stringify(data));
const tools = {{
  exec_command: async ({{ cmd }}) => {{
    const result = spawnSync("/bin/sh", ["-c", cmd], {{ encoding: "utf8" }});
    return {{ exit_code: result.status, output: result.stdout }};
  }},
  mcp__codex_app__read_thread: async ({{ threadId }}) => result({{
    schemaVersion: 1,
    thread: {{ ...canaries.find((chat) => chat.id === threadId), kind: "codex", hostId: "durable" }},
  }}),
  mcp__codex_app__list_threads: async () => process.argv[1] === "fail"
    ? {{ isError: true }} : result({{ threads: [], nextCursor: null }}),
}};
(async () => {{ {invocation} }})().catch((error) => {{
  process.stderr.write(error.message);
  process.exitCode = 1;
}});
"""
        success = subprocess.run(["node", "-e", script], capture_output=True, text=True)
        self.assertEqual(success.returncode, 0, success.stderr)
        self.assertEqual(json.loads(success.stdout)["discoveryRetry"], 0)
        failure = subprocess.run(["node", "-e", script, "fail"], capture_output=True, text=True)
        self.assertEqual(failure.returncode, 1)
        self.assertEqual(json.loads(failure.stderr), {"status": "scan stopped", "stage": "discovery"})


if __name__ == "__main__":
    unittest.main()
