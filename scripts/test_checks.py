"""Tests for scripts/checks.py.

    python3 -m unittest discover -s scripts -p 'test_*.py'

Every sample that would trip a check is assembled at run time, so this file
passes the checks itself.
"""

import contextlib
import io
import os
import re
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path
from unittest import mock

sys.path.insert(0, str(Path(__file__).resolve().parent))
import checks  # noqa: E402

NOREPLY = "1+dev@users.noreply.github.com"
GITHUB = "ghp_" + "a" * 36
AWS = "AKIA" + "ABCDEFGH" + "23456789"
GOOGLE = "AIza" + "b" * 35
SLACK = "xoxb-" + "1234567890-abcdef"
SK = "sk-" + "proj-" + "Q1w2E3r4T5y6U7i8O9p0"
JWT = "eyJ" + "hbGciOiJFUzI1NiJ9" + "." + "eyJ" + "zdWIiOiJhIn0xyz" + "." + "s1-" * 15
LOCAL_KEY = "timneh_local_" + "Ab1-_" * 12 + "Zz9q"
KEY_HEADER = "-----BEGIN " + "PRIVATE KEY-----"
KEY_BODY = "MIIEv" + "QIBADANBgkqhkiG9w0BAQEFAASC" * 2
PRIVATE_EMAIL = "jo" + "@" + "mail-host.io"
PUBLIC_IP = ".".join(["8", "8", "4", "4"])
CJK = chr(0x4E2D)
CYRILLIC = chr(0x0416)
RLO = chr(0x202E)
ZWSP = chr(0x200B)
_saved_env = {}


def setUpModule():
    overrides = {"GIT_CONFIG_GLOBAL": os.devnull, "GIT_CONFIG_NOSYSTEM": "1"}
    for name in [*overrides, checks.PRIVATE_ENV]:
        _saved_env[name] = os.environ.get(name)
    os.environ.update(overrides)
    os.environ.pop(checks.PRIVATE_ENV, None)


def tearDownModule():
    for name, value in _saved_env.items():
        if value is None:
            os.environ.pop(name, None)
        else:
            os.environ[name] = value


def rules(lines, kind=None, lock=False, patterns=()):
    return [rule for _, rule, _ in checks.check_lines(lines, kind, lock, patterns)]


class Repo:
    """A throwaway git repository."""

    def __init__(self, test):
        tmp = tempfile.TemporaryDirectory()
        test.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name)
        self.git("init", "-q", "-b", "main")

    def git(self, *args, env=None):
        return subprocess.run(["git", "-C", str(self.root), *args], check=True,
                              capture_output=True, env=env, text=True).stdout.strip()

    def write(self, path, text):
        target = self.root / path
        target.parent.mkdir(parents=True, exist_ok=True)
        target.write_text(text, encoding="utf-8")
        self.git("add", "-A")

    def lines(self, path, count):
        self.write(path, "line\n" * count)

    def commit(self, message, author=NOREPLY, committer=None):
        self.git("add", "-A")
        env = dict(os.environ, GIT_AUTHOR_NAME="Dev", GIT_AUTHOR_EMAIL=author,
                   GIT_COMMITTER_NAME="Dev", GIT_COMMITTER_EMAIL=committer or author)
        self.git("commit", "-q", "--allow-empty", "-m", message, env=env)
        return self.git("rev-parse", "HEAD")

    def run(self, *args, env=None):
        out, err = io.StringIO(), io.StringIO()
        with mock.patch.dict(os.environ, env or {}), \
                contextlib.redirect_stdout(out), contextlib.redirect_stderr(err):
            code = checks.main(["--root", str(self.root), *args])
        return code, out.getvalue(), err.getvalue()


class LengthTests(unittest.TestCase):
    def test_limit(self):
        repo = Repo(self)
        repo.lines("ok.txt", 800)
        repo.lines("long.txt", 801)
        code, out, _ = repo.run()
        self.assertEqual(code, 1)
        self.assertEqual(out, "long.txt:801: length: 801 lines, more than the limit of 800; split the file\n")

    def test_lock_files_license_and_binary_are_not_counted(self):
        repo = Repo(self)
        for name in ("Cargo.lock", "web/pnpm-lock.yaml", "LICENSE", "THIRD_PARTY_NOTICES.md"):
            repo.lines(name, 900)
        (repo.root / "image.bin").write_bytes(b"\0\n" * 900)
        repo.git("add", "-A")
        self.assertEqual(repo.run()[0], 0)

    def test_ceiling_may_shrink_never_grow(self):
        repo = Repo(self)
        repo.write(checks.CONFIG, 'max_lines = 800\n[ceilings]\n"big.txt" = 900\n')
        repo.lines("big.txt", 900)
        self.assertEqual(repo.run()[0], 0)
        repo.lines("big.txt", 901)
        code, out, _ = repo.run()
        self.assertEqual(code, 1)
        self.assertIn("big.txt:901: length: 901 lines, more than its ceiling of 900", out)
        repo.lines("big.txt", 850)
        code, out, err = repo.run()
        self.assertEqual((code, out), (0, ""))
        self.assertIn("big.txt is 850 lines, below its ceiling of 900", err)

    def test_ceiling_within_the_limit_must_be_deleted(self):
        repo = Repo(self)
        repo.write(checks.CONFIG, 'max_lines = 800\n[ceilings]\n"big.txt" = 900\n')
        repo.lines("big.txt", 800)
        code, out, _ = repo.run()
        self.assertEqual(code, 1)
        self.assertIn(f"{checks.CONFIG}:3: length: big.txt is now 800 lines, within the limit "
                      "of 800; delete its ceiling", out)

    def test_ceiling_of_a_missing_or_short_file_is_refused(self):
        repo = Repo(self)
        repo.write(checks.CONFIG, '[ceilings]\n"gone.txt" = 900\n"small.txt" = 700\n')
        repo.lines("small.txt", 10)
        code, out, _ = repo.run()
        self.assertEqual(code, 1)
        self.assertIn("gone.txt is not a tracked, counted text file; delete its ceiling", out)
        self.assertIn("the ceiling of small.txt must be a line count above max_lines", out)

    def test_skip_list_and_unused_exceptions(self):
        repo = Repo(self)
        repo.write(checks.CONFIG, '[[allow]]\nrule = "length"\npath = "gen/*.txt"\nreason = "generated"\n'
                                  '[[allow]]\nrule = "length"\npath = "nothing.txt"\nreason = "stale"\n')
        repo.lines("gen/table.txt", 2000)
        code, out, _ = repo.run()
        self.assertEqual(code, 1)
        self.assertEqual(out, f"{checks.CONFIG}:5: config: this length exception matches nothing; "
                              "delete it\n")


class SecretTests(unittest.TestCase):
    def test_token_shapes(self):
        for token in (GITHUB, AWS, GOOGLE, SLACK, SK, JWT, LOCAL_KEY):
            with self.subTest(token=token[:6]):
                self.assertEqual(rules([f"value = '{token}'"]), ["secret"])

    def test_token_look_alikes(self):
        lookalikes = ("ghp_" + "a" * 20, "AKIA" + "abc", "sk-" + "learn-model-name",
                      JWT.rsplit(".", 1)[0] + ".c2ln", LOCAL_KEY[:-1], LOCAL_KEY + "x",
                      "timneh_local_" + "SECRET-KEY-0123456789", "task-" + "a1" * 12)
        for text in lookalikes:
            with self.subTest(text=text[:8]):
                self.assertEqual(rules([text]), [])

    def test_private_key_block(self):
        self.assertEqual(rules([KEY_HEADER, KEY_BODY]), ["secret"])
        self.assertEqual(rules([f'"{KEY_HEADER}\\n{KEY_BODY}"']), ["secret"])
        self.assertEqual(rules([f'if text.startswith("{KEY_HEADER}"):', "    return True"]), [])

    def test_url_password(self):
        self.assertEqual(rules(["postgres://app:" + "s3cret-value" + "@db:5432/app"]), ["secret"])
        for password in ("${DB_PASSWORD}", "change-me", "CHANGE-ME", "password", "<password>"):
            with self.subTest(password=password):
                self.assertEqual(rules(["postgres://app:" + password + "@db:5432/app"]), [])
        self.assertEqual(rules(["https://user:" + "pw" + "@timneh.example"]), [])
        self.assertEqual(rules(["https://user@example.org/path"]), [])

    def test_jwk_private_part(self):
        self.assertEqual(rules(['{"kty": "EC", "d": "' + "Qx9_-" * 9 + '"}']), ["secret"])
        self.assertEqual(rules(['{"kty": "EC", "x": "' + "Qx9_-" * 9 + '", "d": ""}']), [])

    def test_assignments(self):
        value = "abc123" + "def456"
        self.assertEqual(rules([f"API_TOKEN={value}"], "env"), ["secret"])
        self.assertEqual(rules([f"  DB_PASSWORD: {value}"], "yaml"), ["secret"])
        self.assertEqual(rules([f"      - GH_TOKEN={value}"], "yaml"), ["secret"])
        self.assertEqual(rules([f'export SERVICE_API_KEY="{value}"'], "shell"), ["secret"])
        self.assertEqual(rules([f'local path="$1" token="{value}"'], "shell"), ["secret"])
        allowed = ("API_TOKEN=", 'API_TOKEN=""', "API_TOKEN=${API_TOKEN}", 'API_TOKEN="$(cat key)"',
                   "API_TOKEN=change-me", "API_TOKEN=<token>", "TIMNEH_PASSWORD=*) other=1 ;;",
                   "# API_TOKEN=" + value, "TOKEN_LIMIT=" + value)
        for line in allowed:
            with self.subTest(line=line):
                self.assertEqual(rules([line], "shell"), [])
        self.assertEqual(rules(["JWT_SECRET: '@/keys/jwks.json'", "PASSWORD: ${PASSWORD:?set it}",
                                "token: ${{ secrets.TOKEN }}"], "yaml"), [])
        self.assertEqual(rules([f"API_TOKEN={value}"], None), [])

    def test_file_kinds(self):
        self.assertEqual(checks.file_kind("docker/.env.example", ""), "env")
        self.assertEqual(checks.file_kind("config/server.env.example", ""), "env")
        self.assertEqual(checks.file_kind(".github/workflows/checks.yml", ""), "yaml")
        self.assertEqual(checks.file_kind("scripts/run", "#!/usr/bin/env bash"), "shell")
        self.assertIsNone(checks.file_kind("pnpm-lock.yaml", ""))
        self.assertIsNone(checks.file_kind("src/main.rs", ""))

    def test_output_never_shows_the_secret(self):
        repo = Repo(self)
        repo.write("notes.md", f"token {GITHUB}\nurl postgres://app:{'pw' * 6}@db/app\n")
        code, out, _ = repo.run()
        self.assertEqual(code, 1)
        self.assertIn('notes.md:1: secret: GitHub token found', out)
        self.assertIn("notes.md:2: secret: password in a URL", out)
        self.assertNotIn(GITHUB, out)
        self.assertNotIn("pw" * 6, out)


class TrackedFileTests(unittest.TestCase):
    def test_never_tracked(self):
        for path in (".env", "docker/.env.local", "certs/server.pem", "keys/node.key", "id_rsa",
                     "home/id_ed25519.pub", "deploy/secrets/token.txt", "docker/dev/.data/pg/x",
                     "server.log", "client.p12", ".checks-private-patterns"):
            with self.subTest(path=path):
                self.assertIsNotNone(checks.tracked_file_reason(path))

    def test_allowed(self):
        for path in (".env.example", "docker/.env.example", "src/keys.rs", "docs/secrets.md",
                     "src/logging.rs", "data/seed.sql"):
            with self.subTest(path=path):
                self.assertIsNone(checks.tracked_file_reason(path))

    def test_sha256_artifacts(self):
        repo = Repo(self)
        banned = ("release/archive.tar.gz.sha256", "subfolder/SHA256SUMS.txt",
                  "SHA256SUM", "packages/release-SHA_256-checksums.asc", "SHA256SUMS.txt.sig")
        for path in banned:
            repo.write(path, "")
        for path in ("src/sha256.rs", "scripts/sha256sum.sh", "docs/checksums.md", "archive.tar.gz"):
            repo.write(path, "")
        repo.write(".gitignore", "local.sha256\n")
        (repo.root / "local.sha256").touch()
        (repo.root / "untracked.sha256").touch()
        code, out, _ = repo.run()
        self.assertEqual(code, 1)
        self.assertEqual(sorted(out.splitlines()), sorted(
            f"{path}:0: tracked-file: a SHA-256 checksum file must never be tracked; "
            "remove it with git rm --cached and ignore it" for path in banned
        ))

    def test_banned_path_does_not_disclose_an_embedded_secret(self):
        repo = Repo(self)
        repo.write(GITHUB + ".sha256", "")
        code, out, _ = repo.run()
        self.assertEqual(code, 1)
        self.assertIn("(redacted path):0: secret:", out)
        self.assertIn("(redacted path):0: tracked-file:", out)
        self.assertNotIn(GITHUB, out)

    def test_include_untracked_respects_ignore_rules(self):
        repo = Repo(self)
        repo.write(".gitignore", "scratch/\n")
        (repo.root / "SHA256SUMS").touch()
        (repo.root / "scratch").mkdir()
        (repo.root / "scratch" / "SHA256SUMS").touch()
        self.assertEqual(repo.run()[0], 0)
        code, out, _ = repo.run("--include-untracked")
        self.assertEqual(code, 1)
        self.assertIn("SHA256SUMS:0: tracked-file:", out)
        self.assertNotIn("scratch/", out)

    def test_reported(self):
        repo = Repo(self)
        repo.write(".env", "")
        self.assertIn(".env:0: tracked-file: an environment file must never be tracked", repo.run()[1])


class PersonalTests(unittest.TestCase):
    def test_home_paths(self):
        for path in ("/Users/" + "alex/notes", "cd /home/" + "alex/src", "file:///Users/" + "alex/x",
                     "C:" + "\\Users\\" + "alex\\notes", "'C:" + "\\\\Users\\\\" + "alex\\\\x'"):
            with self.subTest(path=path):
                self.assertEqual(rules([path]), ["home-path"])
        for text in ("$HOME/notes", "/home/$USER/notes", "https://example.com/home/page/",
                     "/Users/", "~/notes", "/private/home/x/"):
            with self.subTest(text=text):
                self.assertEqual(rules([text]), [])

    def test_emails(self):
        self.assertEqual(rules([f"contact {PRIVATE_EMAIL} today"]), ["email"])
        allowed = ("ann@example.com", "Bob@Timneh.Example", "x@sub.example.org", "a@b.test",
                   "a@b.invalid", "a@app.localhost", NOREPLY, '"@timneh/ui": "1.0.0"',
                   "pnpm add react@18.3.1", "@property", "@Injectable()",
                   "git@github.com:owner/repo.git", "https://user@example.net/x",
                   "actions/checkout@v7.0.1")
        for text in allowed:
            with self.subTest(text=text):
                self.assertEqual(rules([text]), [])

    def test_ip_addresses(self):
        self.assertEqual(rules([f"dns {PUBLIC_IP}"]), ["ip-address"])
        for text in ("127.0.0.1", "10.1.2.3", "172.16.0.9", "192.168.1.20", "169.254.0.9",
                     "198.51.100.7", "203.0.113.1", "192.0.2.10", "0.0.0.0", "v" + ".".join("1234"),
                     ".".join("12345"), "OID 1.2.840.10045.3.1.7", "999.1.1.1"):
            with self.subTest(text=text):
                self.assertEqual(rules([text]), [])
        self.assertEqual(rules([f"version {PUBLIC_IP}"], lock=True), [])


class PrivateWordTests(unittest.TestCase):
    def test_skipped_without_a_list(self):
        repo = Repo(self)
        repo.write("a.txt", "zorblax\n")
        code, _, err = repo.run()
        self.assertEqual(code, 0)
        self.assertIn("private-word check skipped", err)

    def test_environment_and_local_file(self):
        repo = Repo(self)
        repo.write("a.txt", "one Zorblax line\nclean\nquindle here\n")
        (repo.root / checks.PRIVATE_FILE).write_text("# comment\n\nquindle\n", encoding="utf-8")
        code, out, _ = repo.run(env={checks.PRIVATE_ENV: "zorblax\n"})
        self.assertEqual(code, 1)
        self.assertEqual(out, "a.txt:1: private-word: private word\na.txt:3: private-word: private word\n")
        self.assertNotIn("orblax", out + "".join(repo.run()[1:]))

    def test_paths_invalid_patterns_and_allowed_lines(self):
        repo = Repo(self)
        repo.write("docs/zorblax.md", "uses zorblax-sdk\n")
        repo.write(checks.CONFIG, '[[allow]]\nrule = "private-word"\nline = "z.rblax-sdk"\n'
                                  'reason = "dependency name"\n')
        code, out, _ = repo.run(env={checks.PRIVATE_ENV: "zorblax\n(unclosed\n"})
        self.assertEqual(code, 1)
        self.assertIn("(redacted path):0: private-word: a file path matches a private pattern", out)
        self.assertIn(f"{checks.PRIVATE_ENV}:2: private-word: this pattern is not a valid", out)
        self.assertNotIn("zorblax", out)


class LanguageTests(unittest.TestCase):
    def test_scripts(self):
        self.assertEqual(rules([f"name = '{CJK}'"]), ["language"])
        self.assertEqual(rules([f"name = '{CYRILLIC}'"]), ["language"])
        for text in ("caf" + chr(0xE9), "a " + chr(0x2014) + " b", chr(0x2192), chr(0x2026)):
            with self.subTest(text=text):
                self.assertEqual(rules([text]), [])

    def test_invisible_characters(self):
        self.assertEqual(rules([f"x = 1 {RLO}"]), ["invisible"])
        self.assertEqual(rules([f"ab{ZWSP}cd"]), ["invisible"])
        self.assertEqual(rules(["a\x1bb"]), ["invisible"])
        self.assertEqual(rules(["a\tb" + chr(0xA0) + "c\r"]), [])

    def test_files_listed_for_a_reason(self):
        repo = Repo(self)
        repo.write("tests/search.sql", f"select '{CJK}';\n")
        repo.write("src/strip.sql", f"select '[{ZWSP}]';\n")
        code, out, _ = repo.run()
        self.assertEqual(code, 1)
        self.assertIn("tests/search.sql:1: language: CJK character U+4E2D at column 9", out)
        repo.write(checks.CONFIG, '[[allow]]\nrule = "language"\npath = "tests/search.sql"\n'
                                  'reason = "test data"\n[[allow]]\nrule = "invisible"\n'
                                  'path = "src/strip.sql"\nreason = "removes these characters"\n')
        self.assertEqual(repo.run()[:2], (0, ""))


class CommitTests(unittest.TestCase):
    def test_external_contributors_can_use_their_own_git_identity(self):
        repo = Repo(self)
        first = repo.commit("Start")
        repo.commit("Update the parser", author=PRIVATE_EMAIL)
        self.assertEqual(repo.run("--commits", f"{first}..HEAD")[0], 0)

    def test_checks_each_commit_message_and_honors_exceptions(self):
        repo = Repo(self)
        first = repo.commit("Start")
        bad = repo.commit(f"Update the parser\n\nToken {GITHUB}")
        repo.commit("Document the update")
        code, out, _ = repo.run("--commits", f"{first}..HEAD")
        self.assertEqual(code, 1)
        self.assertIn(f"commit {bad[:12]}:3: secret: GitHub token found", out)
        self.assertNotIn(GITHUB, out)
        repo.write(checks.CONFIG, f'[[allow]]\nrule = "secret"\ncommit = "{bad}"\nreason = "test"\n')
        self.assertEqual(repo.run("--commits", f"{first}..HEAD")[:2], (0, ""))
        self.assertEqual(repo.run()[0], 0)
        repo.write(checks.CONFIG, '[[allow]]\nrule = "secret"\ncommit = "' + "0" * 40 +
                   '"\nreason = "gone"\n')
        self.assertIn("the commit of this exception does not exist", repo.run()[1])

    def test_bad_range(self):
        repo = Repo(self)
        repo.commit("Start")
        self.assertEqual(repo.run("--commits", "no-such-ref..HEAD")[0], 1)


class ConfigTests(unittest.TestCase):
    def test_invalid_entries(self):
        repo = Repo(self)
        repo.write(checks.CONFIG, 'max_lines = 800\ncolor = "red"\n'
                                  '[[allow]]\nrule = "email"\npath = "a"\n'
                                  '[[allow]]\nrule = "nope"\npath = "a"\nreason = "r"\n'
                                  '[[allow]]\nrule = "email"\nreason = "r"\n'
                                  '[[allow]]\nrule = "email"\nline = "("\nreason = "r"\n'
                                  '[[allow]]\nrule = "length"\ncommit = "abc1234"\nreason = "r"\n')
        code, out, _ = repo.run()
        self.assertEqual(code, 1)
        for text in ("2: config: unknown setting 'color'", "3: config: every allow entry needs a reason",
                     "6: config: rule must be one of", "10: config: an allow entry needs a path",
                     "13: config: line is not a valid regular expression",
                     "17: config: rule must be one of: secret"):
            self.assertIn(f"{checks.CONFIG}:{text}", out)

    def test_unreadable_file(self):
        repo = Repo(self)
        repo.write(checks.CONFIG, "max_lines = \n")
        code, out, _ = repo.run()
        self.assertEqual(code, 1)
        self.assertIn(f"{checks.CONFIG}:", out)
        self.assertIn("config: cannot be read", out)


if __name__ == "__main__":
    unittest.main()
