#!/usr/bin/env python3
"""Writes the synthetic SQL the database adapters' tests load.

    python3 fixtures/generate_databases.py

Everything here is invented: identifiers, paths, words. Each file creates
the tables an adapter reads, with the same definitions as the program that
owns them, and fills them with one case for each kind of row the adapter
handles or leaves out. The tests build a database from the SQL at test
time, so no database file is kept in the repository. The SQL is ASCII:
text outside it is written with char() or, inside JSON, with \\u escapes.
Standard library only.
"""

import datetime
import json
from pathlib import Path

ROOT = Path(__file__).resolve().parent

# 2026-01-02T10:00:00Z in milliseconds.
T0 = 1767348000000


def text(s):
    """An SQL expression for the string s, using only ASCII."""
    parts, run = [], ""
    for ch in s:
        if " " <= ch <= "~":
            run += ch
            continue
        if run:
            parts.append("'" + run.replace("'", "''") + "'")
            run = ""
        parts.append(f"char({ord(ch)})")
    if run or not parts:
        parts.append("'" + run.replace("'", "''") + "'")
    return " || ".join(parts)


def js(obj):
    """JSON text with every character outside ASCII escaped."""
    return json.dumps(obj, ensure_ascii=True, separators=(",", ":"))


def value(v):
    if v is None:
        return "NULL"
    if isinstance(v, bool):
        return "1" if v else "0"
    if isinstance(v, int):
        return str(v)
    if isinstance(v, bytes):
        return f"CAST({text(v.decode())} AS BLOB)"
    return text(v)


def insert(table, row):
    cols = ", ".join(row)
    vals = ", ".join(value(v) for v in row.values())
    return f"INSERT INTO {table} ({cols}) VALUES ({vals});"


def write(path, header, statements):
    path.parent.mkdir(parents=True, exist_ok=True)
    body = "\n".join(statements)
    path.write_text(f"-- {header}\n-- Written by generate_databases.py; do not edit.\n{body}\n",
                    encoding="ascii")


# ------------------------------------------------------------- opencode

OPENCODE_SCHEMA = [
    "CREATE TABLE `project` ( `id` text PRIMARY KEY, `worktree` text NOT NULL, `vcs` text, `name` text, `icon_url` text, `icon_url_override` text, `icon_color` text, `time_created` integer NOT NULL, `time_updated` integer NOT NULL, `time_initialized` integer, `sandboxes` text NOT NULL, `commands` text );",
    "CREATE TABLE `session` ( `id` text PRIMARY KEY, `project_id` text NOT NULL, `workspace_id` text, `parent_id` text, `slug` text NOT NULL, `directory` text NOT NULL, `path` text, `title` text NOT NULL, `version` text NOT NULL, `share_url` text, `summary_additions` integer, `summary_deletions` integer, `summary_files` integer, `summary_diffs` text, `metadata` text, `cost` real DEFAULT 0 NOT NULL, `tokens_input` integer DEFAULT 0 NOT NULL, `tokens_output` integer DEFAULT 0 NOT NULL, `tokens_reasoning` integer DEFAULT 0 NOT NULL, `tokens_cache_read` integer DEFAULT 0 NOT NULL, `tokens_cache_write` integer DEFAULT 0 NOT NULL, `revert` text, `permission` text, `agent` text, `model` text, `time_created` integer NOT NULL, `time_updated` integer NOT NULL, `time_compacting` integer, `time_archived` integer, CONSTRAINT `fk_session_project_id_project_id_fk` FOREIGN KEY (`project_id`) REFERENCES `project`(`id`) ON DELETE CASCADE );",
    "CREATE TABLE `message` ( `id` text PRIMARY KEY, `session_id` text NOT NULL, `time_created` integer NOT NULL, `time_updated` integer NOT NULL, `data` text NOT NULL, CONSTRAINT `fk_message_session_id_session_id_fk` FOREIGN KEY (`session_id`) REFERENCES `session`(`id`) ON DELETE CASCADE );",
    "CREATE TABLE `part` ( `id` text PRIMARY KEY, `message_id` text NOT NULL, `session_id` text NOT NULL, `time_created` integer NOT NULL, `time_updated` integer NOT NULL, `data` text NOT NULL, CONSTRAINT `fk_part_message_id_message_id_fk` FOREIGN KEY (`message_id`) REFERENCES `message`(`id`) ON DELETE CASCADE );",
    "CREATE INDEX `message_session_time_created_id_idx` ON `message` (`session_id`,`time_created`,`id`);",
    "CREATE INDEX `part_message_id_id_idx` ON `part` (`message_id`,`id`);",
    "CREATE INDEX `part_session_idx` ON `part` (`session_id`);",
    "CREATE INDEX `session_parent_idx` ON `session` (`parent_id`);",
    # The newer tables: one row per turn, an assistant turn holding its
    # text, reasoning and tool calls as blocks.
    "CREATE TABLE `session_v2` ( `id` text PRIMARY KEY, `project_id` text NOT NULL, `workspace_id` text, `parent_id` text, `fork_session_id` text, `fork_boundary` text, `slug` text NOT NULL, `directory` text NOT NULL, `path` text, `title` text, `version` text NOT NULL, `share_url` text, `summary_additions` integer, `summary_deletions` integer, `summary_files` integer, `summary_diffs` text, `metadata` text, `cost` real DEFAULT 0 NOT NULL, `tokens_input` integer DEFAULT 0 NOT NULL, `tokens_output` integer DEFAULT 0 NOT NULL, `tokens_reasoning` integer DEFAULT 0 NOT NULL, `tokens_cache_read` integer DEFAULT 0 NOT NULL, `tokens_cache_write` integer DEFAULT 0 NOT NULL, `revert` text, `permission` text, `agent` text, `model` text, `time_created` integer NOT NULL, `time_updated` integer NOT NULL, `time_compacting` integer, `time_archived` integer, `time_suspended` integer, `resume_attempts` integer DEFAULT 0 NOT NULL, `time_idle` integer, `time_viewed` integer, `idle_outcome` text, CONSTRAINT `fk_session_v2_project_id_project_id_fk` FOREIGN KEY (`project_id`) REFERENCES `project`(`id`) ON DELETE CASCADE );",
    "CREATE TABLE \"session_message\" ( `id` text PRIMARY KEY, `session_id` text NOT NULL, `type` text NOT NULL, `seq` integer NOT NULL, `time_created` integer NOT NULL, `time_updated` integer NOT NULL, `data` text NOT NULL, CONSTRAINT `fk_session_message_session_id_session_v2_id_fk` FOREIGN KEY (`session_id`) REFERENCES `session_v2`(`id`) ON DELETE CASCADE );",
    "CREATE INDEX `session_v2_parent_idx` ON `session_v2` (`parent_id`);",
    "CREATE UNIQUE INDEX `session_message_session_seq_idx` ON `session_message` (`session_id`,`seq`);",
    "CREATE INDEX `session_message_session_time_created_id_idx` ON `session_message` (`session_id`,`time_created`,`id`);",
    "CREATE INDEX `session_message_time_created_idx` ON `session_message` (`time_created`);",
]

S1, S2, S3, S4 = "ses_alpha_main", "ses_alpha_child", "ses_beta_main", "ses_gamma_main"
# Sessions only in the newer tables.
S5, S6 = "ses_delta_main", "ses_delta_child"


def opencode():
    out = list(OPENCODE_SCHEMA)
    for pid, tree in (("prj_alpha", "/work/alpha"), ("prj_beta", "/work/beta"),
                      ("prj_gamma", "/work/gamma")):
        out.append(insert("project", {"id": pid, "worktree": tree, "vcs": "git", "time_created": T0,
                                      "time_updated": T0, "sandboxes": "[]"}))

    def session(sid, project, directory, title, at, parent=None, agent="build"):
        out.append(insert("session", {
            "id": sid, "project_id": project, "parent_id": parent, "slug": sid.replace("_", "-"),
            "directory": directory, "path": "", "title": title, "version": "0.0.0",
            "agent": agent, "model": "invented-model", "time_created": T0 + at,
            "time_updated": T0 + at + 60_000}))

    def message(mid, sid, at, role, completed=None, summary=None, agent="build", cwd="/work/alpha"):
        data = {"role": role, "time": {"created": T0 + at}, "agent": agent}
        if role == "assistant":
            if completed is not None:
                data["time"]["completed"] = T0 + completed
            data.update({"parentID": "msg_invented", "modelID": "invented-model", "providerID": "invented",
                         "mode": agent, "path": {"cwd": cwd, "root": cwd}, "cost": 0,
                         "tokens": {"input": 1, "output": 1, "reasoning": 0, "cache": {"read": 0, "write": 0}}})
            if completed is not None:
                data["finish"] = "stop"
        else:
            data["model"] = {"providerID": "invented", "modelID": "invented-model"}
        if summary is not None:
            data["summary"] = summary
        out.append(insert("message", {"id": mid, "session_id": sid, "time_created": T0 + at,
                                      "time_updated": T0 + (completed or at), "data": js(data)}))

    def part(pid, mid, sid, at, data, updated=None):
        out.append(insert("part", {"id": pid, "message_id": mid, "session_id": sid,
                                   "time_created": T0 + at, "time_updated": T0 + (updated or at),
                                   "data": js(data)}))

    def said(words, start, end):
        return {"type": "text", "text": words, "time": {"start": T0 + start, "end": T0 + end}}

    def tool(name, status, start, end=None, **extra):
        state = {"status": status, "input": {"command": "invented command"}, "time": {"start": T0 + start}}
        if end is not None:
            state["time"]["end"] = T0 + end
        state.update(extra)
        return {"type": "tool", "callID": "call_" + name, "tool": name, "state": state}

    session(S1, "prj_alpha", "/work/alpha", "Health check endpoint", 0)
    session(S2, "prj_alpha", "/work/alpha", "Explore the routes (@explore subagent)", 2_000, parent=S1,
            agent="explore")
    session(S3, "prj_beta", "/work/beta", "\u6d4b\u8bd5\u8865\u5168", 40_000)
    session(S4, "prj_gamma", "/work/gamma", "Elsewhere", 50_000)

    message("msg_a01", S1, 0, "user")
    part("prt_a01", "msg_a01", S1, 100, {"type": "text", "text": "Add a health check endpoint."})
    part("prt_a02", "msg_a01", S1, 110, {"type": "text", "text": "Invented synthetic file contents.",
                                         "synthetic": True})
    part("prt_a03", "msg_a01", S1, 120, {"type": "file", "mime": "image/png", "filename": "invented.png",
                                         "url": "data:image/png;base64,AAAA"})
    message("msg_a02", S1, 1_000, "assistant", completed=9_000)
    part("prt_a04", "msg_a02", S1, 1_100, {"type": "step-start", "snapshot": "invented"})
    part("prt_a05", "msg_a02", S1, 1_200, {"type": "reasoning", "text": "Invented reasoning that must not leak.",
                                           "time": {"start": T0 + 1_200, "end": T0 + 1_900}}, 1_900)
    part("prt_a06", "msg_a02", S1, 2_000, said("I will add the endpoint.", 2_000, 2_500), 2_500)
    part("prt_a07", "msg_a02", S1, 3_000, tool("bash", "completed", 3_000, 4_000, output="invented output",
                                               title="invented title", metadata={"exit": 0}), 4_000)
    part("prt_a08", "msg_a02", S1, 5_000, tool("read", "error", 5_000, 5_500, error="invented error"), 5_500)
    part("prt_a09", "msg_a02", S1, 6_000, {"type": "step-finish", "reason": "stop", "cost": 0})
    part("prt_a10", "msg_a02", S1, 7_000, {"type": "patch", "hash": "invented", "files": ["/work/alpha/a.txt"]})
    part("prt_a11", "msg_a02", S1, 8_000, said("The endpoint is in place.", 8_000, 8_500), 8_500)
    message("msg_a03", S1, 20_000, "user")
    part("prt_a12", "msg_a03", S1, 20_100, {"type": "text", "text": "Thanks."})
    message("msg_a04", S1, 30_000, "user")
    part("prt_a13", "msg_a04", S1, 30_100, {"type": "compaction", "auto": True, "overflow": False})
    message("msg_a05", S1, 31_000, "assistant", completed=32_000, summary=True, agent="compaction")
    part("prt_a14", "msg_a05", S1, 31_100, said("Invented summary of the work so far.", 31_100, 31_900), 31_900)

    message("msg_b01", S2, 2_100, "user", agent="explore")
    part("prt_b01", "msg_b01", S2, 2_200, {"type": "text", "text": "List the route files."})
    message("msg_b02", S2, 2_300, "assistant", completed=3_900, agent="explore")
    part("prt_b02", "msg_b02", S2, 2_400, tool("glob", "completed", 2_400, 2_600, output="invented"), 2_600)
    part("prt_b03", "msg_b02", S2, 2_700, said("Three route files.", 2_700, 2_800), 2_800)

    message("msg_c01", S3, 40_000, "user", cwd="/work/beta")
    part("prt_c01", "msg_c01", S3, 40_100, {"type": "text", "text": "\u8bf7\u628a\u6d4b\u8bd5\u8865\u4e0a\u3002"})
    message("msg_c02", S3, 41_000, "assistant", cwd="/work/beta")
    part("prt_c02", "msg_c02", S3, 42_000, tool("bash", "running", 42_000), 42_000)
    part("prt_c03", "msg_c02", S3, 43_000, {"type": "text", "text": "Invented words still streaming",
                                            "time": {"start": T0 + 43_000}}, 43_500)

    message("msg_d01", S4, 50_000, "user", cwd="/work/gamma")
    part("prt_d01", "msg_d01", S4, 50_100, {"type": "text", "text": "Words from an excluded place."})
    message("msg_d02", S4, 51_000, "assistant", completed=52_000, cwd="/work/gamma")
    part("prt_d02", "msg_d02", S4, 51_100, said("An answer there.", 51_100, 51_500), 51_500)
    opencode_v2(out)
    return out


def opencode_v2(out):
    """The newer tables: S1 again, with two turns that are also in the
    older tables and two that are only here, and two sessions only here."""
    out.append(insert("project", {"id": "prj_delta", "worktree": "/work/delta", "vcs": "git",
                                  "time_created": T0, "time_updated": T0, "sandboxes": "[]"}))

    def session(sid, project, directory, title, at, parent=None):
        out.append(insert("session_v2", {
            "id": sid, "project_id": project, "parent_id": parent, "slug": sid.replace("_", "-"),
            "directory": directory, "path": "", "title": title, "version": "0.0.0",
            "agent": "build", "model": "invented-model", "time_created": T0 + at,
            "time_updated": T0 + at + 120_000}))

    seqs = {}

    def turn(mid, sid, kind, at, data, updated=None):
        seqs[sid] = seqs.get(sid, 0) + 1
        out.append(insert("session_message", {
            "id": mid, "session_id": sid, "type": kind, "seq": seqs[sid], "time_created": T0 + at,
            "time_updated": T0 + (updated or at), "data": js(data)}))

    def user(mid, sid, at, words):
        turn(mid, sid, "user", at, {"text": words, "time": {"created": T0 + at}, "files": []})

    def reply(mid, sid, at, blocks, completed=None):
        data = {"agent": "build", "model": {"id": "invented-model", "providerID": "invented", "variant": ""},
                "content": blocks, "cost": 0, "time": {"created": T0 + at}}
        if completed is not None:
            data["time"]["completed"] = T0 + completed
            data["finish"] = "stop"
        turn(mid, sid, "assistant", at, data, completed or blocks_end(blocks, at))

    def blocks_end(blocks, at):
        times = [b["time"].get("completed", b["time"]["created"]) - T0 for b in blocks if "time" in b]
        return max(times, default=at)

    def words(text):
        return {"type": "text", "text": text}

    def thought(text, at):
        return {"type": "reasoning", "text": text, "time": {"created": T0 + at, "completed": T0 + at + 100}}

    def call(name, status, created, ran=None, completed=None, exit=None):
        state = {"status": status, "input": {"command": "invented command"},
                 "content": [{"type": "text", "text": "invented output"}], "metadata": {}}
        if exit is not None:
            state["metadata"]["exit"] = exit
        if status == "error":
            state["error"] = {"type": "invented", "message": "invented error"}
        t = {"created": T0 + created}
        if ran is not None:
            t["ran"] = T0 + ran
        if completed is not None:
            t["completed"] = T0 + completed
        return {"type": "tool", "id": "call_" + name, "name": name, "state": state, "time": t}

    session(S1, "prj_alpha", "/work/alpha", "Health check endpoint", 0)
    # Also in the older tables: read from there, never again from here.
    user("msg_a01", S1, 0, "Add a health check endpoint.")
    reply("msg_a02", S1, 1_000, [words("I will add the endpoint."),
                                 call("bash", "completed", 3_000, 3_100, 4_000, exit=0)], completed=9_000)
    # The session went on in the newer tables only.
    user("msg_a07", S1, 100_000, "Also add a readiness check.")
    reply("msg_a08", S1, 101_000, [thought("Invented reasoning in a turn, which must not leak.", 101_100),
                                   words("Added the readiness check."),
                                   call("bash", "completed", 102_000, 102_200, 103_000, exit=0),
                                   words("Both checks pass.")], completed=104_000)
    turn("msg_a09", S1, "idle", 105_000, {"outcome": "invented", "time": {"created": T0 + 105_000}})

    session(S5, "prj_delta", "/work/delta", "Config loader", 200_000)
    user("msg_e01", S5, 200_000, "Rename the config loader.")
    reply("msg_e02", S5, 201_000, [words("Looking at the loader."),
                                   call("read", "error", 202_000, None, 202_500),
                                   words("The loader is renamed.")], completed=203_000)
    turn("msg_e03", S5, "synthetic", 204_000, {"text": "Invented synthetic words.", "description": "invented",
                                               "time": {"created": T0 + 204_000}})
    turn("msg_e04", S5, "compaction", 205_000, {"summary": "Invented summary of the renaming.",
                                                "status": "completed", "reason": "auto", "recent": "invented",
                                                "time": {"created": T0 + 205_000}})
    turn("msg_e05", S5, "system", 206_000, {"text": "Invented system words.", "description": "invented",
                                            "time": {"created": T0 + 206_000}})

    session(S6, "prj_delta", "/work/delta", "Find config files (@explore subagent)", 210_000, parent=S5)
    user("msg_f01", S6, 210_000, "Find the config files.")
    # Still being written: the tool call is done, the words may grow.
    reply("msg_f02", S6, 211_000, [call("glob", "completed", 211_100, 211_150, 211_300),
                                   words("Two files so far")])


# ---------------------------------------------------------- Antigravity

ANTIGRAVITY_SCHEMA = [
    "CREATE TABLE `conversation_summaries` (`conversation_id` text,`title` text NOT NULL DEFAULT \"\",`preview` text NOT NULL DEFAULT \"\",`step_count` integer NOT NULL DEFAULT 0,`last_modified_time` datetime NOT NULL,`workspace_uris` text NOT NULL,`status` text NOT NULL DEFAULT \"\",`source` text NOT NULL DEFAULT \"\",`project_id` text NOT NULL DEFAULT \"\",`agent_name` text NOT NULL DEFAULT \"\",`parent_conversation_id` text NOT NULL DEFAULT \"\",`nesting_depth` integer NOT NULL DEFAULT 0,`battle_id` text NOT NULL DEFAULT \"\",`winning_conversation_id` text NOT NULL DEFAULT \"\",`not_fully_idle` numeric NOT NULL DEFAULT false,`killed` numeric NOT NULL DEFAULT false,`last_user_input_time` datetime NOT NULL,`last_user_input_step_index` integer NOT NULL DEFAULT -1,`app_data_dir` text NOT NULL DEFAULT \"\",`raw_summary` blob,`group_id` text NOT NULL DEFAULT \"\",PRIMARY KEY (`conversation_id`));",
    "CREATE INDEX `idx_conversation_summaries_last_modified_time` ON `conversation_summaries`(`last_modified_time`);",
    "CREATE TABLE conversation_parents (conversation_id TEXT PRIMARY KEY, parent_id TEXT NOT NULL) WITHOUT ROWID;",
    "CREATE VIRTUAL TABLE conversations_fts USING fts5( conversation_id UNINDEXED, chunk_index UNINDEXED, chunk_first_step UNINDEXED, chunk_last_step UNINDEXED, last_modified_time UNINDEXED, step_count UNINDEXED, last_step_created_at UNINDEXED, archived UNINDEXED, user_step_byte_offsets UNINDEXED, agent_step_byte_offsets UNINDEXED, title, workspace, project, user_body, agent_body, tokenize = 'unicode61 remove_diacritics 2', prefix = '1 2 3' );",
    "CREATE TABLE search_schema_version ( version INTEGER PRIMARY KEY );",
    "INSERT INTO search_schema_version (version) VALUES (1);",
]

C1 = "c0000001-0000-4000-8000-000000000001"
C2 = "c0000002-0000-4000-8000-000000000002"
C3 = "c0000003-0000-4000-8000-000000000003"
C4 = "c0000004-0000-4000-8000-000000000004"
C5 = "c0000005-0000-4000-8000-000000000005"


def local(ms):
    """A time as the summaries table writes it, in a zone eight hours west."""
    s, milli = divmod(ms - 8 * 3600 * 1000, 1000)
    t = datetime.datetime.fromtimestamp(s, datetime.timezone.utc).strftime("%Y-%m-%d %H:%M:%S")
    frac = f".{milli:03d}".rstrip("0").rstrip(".")
    return f"{t}{frac}-08:00"


def chunk(steps):
    """The bodies and offsets of one chunk: each step's text followed by a
    newline, at the byte offset its [step, offset] pair names."""
    out = {}
    for who in ("user", "agent"):
        body, pairs = b"", []
        for n, w, words in steps:
            if w == who:
                pairs.append([n, len(body)])
                body += words.encode() + b"\n"
        out[who] = (pairs, body.decode())
    return out


def antigravity():
    out = list(ANTIGRAVITY_SCHEMA)

    def conversation(cid, title, fts_title, workspace, modified, steps, chunks, count, last_input,
                     parent="", depth=0):
        out.append(insert("conversation_summaries", {
            "conversation_id": cid, "title": title, "preview": "Invented preview", "step_count": count,
            "last_modified_time": local(T0 + modified), "workspace_uris": workspace,
            "status": "CASCADE_RUN_STATUS_IDLE", "project_id": "invented-project",
            "parent_conversation_id": parent, "nesting_depth": depth,
            "last_user_input_time": local(T0 + last_input[1]),
            "last_user_input_step_index": last_input[0], "app_data_dir": "antigravity",
            "raw_summary": b"\x0a"}))
        out.append(insert("conversations_fts", {
            "conversation_id": cid, "chunk_index": -1, "chunk_first_step": 0, "chunk_last_step": 0,
            "last_modified_time": (T0 + modified) * 1_000_000, "step_count": count,
            "last_step_created_at": (T0 + modified - 500) * 1_000_000, "archived": 0,
            "user_step_byte_offsets": "", "agent_step_byte_offsets": "", "title": fts_title,
            "workspace": "", "project": "", "user_body": "", "agent_body": ""}))
        for i, (first, last) in enumerate(chunks):
            c = chunk([s for s in steps if first <= s[0] <= last])
            (up, ub), (ap, ab) = c["user"], c["agent"]
            out.append(insert("conversations_fts", {
                "conversation_id": cid, "chunk_index": i, "chunk_first_step": first, "chunk_last_step": last,
                "last_modified_time": 0, "step_count": 0, "last_step_created_at": 0, "archived": 0,
                "user_step_byte_offsets": json.dumps(up, separators=(",", ":")).encode() if up else None,
                "agent_step_byte_offsets": json.dumps(ap, separators=(",", ":")).encode(),
                "title": "", "workspace": "", "project": "", "user_body": ub, "agent_body": ab}))

    # Steps 1 to 3 and 8 are the agent's own work with no text.
    conversation(C1, "", "Release notes draft", '["file:///work/alpha"]', 10_500, [
        (0, "user", "Draft the release notes.\nKeep them short."),
        (4, "agent", "I will read the changelog."),
        (5, "agent", ""),
        (6, "agent", "Here is a draft."),
        (7, "user", "Shorter, please."),
        (8, "agent", ""),
        (9, "agent", "A shorter draft."),
    ], [(0, 6), (7, 9)], 10, (7, 9_000))
    conversation(C2, "Changelog summary", "Changelog summary", '["file:///work/alpha"]', 20_000, [
        (0, "user", "Summarize the changelog."),
        (2, "agent", "Two changes: a fix and a feature."),
    ], [(0, 2)], 3, (0, 15_000), parent=C1, depth=1)
    conversation(C3, "", "\u6d4b\u8bd5", '["file:///work/beta%20two"]', 30_000, [
        (0, "user", "\u8bf7\u628a\u6d4b\u8bd5\u8865\u4e0a\u3002"),
        (1, "agent", "Added the tests."),
    ], [(0, 1)], 2, (0, 29_000))
    conversation(C4, "", "No workspace", "", 40_000, [
        (0, "user", "A question without a workspace."),
        (1, "agent", "An answer."),
        (2, "agent", ""),
    ], [(0, 2)], 3, (0, 39_000))
    conversation(C5, "", "Elsewhere", '["file:///work/gamma"]', 45_000, [
        (0, "user", "Words from an excluded place."),
        (1, "agent", "An answer there."),
    ], [(0, 1)], 2, (0, 44_000))
    return out


if __name__ == "__main__":
    write(ROOT / "opencode" / "opencode.sql", "Synthetic opencode database.", opencode())
    write(ROOT / "antigravity" / "conversation_summaries.sql", "Synthetic Antigravity conversation index.",
          antigravity())
