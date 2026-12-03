"""Private checkpoint for the Codex Cloud sandbox scan."""

import hashlib
import json
import os
import sqlite3
import stat
import sys
from pathlib import Path


def visible_fingerprint(response, previous_count):
    digest = hashlib.sha256()
    count = 0

    def add(value):
        digest.update(json.dumps(value, ensure_ascii=True, separators=(",", ":")).encode("ascii"))
        digest.update(b"\n")

    add(response["thread"].get("title"))
    prefix = digest.hexdigest() if previous_count == 0 else None
    for turn in reversed(response["turns"]):
        for item in turn["items"]:
            kind = item["type"]
            if kind == "userMessage":
                text = "\n".join(part["text"] for part in item["content"] if part["type"] == "text")
            elif kind == "agentMessage" and item.get("phase") == "final_answer":
                text = item["text"]
            else:
                continue
            if not text.strip():
                continue
            add([turn["id"], item["id"], kind, text])
            count += 1
            if count == previous_count:
                prefix = digest.hexdigest()
    return count, digest.hexdigest(), prefix


def open_checkpoint(path):
    parent = path.parent.stat()
    if parent.st_uid != os.getuid() or parent.st_mode & 0o077:
        raise ValueError("checkpoints require an owner-only directory")
    flags = os.O_CREAT | os.O_EXCL | os.O_NOFOLLOW | os.O_WRONLY
    try:
        os.close(os.open(path, flags, 0o600))
    except FileExistsError:
        pass
    file = path.lstat()
    if not stat.S_ISREG(file.st_mode) or file.st_uid != os.getuid() or file.st_mode & 0o077:
        raise ValueError("invalid checkpoint file")
    return sqlite3.connect(path, timeout=5, isolation_level=None)


def run(path, binding, action, arguments):
    with open_checkpoint(path) as db:
        db.execute("begin immediate")
        db.execute("create table if not exists scan (binding text, cursor text, revision integer)")
        db.execute("create table if not exists excluded (id text primary key)")
        db.execute("create table if not exists receipts (id text primary key, updated_at integer, settled integer not null)")
        state = db.execute("select binding, cursor, revision from scan").fetchone()
        if state is None and action == "read":
            db.execute("insert into scan values (?, null, 0)", (binding,))
            return {"cursor": None, "revision": 0}
        if state is None or state[0] != binding:
            raise ValueError("the checkpoint belongs to a different enrollment")
        _, cursor, revision = state
        if action == "read":
            return {"cursor": cursor, "revision": revision}

        if int(arguments[0]) != revision:
            raise ValueError("the checkpoint changed; retry")
        if action == "watch":
            watches = []
            for item in arguments[1:]:
                if db.execute("select 1 from excluded where id = ?", (item,)).fetchone() is not None:
                    continue
                receipt = db.execute("select updated_at, settled from receipts where id = ?", (item,)).fetchone()
                watches.append([item, None if receipt is None else [receipt[0], bool(receipt[1])]])
            return watches
        if action != "commit":
            raise ValueError("unexpected action")
        excluded, receipts, retry = map(json.loads, arguments[2:])
        db.executemany("insert or ignore into excluded values (?)", [(item,) for item in excluded])
        db.executemany("delete from receipts where id = ?", [(item,) for item in excluded + retry])
        db.executemany(
            "insert into receipts values (?,?,?) "
            "on conflict (id) do update set updated_at = excluded.updated_at, settled = excluded.settled",
            receipts,
        )
        db.execute("update scan set cursor = ?, revision = revision + 1", (arguments[1] or None,))
        return True


def run_account(path, binding, action, arguments):
    with open_checkpoint(path) as db:
        db.execute("begin immediate")
        db.execute("create table if not exists account_scan "
                   "(binding text, active text, archived text, revision integer)")
        db.execute("create table if not exists account_chats "
                   "(id text primary key, listed_at integer, imported_at integer, "
                   "settled integer not null, excluded integer not null, next_try integer not null)")
        columns = {column[1] for column in db.execute("pragma table_info(account_chats)")}
        if "visible_count" not in columns:
            db.execute("alter table account_chats add column visible_count integer")
            db.execute("alter table account_chats add column visible_hash text")
        db.execute("create index if not exists account_ready "
                   "on account_chats(excluded, next_try, listed_at)")
        state = db.execute("select binding, active, archived, revision from account_scan").fetchone()
        if state is None and action == "account-read":
            db.execute("insert into account_scan values (?, null, null, 0)", (binding,))
            return {"active": None, "archived": None, "revision": 0}
        if state is None or state[0] != binding:
            raise ValueError("the checkpoint belongs to a different account enrollment")
        _, active, archived, revision = state
        if action == "account-read":
            return {"active": active, "archived": archived, "revision": revision}
        if int(arguments[0]) != revision:
            raise ValueError("the checkpoint changed; retry")
        if action == "account-discover":
            active, archived, rows = map(json.loads, arguments[1:])
            db.executemany(
                "insert into account_chats(id, listed_at, imported_at, settled, excluded, next_try) "
                "values (?, ?, null, 0, 0, 0) "
                "on conflict (id) do update set "
                "next_try = case when excluded.listed_at > account_chats.listed_at "
                "then 0 else account_chats.next_try end, "
                "listed_at = max(account_chats.listed_at, excluded.listed_at) "
                "where account_chats.excluded = 0",
                rows,
            )
            db.execute("update account_scan set active = ?, archived = ?, revision = revision + 1",
                       (active, archived))
            waiting = db.execute(
                "select id, imported_at, settled, visible_count, visible_hash from account_chats "
                "where excluded = 0 and next_try <= cast(strftime('%s', 'now') as integer) "
                "and (settled = 0 or listed_at > imported_at or visible_count is null) "
                "order by next_try, listed_at, id limit 6"
            ).fetchall()
            return {"revision": revision + 1,
                    "more": len(waiting) > 5,
                    "watches": [[item, [updated, bool(settled), count, digest]]
                                for item, updated, settled, count, digest in waiting[:5]]}
        if action != "account-commit":
            raise ValueError("unexpected account action")
        excluded, receipts, retry = map(json.loads, arguments[1:])
        db.executemany("update account_chats set excluded = 1 where id = ?",
                       [(item,) for item in excluded])
        db.executemany("update account_chats set imported_at = ?, settled = ?, "
                       "visible_count = ?, visible_hash = ?, "
                       "next_try = cast(strftime('%s', 'now') as integer) + 30 where id = ?",
                       [(updated, settled, count, digest, item)
                        for item, updated, settled, count, digest in receipts])
        db.executemany("update account_chats set next_try = cast(strftime('%s', 'now') as integer) + 30 where id = ?",
                       [(item,) for item in retry])
        db.execute("update account_scan set revision = revision + 1")
        return True


if __name__ == "__main__":
    try:
        _, filename, key, command, *values = sys.argv
        operation = run_account if command.startswith("account-") else run
        print(json.dumps(operation(Path(filename), key, command, values)))
    except (OSError, ValueError, sqlite3.Error):
        sys.exit(1)
