#!/usr/bin/env python3
"""Repository hygiene checks for the files tracked by git and, optionally, commits.

    python3 scripts/checks.py                   # the tracked files
    python3 scripts/checks.py --commits A..B    # also the commits in A..B

Prints one line per finding, as path:line: rule: message, and exits 1 when
there is any, 0 otherwise. A finding never shows a matched secret or private
word. Settings and exceptions are in .github/checks.toml. Private words come
from the CHECKS_PRIVATE_PATTERNS environment variable and the untracked file
.checks-private-patterns, one case-insensitive regular expression per line.

File rules: length, secret, tracked-file, home-path, email, ip-address,
private-word, language, invisible. Commit messages use the file content rules.

Python 3.11 or later, standard library only, no network.
"""

import sys

if sys.version_info < (3, 11):
    sys.exit("checks.py needs Python 3.11 or later (for tomllib)")

import argparse
import bisect
import fnmatch
import ipaddress
import os
import re
import subprocess
import tomllib
from dataclasses import dataclass
from pathlib import Path

CONFIG = ".github/checks.toml"
PRIVATE_FILE = ".checks-private-patterns"
PRIVATE_ENV = "CHECKS_PRIVATE_PATTERNS"
DEFAULT_MAX_LINES = 800
LOCK_FILES = frozenset({"pnpm-lock.yaml", "package-lock.json", "Cargo.lock"})
NOT_COUNTED = LOCK_FILES | {"LICENSE", "THIRD_PARTY_NOTICES.md"}
CONTENT_RULES = ("secret", "home-path", "email", "ip-address", "private-word",
                 "language", "invisible")
FILE_RULES = ("length", *CONTENT_RULES)
COMMIT_RULES = CONTENT_RULES
NOREPLY_DOMAIN = "users.noreply.github.com"
B64 = "[A-Za-z0-9_-]"
TOKENS = (
    ("GitHub token", re.compile(r"\b(?:gh[pousr]_[A-Za-z0-9]{36,}|github_pat_[A-Za-z0-9_]{60,})")),
    ("AWS access key", re.compile(r"\b(?:AKIA|ASIA)[0-9A-Z]{16}\b")),
    ("Google API key", re.compile(r"\bAIza" + B64 + "{35}")),
    ("Google OAuth client secret", re.compile(r"\bGOCSPX-" + B64 + "{28}")),
    ("Slack token", re.compile(r"\bxox[abposr]-[A-Za-z0-9-]{10,}")),
    ("Slack webhook", re.compile(
        r"hooks\.slack\.com/services/T[A-Za-z0-9_]+/B[A-Za-z0-9_]+/[A-Za-z0-9_]{20,}")),
    ("sk- key", re.compile(r"\bsk-" + B64 + "*[A-Za-z0-9]{16}")),
    # A signature of 32 or more characters: unsigned and toy tokens are not credentials.
    ("JSON web token", re.compile(
        r"\beyJ" + B64 + r"{10,}\.eyJ" + B64 + r"{10,}\." + B64 + "{32,}")),
    ("Timneh local key", re.compile(r"\btimneh_local_" + B64 + "{64}(?![A-Za-z0-9_-])")),
)
PRIVATE_KEY = re.compile(r"-----BEGIN (?:[A-Z0-9]+ )*PRIVATE KEY(?: BLOCK)?-----")
KEY_BODY = re.compile(r"[A-Za-z0-9+/]{40,}")
URL_PASSWORD = re.compile(
    r"\b[A-Za-z][A-Za-z0-9+.-]*://[^\s:/?#@'\"`]*:([^\s/?#@'\"`]+)@([^\s/?#:'\"`]+)")
JWK_D = re.compile(r"""["']d["']\s*:\s*["'](""" + B64 + r"""{20,})["']""")
SECRET_NAME = re.compile(r"(?:PASSWORD|SECRET|TOKEN|API_KEY)$", re.IGNORECASE)
SHELL_ASSIGN_LINE = re.compile(
    r"^\s*(?:(?:export|local|readonly|declare|typeset)(?:\s+-\w+)*\s+)?[A-Za-z_]\w*=")
SHELL_ASSIGN = re.compile(r"""(?:^|(?<=\s))([A-Za-z_]\w*)=("(?:[^"\\]|\\.)*"|'[^']*'|[^\s;&|)]*)""")
YAML_ASSIGN = re.compile(r"""^\s*(?:-\s+)?["']?([A-Za-z_][\w.-]*)["']?\s*:(?:\s+(.*))?$""")
YAML_LIST_ASSIGN = re.compile(r"""^\s*-\s+["']?([A-Za-z_]\w*)=(.*?)["']?\s*$""")
SHEBANG_SHELL = re.compile(r"^#!.*\b(?:ba|z|da|k)?sh\b")
PLACEHOLDERS = frozenset({"change-me", "changeme", "password", "true", "false", "null", "none"})

HOME_PATH = re.compile(
    r"(?:(?<![\w./~])|(?<=file://))/(?:Users|home)/[A-Za-z0-9._-]+/"
    r"|(?<![A-Za-z])[A-Za-z]:(?:\\{1,2}|/)Users(?:\\{1,2}|/)[^\\/\s\"'<>$%]+(?:\\|/)")
EMAIL = re.compile(
    r"(?<![A-Za-z0-9._%+-])([A-Za-z0-9][A-Za-z0-9._%+-]*)@"
    r"((?:[A-Za-z0-9-]+\.)+[A-Za-z]{2,63})(?![A-Za-z0-9-])")
IPV4 = re.compile(r"(?<![\w.])(\d{1,3}(?:\.\d{1,3}){3})(?!\w|\.\d)")

ASCII_CONTROL = re.compile(r"[\x00-\x08\x0b\x0c\x0e-\x1f\x7f]")
INVISIBLE = (
    (0x0000, 0x0008), (0x000B, 0x000C), (0x000E, 0x001F), (0x007F, 0x009F),
    (0x00AD, 0x00AD), (0x034F, 0x034F), (0x061C, 0x061C), (0x115F, 0x1160),
    (0x17B4, 0x17B5), (0x180B, 0x180F), (0x200B, 0x200F), (0x2028, 0x202E),
    (0x2060, 0x206F), (0x3164, 0x3164), (0xFEFF, 0xFEFF), (0xFFA0, 0xFFA0),
    (0xFFF9, 0xFFFB), (0xE0000, 0xE007F),
)
SCRIPTS = (
    (0x0400, 0x052F, "Cyrillic"), (0x0590, 0x05FF, "Hebrew"), (0x0600, 0x06FF, "Arabic"),
    (0x0750, 0x077F, "Arabic"), (0x0870, 0x08FF, "Arabic"), (0x0900, 0x097F, "Devanagari"),
    (0x0E00, 0x0E7F, "Thai"), (0x1100, 0x11FF, "Hangul"), (0x1C80, 0x1C8F, "Cyrillic"),
    (0x2DE0, 0x2DFF, "Cyrillic"), (0x2E80, 0x2FFF, "CJK"), (0x3001, 0x303F, "CJK"),
    (0x3040, 0x309F, "Hiragana"), (0x30A0, 0x30FF, "Katakana"), (0x3100, 0x312F, "CJK"),
    (0x3130, 0x318F, "Hangul"), (0x3190, 0x31EF, "CJK"), (0x31F0, 0x31FF, "Katakana"),
    (0x3200, 0x9FFF, "CJK"), (0xA640, 0xA69F, "Cyrillic"), (0xA8E0, 0xA8FF, "Devanagari"),
    (0xA960, 0xA97F, "Hangul"), (0xAC00, 0xD7FF, "Hangul"), (0xF900, 0xFAFF, "CJK"),
    (0xFB1D, 0xFB4F, "Hebrew"), (0xFB50, 0xFDFF, "Arabic"), (0xFE30, 0xFE4F, "CJK"),
    (0xFE70, 0xFEFE, "Arabic"), (0xFF01, 0xFF60, "CJK"), (0xFF61, 0xFF9F, "Katakana"),
    (0xFFA1, 0xFFDC, "Hangul"), (0xFFE0, 0xFFE6, "CJK"), (0x1B000, 0x1B16F, "Katakana"),
    (0x20000, 0x3134F, "CJK"),
)
INVISIBLE_STARTS = [r[0] for r in INVISIBLE]
SCRIPT_STARTS = [r[0] for r in SCRIPTS]

@dataclass(frozen=True, order=True)
class Finding:
    path: str
    line: int
    rule: str
    message: str

    def __str__(self):
        return f"{self.path}:{self.line}: {self.rule}: {self.message}"


@dataclass
class Allow:
    rule: str
    path: str | None
    line: re.Pattern | None
    commit: str | None
    reason: str
    where: int
    used: bool = False

    def covers(self, rule, path, text, sha=None):
        if rule != self.rule:
            return False
        if self.commit is not None:
            if sha is None or not sha.startswith(self.commit):
                return False
        elif sha is not None or (self.path is not None and not fnmatch.fnmatchcase(path, self.path)):
            return False
        return self.line is None or (text is not None and self.line.search(text) is not None)


class Config:
    """Settings and exceptions from .github/checks.toml."""

    def __init__(self, root):
        self.max_lines = DEFAULT_MAX_LINES
        self.ceilings = {}
        self.ceiling_lines = {}
        self.allows = []
        self.problems = []
        path = Path(root) / CONFIG
        if path.is_file():
            self._load(path.read_text(encoding="utf-8"))

    def _problem(self, line, message):
        self.problems.append(Finding(CONFIG, line, "config", message))

    def _load(self, text):
        try:
            data = tomllib.loads(text)
        except tomllib.TOMLDecodeError as error:
            self._problem(getattr(error, "lineno", 0) or 0, f"cannot be read: {error}")
            return
        lines = text.split("\n")

        def line_of(needle):
            return next((n for n, line in enumerate(lines, 1) if needle in line), 0)

        for key in sorted(set(data) - {"max_lines", "ceilings", "allow"}):
            self._problem(line_of(key), f"unknown setting {key!r}")
        max_lines = data.get("max_lines", DEFAULT_MAX_LINES)
        if type(max_lines) is not int or max_lines < 1:
            self._problem(line_of("max_lines"), "max_lines must be a positive integer")
        else:
            self.max_lines = max_lines
        ceilings = data.get("ceilings", {})
        if not isinstance(ceilings, dict):
            self._problem(line_of("ceilings"), "ceilings must be a table of path = line count")
            ceilings = {}
        for path, value in ceilings.items():
            where = line_of(f'"{path}"') or line_of(path)
            if type(value) is not int or value <= self.max_lines:
                self._problem(where, f"the ceiling of {path} must be a line count above max_lines")
                continue
            self.ceilings[path] = value
            self.ceiling_lines[path] = where
        allows = data.get("allow", [])
        if not isinstance(allows, list):
            self._problem(line_of("allow"), "allow must be a list of [[allow]] entries")
            allows = []
        headers = [n for n, line in enumerate(lines, 1) if line.strip() == "[[allow]]"]
        for index, entry in enumerate(allows):
            self._load_allow(entry, headers[index] if index < len(headers) else 0)

    def _load_allow(self, entry, where):
        if not isinstance(entry, dict):
            self._problem(where, "an allow entry must be a table")
            return
        keys = ("rule", "path", "line", "commit", "reason")
        unknown = sorted(set(entry) - set(keys))
        rule, path, line, commit, reason = (entry.get(k) for k in keys)
        rules = FILE_RULES if commit is None else COMMIT_RULES
        if unknown:
            self._problem(where, f"unknown key {unknown[0]!r} in an allow entry")
        elif rule not in rules:
            self._problem(where, f"rule must be one of: {', '.join(rules)}")
        elif not isinstance(reason, str) or not reason.strip():
            self._problem(where, "every allow entry needs a reason")
        elif commit is not None and (path is not None or not isinstance(commit, str)
                                     or not re.fullmatch(r"[0-9a-f]{7,40}", commit)):
            self._problem(where, "commit must be a lowercase commit hash, without a path")
        elif path is None and line is None and commit is None:
            self._problem(where, "an allow entry needs a path, a line, a commit or a combination")
        elif path is not None and not isinstance(path, str):
            self._problem(where, "path must be a string")
        elif line is not None and (not isinstance(line, str) or rule == "length"):
            self._problem(where, f"line must be a string, and is not used for {rule}")
        else:
            try:
                pattern = re.compile(line) if line is not None else None
            except re.error as error:
                self._problem(where, f"line is not a valid regular expression: {error}")
                return
            self.allows.append(Allow(rule, path, pattern, commit, reason, where))

    def allowed(self, rule, path, text=None, sha=None):
        for allow in self.allows:
            if allow.covers(rule, path, text, sha):
                allow.used = True
                return True
        return False

    def unused(self, root, private_checked):
        """Exceptions that matched nothing. A commit exception counts only once its commit is gone."""
        found = []
        for a in self.allows:
            if a.used or (a.rule == "private-word" and not private_checked):
                continue
            if a.commit is None:
                found.append(Finding(CONFIG, a.where, "config",
                                     f"this {a.rule} exception matches nothing; delete it"))
            elif not commit_exists(root, a.commit):
                found.append(Finding(CONFIG, a.where, "config",
                                     "the commit of this exception does not exist; delete it"))
        return found


def load_private_patterns(root):
    """Patterns from the environment and the local file, and problems with them."""
    sources = []
    value = os.environ.get(PRIVATE_ENV, "")
    if value.strip():
        sources.append((PRIVATE_ENV, value))
    path = Path(root) / PRIVATE_FILE
    if path.is_file():
        sources.append((PRIVATE_FILE, path.read_text(encoding="utf-8")))
    patterns, problems = [], []
    for name, text in sources:
        for number, raw in enumerate(text.splitlines(), 1):
            entry = raw.strip()
            if not entry or entry.startswith("#"):
                continue
            try:
                patterns.append(re.compile(entry, re.IGNORECASE))
            except re.error:
                problems.append(Finding(name, number, "private-word",
                                        "this pattern is not a valid regular expression"))
    return patterns, problems


def git(root, *args):
    result = subprocess.run(["git", "-C", str(root), *args], capture_output=True)
    if result.returncode != 0:
        detail = result.stderr.decode("utf-8", "replace").strip()
        raise RuntimeError(f"git {args[0]} failed: {detail}")
    return result.stdout.decode("utf-8", "replace")


def commit_exists(root, sha):
    result = subprocess.run(["git", "-C", str(root), "rev-parse", "--quiet", "--verify",
                             f"{sha}^{{commit}}"], capture_output=True)
    return result.returncode == 0


def tracked_file_reason(path):
    """Why a tracked path should never be tracked, or None."""
    parts = path.split("/")
    name = parts[-1]
    if name == ".env" or (name.startswith(".env.") and name != ".env.example"):
        return "an environment file"
    if name == PRIVATE_FILE:
        return "the private word list"
    if name.endswith((".pem", ".key", ".p12", ".pfx")):
        return "a key or certificate file"
    if name.startswith(("id_rsa", "id_dsa", "id_ecdsa", "id_ed25519")):
        return "an SSH key file"
    if re.fullmatch(
            r"(?:.*[._-])?sha[-_]?256(?:[._-]?(?:sums?|checksums?|manifest))?"
            r"(?:\.(?:txt|asc|sig|sum|sums|json|csv|gz|bz2|xz|zst))*",
            name, re.IGNORECASE | re.DOTALL):
        return "a SHA-256 checksum file"
    if name.endswith(".log"):
        return "a log file"
    if "secrets" in parts[:-1] or ".data" in parts[:-1]:
        return "a file under a secrets/ or .data/ directory"
    return None


def file_kind(path, first_line):
    """env, yaml or shell for files whose secret assignments are checked, else None."""
    name = path.rsplit("/", 1)[-1]
    if name in LOCK_FILES:
        return None
    if name.startswith(".env") or name.endswith(".env") or ".env." in name:
        return "env"
    if name.endswith((".yml", ".yaml")):
        return "yaml"
    if name.endswith((".sh", ".bash", ".zsh")) or ("." not in name and SHEBANG_SHELL.match(first_line)):
        return "shell"
    return None


def is_placeholder(value):
    """True for empty values, variable references, templates and obvious placeholders."""
    v = value.strip()
    if len(v) >= 2 and v[0] == v[-1] and v[0] in "'\"":
        v = v[1:-1].strip()
    return (not v or "$" in v or "{{" in v or not re.search(r"[A-Za-z0-9]", v)
            or v.lower() in PLACEHOLDERS or re.fullmatch(r"<[^<>]*>|[xX]+", v) is not None
            or v.startswith(("@/", "@./", "@~/")))


def reserved_domain(domain, localhost=True):
    d = domain.lower().rstrip(".")
    if d in ("example.com", "example.org", "example.net") or d.endswith(
            (".example.com", ".example.org", ".example.net")):
        return True
    tld = d.rsplit(".", 1)[-1]
    return tld in ("example", "test", "invalid") or (localhost and tld == "localhost")


def secret_assignments(line, kind):
    """Names in this line that are assigned a literal secret value."""
    pairs = []
    if kind in ("env", "shell"):
        if SHELL_ASSIGN_LINE.match(line):
            pairs = [(m.group(1), m.group(2)) for m in SHELL_ASSIGN.finditer(line)]
    elif kind == "yaml":
        match = YAML_LIST_ASSIGN.match(line) or YAML_ASSIGN.match(line)
        if match:
            value = (match.group(2) or "").strip()
            if value[:1] not in ("'", '"'):
                value = re.split(r"\s#", value, maxsplit=1)[0]
            pairs = [(match.group(1), value)]
    return [name for name, value in pairs if SECRET_NAME.search(name) and not is_placeholder(value)]


def secret_findings(lines, kind):
    """(line number, message) for every secret in lines."""
    found = []
    for number, line in enumerate(lines, 1):
        if PRIVATE_KEY.search(line):
            rest = line[PRIVATE_KEY.search(line).end():]
            if any(KEY_BODY.search(text) for text in [rest, *lines[number:number + 3]]):
                found.append((number, "private key block"))
        for label, pattern in TOKENS:
            if pattern.search(line):
                found.append((number, f"{label} found"))
        for match in URL_PASSWORD.finditer(line):
            if not is_placeholder(match.group(1)) and not reserved_domain(match.group(2), localhost=False):
                found.append((number, "password in a URL"))
        if JWK_D.search(line):
            found.append((number, "private part of a JSON web key"))
        for name in secret_assignments(line, kind):
            found.append((number, f"literal value assigned to {name}"))
    return found


def email_is_private(match):
    local, domain = match.group(1), match.group(2).lower()
    if reserved_domain(domain) or domain == NOREPLY_DOMAIN:
        return False
    return not (local == "git" and domain == "github.com")


def public_ipv4(text):
    try:
        address = ipaddress.IPv4Address(text)
    except ValueError:
        return False
    return address.is_global and not address.is_multicast and not address.is_reserved


def _lookup(table, starts, code):
    index = bisect.bisect_right(starts, code) - 1
    return table[index] if index >= 0 and code <= table[index][1] else None


def unicode_findings(line):
    """(rule, message) for the first invisible character and the first non-English letter."""
    if line.isascii() and not ASCII_CONTROL.search(line):
        return []
    found = {}
    for column, char in enumerate(line, 1):
        code = ord(char)
        if 0x20 <= code < 0x7F or char in "\t\r":
            continue
        if _lookup(INVISIBLE, INVISIBLE_STARTS, code):
            found.setdefault("invisible", f"invisible or bidirectional control character "
                                          f"U+{code:04X} at column {column}")
        else:
            script = _lookup(SCRIPTS, SCRIPT_STARTS, code)
            if script:
                found.setdefault("language", f"{script[2]} character U+{code:04X} at column "
                                             f"{column}; committed text is English")
        if len(found) == 2:
            break
    return list(found.items())


def check_lines(lines, kind=None, lock=False, patterns=()):
    """(line number, rule, message) for every content finding in lines."""
    found = [(number, "secret", message) for number, message in secret_findings(lines, kind)]
    for number, line in enumerate(lines, 1):
        if HOME_PATH.search(line):
            found.append((number, "home-path", "absolute path in a home directory"))
        if any(email_is_private(m) for m in EMAIL.finditer(line)):
            found.append((number, "email", "email address outside the reserved example domains"))
        if not lock and any(public_ipv4(m.group(1)) for m in IPV4.finditer(line)):
            found.append((number, "ip-address", "public IPv4 address"))
        if any(p.search(line) for p in patterns):
            found.append((number, "private-word", "private word"))
        for rule, message in unicode_findings(line):
            found.append((number, rule, message))
    return found


def check_files(root, cfg, patterns, notes, include_untracked=False):
    """Findings and file count for tracked and optionally untracked source files."""
    findings = []

    def add(path, line, rule, message, text=None):
        if not cfg.allowed(rule, path, text):
            findings.append(Finding(path, line, rule, message))

    flags = ["--cached", "--others", "--exclude-standard"] if include_untracked else ["--cached"]
    paths = set(git(root, "ls-files", "-z", *flags).split("\0")) - {""}
    counted = set()
    for path in sorted(paths):
        private_path = any(p.search(path) for p in patterns)
        secret_path = bool(secret_findings([path], None))
        label = "(redacted path)" if private_path or secret_path else path
        reason = tracked_file_reason(path)
        if reason:
            findings.append(Finding(label, 0, "tracked-file", f"{reason} must never be tracked; "
                                    "remove it with git rm --cached and ignore it"))
        if private_path:
            findings.append(Finding(label, 0, "private-word", "a file path matches a private pattern"))
        if secret_path:
            findings.append(Finding(label, 0, "secret", "a file path contains a possible secret"))
        if private_path or secret_path:
            continue
        full = Path(root) / path
        if full.is_symlink() or not full.is_file():
            continue
        data = full.read_bytes()
        if b"\0" in data[:8000]:
            continue
        lines = data.decode("utf-8", "replace").split("\n")
        if lines[-1] == "":
            lines.pop()
        name = path.rsplit("/", 1)[-1]
        if name not in NOT_COUNTED and not cfg.allowed("length", path):
            counted.add(path)
            findings.extend(length_findings(path, len(lines), cfg, notes))
        kind = file_kind(path, lines[0] if lines else "")
        for number, rule, message in check_lines(lines, kind, name in LOCK_FILES, patterns):
            add(path, number, rule, message, lines[number - 1])
    for path in sorted(set(cfg.ceilings) - counted):
        findings.append(Finding(CONFIG, cfg.ceiling_lines[path], "length",
                                f"{path} is not a tracked, counted text file; delete its ceiling"))
    return findings, len(paths)


def length_findings(path, count, cfg, notes):
    limit, ceiling = cfg.max_lines, cfg.ceilings.get(path)
    if ceiling is None:
        if count > limit:
            return [Finding(path, limit + 1, "length",
                            f"{count} lines, more than the limit of {limit}; split the file")]
    elif count > ceiling:
        return [Finding(path, ceiling + 1, "length", f"{count} lines, more than its ceiling of "
                        f"{ceiling} in {CONFIG}; a file above the limit may shrink, never grow")]
    elif count <= limit:
        return [Finding(CONFIG, cfg.ceiling_lines[path], "length", f"{path} is now {count} lines, "
                        f"within the limit of {limit}; delete its ceiling")]
    elif count < ceiling:
        notes.append(f"{path} is {count} lines, below its ceiling of {ceiling}; "
                     f"lower the ceiling in {CONFIG} to keep the gain")
    return []


def check_commit(sha, message, patterns=(), cfg=None):
    """Findings for a commit message."""
    where = f"commit {sha[:12]}"
    lines = message.rstrip("\n").split("\n")
    return [
        Finding(where, number, rule, text)
        for number, rule, text in check_lines(lines, patterns=patterns)
        if cfg is None or not cfg.allowed(rule, where, lines[number - 1], sha)
    ]


def check_commits(root, revisions, patterns, cfg=None):
    """Findings for the commits in revisions, and the number of commits."""
    if revisions.startswith("-"):
        raise RuntimeError(f"not a commit range: {revisions!r}")
    out = git(root, "log", "-z", "--format=%H%x00%B", revisions, "--")
    fields = out.split("\0")
    commits = zip(fields[::2], fields[1::2])
    findings = []
    for sha, message in commits:
        findings.extend(check_commit(sha, message, patterns=patterns, cfg=cfg))
    return findings, len(fields) // 2


def main(argv=None):
    parser = argparse.ArgumentParser(description="Repository hygiene checks.")
    parser.add_argument("--commits", metavar="RANGE",
                        help="also check the commits in RANGE, such as main..HEAD")
    parser.add_argument("--include-untracked", action="store_true",
                        help="also check source files that are untracked and not ignored")
    parser.add_argument("--root", type=Path, default=Path(__file__).resolve().parent.parent,
                        help="repository root (default: the parent of this script's folder)")
    args = parser.parse_args(argv)
    root = args.root.resolve()
    cfg = Config(root)
    patterns, findings = load_private_patterns(root)
    findings += cfg.problems
    notes = []
    if not patterns:
        notes.append(f"private-word check skipped: set {PRIVATE_ENV} or create {PRIVATE_FILE}")
    try:
        file_findings, file_count = check_files(root, cfg, patterns, notes, args.include_untracked)
        findings += file_findings
        commit_count = 0
        if args.commits:
            commit_findings, commit_count = check_commits(root, args.commits, patterns, cfg)
            findings += commit_findings
    except RuntimeError as error:
        print(f"error: {error}", file=sys.stderr)
        return 1
    findings += cfg.unused(root, private_checked=bool(patterns))
    for note in notes:
        print(f"note: {note}", file=sys.stderr)
    for finding in sorted(set(findings)):
        print(finding)
    scope = f"{file_count} files" + (f", {commit_count} commits" if args.commits else "")
    verdict = f"{len(set(findings))} findings" if findings else "passed"
    print(f"checks: {verdict} ({scope})", file=sys.stderr)
    return 1 if findings else 0


if __name__ == "__main__":
    sys.exit(main())
