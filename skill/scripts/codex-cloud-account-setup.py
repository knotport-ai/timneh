#!/usr/bin/env python3
"""Initialize and load one owner-approved Codex Cloud account reader on Unix."""

import hashlib
import ipaddress
import json
import os
from pathlib import Path
import re
import stat
import subprocess
import sys
import tempfile
from urllib.parse import urlsplit

HELPERS = ("codex-cloud-account-setup.py", "sync-codex-cloud.js",
           "scan-codex-cloud-account.js", "codex-cloud-scan-state.py")


def require(condition):
    if not condition:
        raise ValueError("invalid reader setup")


def private(path, directory=False):
    info = path.lstat()
    kind, mode = (stat.S_ISDIR, 0o700) if directory else (stat.S_ISREG, 0o600)
    require(kind(info.st_mode) and info.st_uid == os.getuid()
            and stat.S_IMODE(info.st_mode) == mode and path.resolve() == path)


def read_private(path):
    private(path)
    require(path.stat().st_size <= 64 * 1024)
    return path.read_bytes()


def write_once(path, data):
    if path.exists() or path.is_symlink():
        require(read_private(path) == data)
        return
    with tempfile.NamedTemporaryFile(dir=path.parent) as file:
        file.write(data)
        file.flush()
        os.fsync(file.fileno())
        try:
            os.link(file.name, path)
        except FileExistsError:
            require(read_private(path) == data)


def uid(value):
    return (isinstance(value, str)
            and re.fullmatch(r"[0-9a-f]{8}(?:-[0-9a-f]{4}){3}-[0-9a-f]{12}", value)
            and value != "00000000-0000-0000-0000-000000000000")


def loopback(host):
    try:
        return ipaddress.ip_address(host).is_loopback
    except ValueError:
        return host == "localhost"


def validate(root, config):
    require(set(config) == {"timnehPath", "gateway", "exportSourceId", "nodeAddress",
                            "collectorId", "profile", "accountBinding", "privateReferences",
                            "notBefore"})
    require(all(isinstance(config[key], str) for key in
                ("timnehPath", "gateway", "nodeAddress", "profile", "accountBinding")))
    timneh = Path(config["timnehPath"])
    require(timneh.is_absolute() and timneh.resolve() == timneh
            and timneh.is_file() and os.access(timneh, os.X_OK))
    require(all(not any(ord(char) < 32 or ord(char) == 127 for char in value)
                for value in (str(root), str(timneh), config["profile"])))
    gateway = urlsplit(config["gateway"])
    require(gateway.scheme in {"http", "https"} and gateway.hostname
            and gateway.username is None and "?" not in config["gateway"] and "#" not in config["gateway"]
            and not any(char.isspace() or ord(char) < 32 for char in config["gateway"])
            and (gateway.scheme == "https" or loopback(gateway.hostname))
            and config["gateway"] == config["gateway"].rstrip("/"))
    require(re.fullmatch(r"[a-z0-9._-]+@[a-z0-9.-]+", config["nodeAddress"])
            and uid(config["collectorId"]) and uid(config["exportSourceId"])
            and config["profile"].strip() == config["profile"] and config["profile"]
            and re.fullmatch(r"[a-zA-Z0-9_-]{1,200}", config["accountBinding"])
            and type(config["notBefore"]) is int and 0 < config["notBefore"] < 2**53 - 1)
    refs = config["privateReferences"]
    require(isinstance(refs, list) and len(refs) == 2 and all(
        isinstance(ref, dict) and set(ref) == {"id", "createdAt"} and uid(ref["id"])
        and type(ref["createdAt"]) is int and 0 < ref["createdAt"] < 2**53 for ref in refs))
    require(refs[0]["id"] != refs[1]["id"])

    enrollment = json.loads(read_private(root / "enrollment.json"))
    require(set(enrollment) == {"version", "url", "source", "key"}
            and type(enrollment["version"]) is int and enrollment["version"] == 1
            and enrollment["url"] == config["gateway"] and enrollment["source"] == config["exportSourceId"]
            and isinstance(enrollment["key"], str) and enrollment["key"].startswith("timneh_collector_"))

    command = [str(timneh), "call", "source_list", f'collector={config["collectorId"]}',
               f'node={config["nodeAddress"]}', "--node", config["gateway"], "--json"]
    result = subprocess.run(command, stdin=subprocess.DEVNULL, stdout=subprocess.PIPE,
                            stderr=subprocess.DEVNULL, timeout=6, check=True)
    sources = json.loads(result.stdout)["items"]
    require(len(sources) == 1 and all(sources[0].get(key) == value for key, value in {
        "id": config["exportSourceId"], "collector_id": config["collectorId"],
        "adapter": "provider-session-export", "profile": config["profile"], "status": "active",
    }.items()))


def digest(data):
    return hashlib.sha256(data).hexdigest()


def setup(root, input_):
    config = json.loads(read_private(input_))
    settings = root / "settings.json"
    if settings.exists() or settings.is_symlink():
        stored = json.loads(read_private(settings))
        require(stored["config"] == config)
        load(root, stored)
        return

    validate(root, config)
    hashes = {}
    for name in HELPERS:
        content = Path(__file__).resolve().with_name(name).read_bytes()
        write_once(root / name, content)
        hashes[name] = digest(content)
    write_once(settings, (json.dumps({"config": config, "hashes": hashes}, sort_keys=True) + "\n").encode())


def load(root, stored):
    require(set(stored["hashes"]) == set(HELPERS))
    helpers = {name: read_private(root / name) for name in HELPERS}
    require(all(digest(content) == stored["hashes"][name] for name, content in helpers.items()))
    config = stored["config"]
    validate(root, config)
    return {
        "scripts": [helpers[name].decode() for name in HELPERS[1:3]],
        "options": {
            **{key: config[key] for key in
               ("timnehPath", "gateway", "exportSourceId", "accountBinding", "notBefore")},
            "enrollmentPath": str(root / "enrollment.json"),
            "statePath": str(root / "checkpoint.sqlite"),
            "stateHelperPath": str(root / "codex-cloud-scan-state.py"),
        },
        "privateReferences": config["privateReferences"],
    }


def main():
    os.umask(0o077)
    action, raw_root, *args = sys.argv[1:]
    root = Path(raw_root)
    require(root.is_absolute())
    private(root, directory=True)
    if action == "setup" and len(args) == 1:
        setup(root, Path(args[0]))
        print("Account reader configured.")
    elif action == "load" and not args and Path(__file__).resolve() == root / HELPERS[0]:
        print(json.dumps(load(root, json.loads(read_private(root / "settings.json")))))
    else:
        raise ValueError("invalid reader action")


if __name__ == "__main__":
    try:
        main()
    except (OSError, ValueError, KeyError, TypeError, subprocess.SubprocessError):
        sys.exit("Account reader setup or destination verification failed.")
