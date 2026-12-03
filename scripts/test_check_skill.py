import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

from check_skill import SKILL_ROOT


class StandaloneSkillTests(unittest.TestCase):
    def setUp(self):
        temporary = tempfile.TemporaryDirectory()
        self.addCleanup(temporary.cleanup)
        self.root = Path(temporary.name)
        self.skill = self.root / "skill"
        (self.skill / "playbooks").mkdir(parents=True)
        (self.skill / "references").mkdir()
        (self.skill / "references" / "cli.md").write_text("# CLI\n", encoding="utf-8")
        (self.skill / "playbooks" / "setup.md").write_text(
            "Use `../references/cli.md` or return to [the skill](../SKILL.md).\n",
            encoding="utf-8",
        )
        self.entry = self.skill / "SKILL.md"
        self.entry.write_text(
            '---\nname: timneh\n---\n'
            '[`Setup`](playbooks/setup.md) and [releases](https://example.com/releases).\n'
            '[cli]: references/cli.md\n'
            '```sh\ncat `example.md`\n```\n',
            encoding="utf-8",
        )

    def run_check(self):
        return subprocess.run(
            [sys.executable, str(SKILL_ROOT.parent / "scripts" / "check_skill.py"), str(self.skill)],
            cwd=self.root,
            capture_output=True,
            text=True,
        )

    def test_installed_guides_resolve(self):
        result = self.run_check()
        self.assertEqual(result.returncode, 0, result.stdout + result.stderr)

    def test_rejects_flat_routes_and_repository_dependencies(self):
        (self.root / "README.md").write_text("# Outside the skill\n", encoding="utf-8")
        with self.entry.open("a", encoding="utf-8") as skill:
            skill.write("[Old setup](setup.md), `old-cli.md`, and [the readme](../README.md).\n")
        result = self.run_check()
        self.assertEqual(result.returncode, 1, result.stdout + result.stderr)
        self.assertIn("missing local reference: setup.md", result.stdout)
        self.assertIn("missing local reference: old-cli.md", result.stdout)
        self.assertIn("reference leaves the installed skill: ../README.md", result.stdout)

    def test_requires_name_and_both_guide_folders(self):
        self.entry.write_text("---\nname: other\n---\n", encoding="utf-8")
        (self.skill / "references" / "cli.md").unlink()
        result = self.run_check()
        self.assertEqual(result.returncode, 1, result.stdout + result.stderr)
        self.assertIn("frontmatter must declare name: timneh", result.stdout)
        self.assertIn("references/: missing Markdown guides", result.stdout)


class MembershipGuideTests(unittest.TestCase):
    def test_skill_routes_mcp_membership_and_owner_decisions(self):
        entry = (SKILL_ROOT / "SKILL.md").read_text(encoding="utf-8")
        self.assertIn("(playbooks/memberships.md)", entry)
        guide = (SKILL_ROOT / "playbooks" / "memberships.md").read_text(encoding="utf-8")
        for required in (
            '`action: "discover"` and omit `authority`',
            "Held write: `approval_required.id`.",
            "Held departure: `approval_required.request.id`.",
            "After denial, stop.",
            "Bind selection to the returned `authority` and `home`.",
            "Decide a held write or departure in chat",
            "`timneh approve <id>`",
            "`timneh deny <id>`",
            "retry the exact original MCP call",
            '`state: "left"`',
            "Pairing establishes a contact.",
        ):
            with self.subTest(required=required):
                self.assertIn(required, guide)
