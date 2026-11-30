"""Checks for the skill archive: one folder, the same bytes for the same tree, and a passing skill check."""

import hashlib
import io
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import unittest
import zipfile

import check_skill
import package_skill

SCRIPT = Path(package_skill.__file__)


class PackageSkillTests(unittest.TestCase):
    def setUp(self):
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        self.root = Path(directory.name).resolve()

    def test_archive_holds_the_skill_folder_and_passes_the_skill_check(self):
        path, digest = package_skill.package("0.1.0", self.root / "out")
        self.assertEqual(path.name, "timneh-skill-0.1.0.zip")
        data = path.read_bytes()
        self.assertEqual(hashlib.sha256(data).hexdigest(), digest)
        self.assertEqual((self.root / "out" / "timneh-skill-0.1.0.zip.sha256").read_text(),
                         f"{digest}  timneh-skill-0.1.0.zip\n")
        expected = sorted("timneh/" + str(relative) for relative in package_skill.skill_files(check_skill.SKILL_ROOT))
        with zipfile.ZipFile(io.BytesIO(data)) as archive:
            infos = archive.infolist()
            self.assertEqual([info.filename for info in infos], expected)
            self.assertIn("timneh/SKILL.md", expected)
            self.assertIn("timneh/LICENSE", expected)
            for info in infos:
                self.assertEqual(info.date_time, (1980, 1, 1, 0, 0, 0))
                self.assertEqual(info.external_attr >> 16, 0o100644)
            # Unpacked into a skills folder, the skill is complete.
            skills = self.root / "skills"
            archive.extractall(skills)
        self.assertEqual(check_skill.check_skill(skills / "timneh"), [])
        for relative in package_skill.skill_files(check_skill.SKILL_ROOT):
            self.assertEqual((skills / "timneh" / relative).read_bytes(),
                             (check_skill.SKILL_ROOT / relative).read_bytes())

    def test_the_same_tree_packs_to_the_same_bytes(self):
        copy = self.root / "copy"
        shutil.copytree(check_skill.SKILL_ROOT, copy)
        # Times, modes and stray files of the working tree do not reach the archive.
        for path in copy.rglob("*"):
            os.utime(path, (1_900_000_000, 1_900_000_000))
        (copy / "SKILL.md").chmod(0o600)
        (copy / ".DS_Store").write_bytes(b"x")
        self.assertEqual(package_skill.build(copy), package_skill.build())

    def test_refuses_a_broken_skill_a_link_and_a_bad_version(self):
        broken = self.root / "broken"
        shutil.copytree(check_skill.SKILL_ROOT, broken)
        (broken / "playbooks" / "setup.md").unlink()
        with self.assertRaisesRegex(ValueError, "fails its check"):
            package_skill.package("0.1.0", self.root / "out", broken)
        self.assertFalse((self.root / "out").exists())
        linked = self.root / "linked"
        shutil.copytree(check_skill.SKILL_ROOT, linked)
        (linked / "outside.md").symlink_to(self.root / "elsewhere.md")
        with self.assertRaisesRegex(ValueError, "links"):
            package_skill.build(linked)
        for version in ("", "-1", "1/2", "a b", "x" * 65):
            with self.subTest(version=version):
                with self.assertRaises(ValueError):
                    package_skill.package(version, self.root / "out")

    def test_command_line_prints_the_checksum_line(self):
        result = subprocess.run([sys.executable, str(SCRIPT), "0.1.0", str(self.root / "cli")],
                                capture_output=True, text=True, check=True)
        self.assertEqual(result.stdout, (self.root / "cli" / "timneh-skill-0.1.0.zip.sha256").read_text())


if __name__ == "__main__":
    unittest.main()
