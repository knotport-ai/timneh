#!/usr/bin/env python3
"""Check the public skill as a standalone installation, using only the standard library."""

import argparse
import re
import shutil
import tempfile
from pathlib import Path
from urllib.parse import unquote, urlsplit

SKILL_ROOT = Path(__file__).resolve().parents[1] / "skill"
FRONTMATTER = re.compile(r"\A---\n(.*?)\n---(?:\n|\Z)", re.DOTALL)
NAME = re.compile(r"^name:[ \t]*(?:timneh|'timneh'|\"timneh\")[ \t]*$", re.MULTILINE)
LINK = re.compile(
    r"\]\(\s*(?:<([^>]+)>|([^\s)]+))[^\S\n]*(?:[\"'][^\n]*?[\"'][^\S\n]*)?\)"
    r"|^ {0,3}\[[^\]]+\]:\s*(?:<([^>]+)>|(\S+))"
)
CODE_SPAN = re.compile(r"(?<!`)(`+)(?!`)(.+?)(?<!`)\1(?!`)")
MARKDOWN_PATH = re.compile(r"(?:[^\s/#?`]+/)*[^\s/#?`]+\.md(?:#[^\s`]+)?", re.IGNORECASE)
FENCE = re.compile(r"^ {0,3}(`{3,}|~{3,})(.*)$")


def document_lines(document):
    """Read prose and skip fenced code samples."""
    fence = None
    for number, line in enumerate(document.splitlines(), 1):
        marker = FENCE.match(line)
        if fence:
            if marker and marker[1].startswith(fence) and not marker[2].strip():
                fence = None
        elif marker:
            fence = marker[1]
        else:
            yield number, line


def references(line):
    prose = CODE_SPAN.sub(lambda span: " " * len(span[0]), line)
    for link in LINK.finditer(prose):
        yield next(value for value in link.groups() if value is not None)
    for span in CODE_SPAN.finditer(line):
        path = span[2].strip()
        if MARKDOWN_PATH.fullmatch(path) and not path.startswith("~/"):
            yield path


def check_skill(root):
    """Return proposed fixes for a skill that has already been copied."""
    issues = []
    start = root / "SKILL.md"
    if not start.is_file():
        issues.append("SKILL.md: missing skill entry point")
    else:
        frontmatter = FRONTMATTER.match(start.read_text(encoding="utf-8"))
        if not frontmatter or not NAME.search(frontmatter[1]):
            issues.append("SKILL.md: frontmatter must declare name: timneh")

    for folder in ("playbooks", "references"):
        if not any(path.is_file() for path in (root / folder).rglob("*.md")):
            issues.append(f"{folder}/: missing Markdown guides")

    for path in sorted(root.rglob("*")):
        relative = path.relative_to(root)
        if not path.resolve().is_relative_to(root):
            issues.append(f"{relative}: resolves outside the installed skill")
            continue
        if path.suffix.lower() != ".md" or not path.is_file():
            continue
        document = path.read_text(encoding="utf-8")
        for number, line in document_lines(document):
            for destination in dict.fromkeys(references(line)):
                url = urlsplit(destination)
                if url.scheme or url.netloc or not url.path:
                    continue
                local_path = Path(unquote(url.path))
                target = path.parent / local_path
                if local_path.is_absolute() or not target.resolve().is_relative_to(root):
                    issues.append(f"{relative}:{number}: reference leaves the installed skill: {destination}")
                elif not target.exists():
                    issues.append(f"{relative}:{number}: missing local reference: {destination}")
    return issues


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("skill", type=Path, nargs="?", default=SKILL_ROOT)
    args = parser.parse_args()
    with tempfile.TemporaryDirectory() as temporary:
        installed = Path(temporary).resolve() / "timneh"
        shutil.copytree(args.skill, installed, symlinks=True)
        issues = check_skill(installed)
    for issue in issues:
        print(issue)
    return bool(issues)


if __name__ == "__main__":
    raise SystemExit(main())
