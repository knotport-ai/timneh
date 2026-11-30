#!/usr/bin/env python3
"""Pack skill/ into timneh-skill-VERSION.zip with a SHA-256 file beside it.

    python3 scripts/package_skill.py VERSION OUTPUT_DIRECTORY

The archive holds one folder, timneh/, with the files of skill/ in sorted
order, fixed times and modes, and nothing else, so the same tree packs to
the same bytes. Unpacking it into an agent's skills folder installs the
skill. The archive is checked as an installed skill before it is written.
Standard library only.
"""

import argparse
import hashlib
import io
from pathlib import Path, PurePosixPath
import re
import sys
import tempfile
import zipfile

from check_skill import SKILL_ROOT, check_skill

VERSION = re.compile(r"[A-Za-z0-9][A-Za-z0-9._-]{0,63}")
FOLDER = "timneh"
# Zip's earliest representable time: no build time enters the archive.
FIXED_TIME = (1980, 1, 1, 0, 0, 0)
SKIPPED = {".DS_Store"}


def skill_files(root):
    """The files to pack, as sorted POSIX paths relative to root."""
    files = []
    for path in sorted(root.rglob("*")):
        relative = path.relative_to(root)
        if any(part.startswith(".") or part == "__pycache__" for part in relative.parts) or path.name in SKIPPED:
            continue
        if path.is_symlink():
            raise ValueError(f"{relative}: the skill must not contain links")
        if path.is_file():
            files.append(PurePosixPath(*relative.parts))
    if not files:
        raise ValueError("The skill folder is empty.")
    return files


def build(root=SKILL_ROOT):
    """The archive bytes for the skill folder at root."""
    buffer = io.BytesIO()
    with zipfile.ZipFile(buffer, "w") as archive:
        for relative in skill_files(root):
            info = zipfile.ZipInfo(f"{FOLDER}/{relative}", date_time=FIXED_TIME)
            info.create_system = 3
            info.external_attr = 0o100644 << 16
            info.compress_type = zipfile.ZIP_DEFLATED
            archive.writestr(info, (root / relative).read_bytes(), compresslevel=9)
    return buffer.getvalue()


def check_archive(data):
    """Unpack the archive as an agent would and check it as an installed skill."""
    with tempfile.TemporaryDirectory() as temporary:
        target = Path(temporary).resolve()
        with zipfile.ZipFile(io.BytesIO(data)) as archive:
            for name in archive.namelist():
                path = PurePosixPath(name)
                if path.is_absolute() or ".." in path.parts or path.parts[0] != FOLDER:
                    raise ValueError(f"{name}: unexpected path in the skill archive")
            archive.extractall(target)
        entries = sorted(path.name for path in target.iterdir())
        if entries != [FOLDER]:
            raise ValueError("The skill archive must hold only the timneh folder.")
        return check_skill(target / FOLDER)


def package(version, output, root=SKILL_ROOT):
    if not VERSION.fullmatch(version):
        raise ValueError("Use a version of letters, digits, dots, dashes and underscores.")
    data = build(root)
    issues = check_archive(data)
    if issues:
        raise ValueError("The packed skill fails its check:\n" + "\n".join(issues))
    output.mkdir(parents=True, exist_ok=True)
    name = f"timneh-skill-{version}.zip"
    digest = hashlib.sha256(data).hexdigest()
    (output / name).write_bytes(data)
    (output / (name + ".sha256")).write_text(f"{digest}  {name}\n", encoding="utf-8")
    return output / name, digest


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("version")
    parser.add_argument("output", type=Path)
    args = parser.parse_args()
    try:
        path, digest = package(args.version, args.output)
    except ValueError as error:
        print(error, file=sys.stderr)
        return 1
    print(f"{digest}  {path.name}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
