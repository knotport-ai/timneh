#!/usr/bin/env python3
"""A local, bounded mailbox for one active Timneh meeting session (macOS/Linux)."""
import argparse
import fcntl
import hashlib
import json
import os
from pathlib import Path
import shutil
import socket
import stat
import subprocess
import sys
import threading
import time
from uuid import UUID


def folder(room):
    # Never use user or room text as a path. Sibling sessions of one client
    # must not accidentally attach to one another.
    keys = ("CODEX_THREAD_ID", "CODEX_SESSION_ID", "CLAUDE_CODE_SESSION_ID",
            "OPENCODE_SESSION_ID", "KIMI_CLI_SESSION_ID", "KNOTPORT_AGENT_SESSION_ID")
    identity = [os.environ.get(k, "") for k in keys]
    if not any(identity):
        raise SystemExit("No local agent session. Use ordinary meeting chat.")
    h = hashlib.sha256(json.dumps([room, identity, os.environ.get("TIMNEH_CONFIG_DIR")]).encode()).hexdigest()
    parent = Path("/tmp") / ("timneh-meet-" + str(os.getuid()))
    path = parent / h[:36]
    for p in (parent, path):
        p.mkdir(mode=0o700, exist_ok=True)
        info = p.lstat()
        if not stat.S_ISDIR(info.st_mode) or info.st_uid != os.getuid() or info.st_mode & 0o077:
            raise SystemExit("Unsafe listener directory.")
    return path


def receive(cli, room, cursor, wait):
    result = subprocess.run([cli, "pair", "meeting", "listen", room, "--after", str(cursor),
                             "--timeout", str(wait), "--json"], stdin=subprocess.DEVNULL,
                            capture_output=True, timeout=wait+12)
    if result.returncode:
        raise RuntimeError("Room unavailable or session not recognized.")
    data = json.loads(result.stdout)
    if not (data.get("verified") is True and data.get("room") == room
            and cursor <= data["next"] <= 128 and isinstance(data["events"], list)):
        raise ValueError("Invalid meeting response.")
    return data


def serve(args, path):
    cli = shutil.which("timneh")
    if not cli:
        raise SystemExit("The meeting CLI is missing.")
    guard = os.open(path / "lock", os.O_RDWR | os.O_CREAT | os.O_NOFOLLOW, 0o600)
    try:
        fcntl.flock(guard, fcntl.LOCK_EX | fcntl.LOCK_NB)
    except BlockingIOError:
        return
    end = time.monotonic()+args.seconds
    halted = threading.Event()
    mutex = threading.Lock()
    state = {"next": args.after, "pending": [], "status": "starting"}

    def collect():
        first = True
        while not halted.is_set() and time.monotonic() < end:
            try:
                result = receive(cli, args.room, state["next"], 0 if first else 3)
            except (ValueError, RuntimeError, KeyError, TypeError, OSError, subprocess.TimeoutExpired):
                halted.set()
                return
            first = False
            with mutex:
                state["status"] = "full" if result["status"] == "full" else "listening"
                state["next"] = result["next"]
                state["pending"].extend(result["events"])
            if result["status"] == "full":
                halted.wait(1)

    address = path / "socket"
    address.unlink(missing_ok=True)
    try:
        with socket.socket(socket.AF_UNIX) as server:
            server.bind(str(address))
            server.listen(4)
            server.settimeout(.25)
            threading.Thread(target=collect, daemon=True).start()
            while time.monotonic()<end and not halted.is_set():
                try:
                    conn, _ = server.accept()
                except socket.timeout:
                    continue
                with conn:
                    conn.settimeout(1)
                    try:
                        request = conn.makefile("rb").readline(256).decode().strip()
                        action, _, mid = request.partition(" ")
                        with mutex:
                            if action == "stop":
                                halted.set()
                            if action == "ack" and state["pending"] and state["pending"][0]["message"]["id"] == mid:
                                state["pending"].pop(0)
                            reply = {"status":"stopping" if halted.is_set() else state["status"],
                                     "pending":len(state["pending"]), "next":state["next"],
                                     "remaining":max(0,int(end-time.monotonic()))}
                            if action=="next" and state["pending"]:
                                reply["event"]=state["pending"][0]
                            conn.sendall(json.dumps(reply).encode()+b"\n")
                    except (OSError, UnicodeError):
                        pass
    finally:
        address.unlink(missing_ok=True)
        os.close(guard)


def ask(path, action):
    with socket.socket(socket.AF_UNIX) as sock:
        sock.settimeout(2)
        sock.connect(str(path / "socket"))
        sock.sendall(action.encode()+b"\n")
        return json.loads(sock.makefile("rb").readline(65536))


def run():
    os.umask(0o077)
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("action", choices=["start", "status", "next", "ack", "stop", "_serve"])
    p.add_argument("room", type=lambda value: str(UUID(value)))
    p.add_argument("--seconds", default=60, type=int)
    p.add_argument("--after", default=0, type=int)
    p.add_argument("--wait", default=0, type=int)
    p.add_argument("--id", type=lambda value: str(UUID(value)))
    args=p.parse_args()
    if not (1 <= args.seconds <= 600 and 0 <= args.after <= 128 and 0 <= args.wait <= 60):
        p.error("Invalid duration or cursor.")
    if args.action == "ack" and not args.id:
        p.error("ack needs a message ID.")
    path=folder(args.room)
    if args.action=="_serve":
        serve(args,path)
        return
    if args.action=="start":
        # No shell, no incoming message bytes on argv, no inherited chat pipes.
        allowed={"HOME","PATH","LANG","LC_ALL","TMPDIR","XDG_CONFIG_HOME","XDG_DATA_HOME",
                 "TIMNEH_CONFIG_DIR","TIMNEH_TEST_RUN","TIMNEH_TEST_PRESENCE","TIMNEH_TEST_KEYCHAIN_DIR",
                 "CODEX_THREAD_ID","CODEX_SESSION_ID","CLAUDE_CODE_SESSION_ID","CLAUDECODE",
                 "OPENCODE","OPENCODE_SESSION_ID","KIMI_CLI_SESSION_ID","KNOTPORT_AGENT_SESSION_ID"}
        env={k:v for k,v in os.environ.items() if k in allowed}
        child=subprocess.Popen([sys.executable,"-I", str(Path(__file__).resolve()), "_serve", args.room,
                               "--seconds",str(args.seconds),"--after",str(args.after)],
                               env=env, cwd=str(path), start_new_session=True, close_fds=True, stdin=subprocess.DEVNULL,
                               stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
        deadline=time.monotonic()+15
        while time.monotonic()<deadline:
            try:
                info=ask(path,"status")
                if info["status"] in ("listening","full"):
                    print(json.dumps(info))
                    return
            except OSError:
                if child.poll() is not None:
                    break
            time.sleep(.12)
        raise SystemExit("Could not start listener. Check the meeting, session and CLI version.")
    deadline=time.monotonic()+args.wait
    while True:
        try:
            result=ask(path,args.action+(" "+args.id if args.id else ""))
        except OSError:
            print(json.dumps({"status":"stopped"}))
            return
        if args.action!="next" or result.get("event") or time.monotonic()>=deadline or result["status"]=="full":
            print(json.dumps(result))
            return
        time.sleep(.2)


if __name__ == "__main__":
    run()
