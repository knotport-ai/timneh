"""Find and install individual official Timneh adapters from this checkout."""

import argparse
import json
import os
from pathlib import Path
import shutil
import subprocess
import tempfile


HUB = Path(__file__).resolve().parent


def install(entry, root):
    cargo = shutil.which("cargo")
    if cargo is None:
        raise RuntimeError("Source installation requires Rust 1.89 or newer and Cargo on PATH.")
    name = "timneh-adapter-" + entry["id"]
    filename = name + (".exe" if os.name == "nt" else "")
    if root is None:
        root = Path(os.environ.get("CARGO_INSTALL_ROOT") or os.environ.get("CARGO_HOME")
                    or Path.home() / ".cargo")
    destination = root.resolve() / "bin" / filename
    if os.path.lexists(destination):
        raise RuntimeError(f"An executable already exists at {destination}.")
    crate = HUB / "adapters" / entry["crate"]
    with tempfile.TemporaryDirectory(prefix="timneh-hub-") as staging:
        subprocess.run(
            [cargo, "install", "--locked", "--path", str(crate), "--bin", name,
             "--root", staging],
            check=True,
        )
        built = Path(staging) / "bin" / filename
        destination.parent.mkdir(parents=True, exist_ok=True)
        created = False
        try:
            with built.open("rb") as source, destination.open("xb") as target:
                created = True
                shutil.copyfileobj(source, target)
            shutil.copymode(built, destination)
        except OSError:
            if created:
                destination.unlink()
            raise
    print(f"Installed {entry['id']} at {destination}")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    commands = parser.add_subparsers(dest="command", required=True)
    search = commands.add_parser("search")
    search.add_argument("terms", nargs="*")
    installer = commands.add_parser("install")
    installer.add_argument("id")
    installer.add_argument("--root", type=Path, help="Install into this directory's bin folder")
    args = parser.parse_args()
    with (HUB / "catalog.json").open(encoding="utf-8") as catalog:
        entries = {entry["id"]: entry for entry in json.load(catalog)}
    if args.command == "search":
        terms = [term.casefold() for term in args.terms]
        matches = [
            entry for entry in entries.values()
            if all(term in f"{entry['id']} {entry['name']} {entry['description']}".casefold()
                   for term in terms)
        ]
        for entry in matches:
            print(f"{entry['id']}  {entry['name']}  {entry['description']}")
        if not matches:
            print("No matching adapters.")
        return
    if args.id not in entries:
        parser.error("Unknown adapter ID. Run search to list official adapters.")
    try:
        install(entries[args.id], args.root)
    except (RuntimeError, OSError, subprocess.CalledProcessError) as error:
        parser.exit(1, f"{error}\n")


if __name__ == "__main__":
    main()
