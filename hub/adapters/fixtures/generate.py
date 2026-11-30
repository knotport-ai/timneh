#!/usr/bin/env python3
"""Writes the synthetic session files the tests read.

    python3 fixtures/generate.py

Everything here is invented: identifiers, paths, words. The files follow
the shapes of Codex rollouts and Claude Code session files, with one case
for each line type, copy, fork, side chat, compaction, subagent, compressed
file and half-written last line that the adapters handle. Python 3.14 or
later (for compression.zstd), standard library only.

`work/` holds the sessions' working folders with their repositories. Git
does not keep a path named `.git`, so each is written as `dot-git`; a test
copies `work/` beside the sessions, names each `dot-git` `.git`, and points
the sessions' `/work/` folders at the copy. `work/dot-git` is not a
repository: it ends the search for one at the copy, so a copy inside
another repository finds nothing above it.
"""

import json
import shutil
import sys
from pathlib import Path

try:
    from compression import zstd
except ImportError:
    sys.exit("generate.py needs Python 3.14 or later (for compression.zstd)")

ROOT = Path(__file__).resolve().parent


def write(path, lines, partial=None):
    path.parent.mkdir(parents=True, exist_ok=True)
    text = "".join(json.dumps(l, separators=(",", ":")) + "\n" for l in lines)
    if partial is not None:
        text += json.dumps(partial, separators=(",", ":"))[:40]
    path.write_text(text, encoding="utf-8")
    return text


# ---------------------------------------------------------------- Codex

def uid(n):
    return f"0000000{n}-0000-7000-8000-00000000000{n}"


A, B, G, F, C, L = (uid(i) for i in range(1, 7))


class Rollout:
    def __init__(self, start=0):
        self.lines = []
        self.n = start

    def add(self, type_, payload, minute=0, **extra):
        line = {"timestamp": f"2026-01-02T10:{minute:02d}:{self.n % 60:02d}.000Z", "ordinal": self.n,
                "type": type_, "payload": payload, **extra}
        self.lines.append(line)
        self.n += 1
        return line


def meta(id_, source, thread_source, cwd, originator, **extra):
    return {"session_id": id_, "id": id_, "timestamp": "2026-01-02T10:00:00.000Z", "cwd": cwd,
            "originator": originator, "cli_version": "0.0.0", "source": source,
            "thread_source": thread_source, "model_provider": "example",
            "base_instructions": {"text": "Invented base instructions that must never be emitted."},
            "history_mode": "paginated", **extra}


def item(thread, turn, it, t0=1767348000000):
    return {"type": "item_completed", "thread_id": thread, "turn_id": turn, "item": it,
            "started_at_ms": t0, "completed_at_ms": t0 + 1500}


def codex():
    base = ROOT / "codex"
    shutil.rmtree(base, ignore_errors=True)
    day = base / "sessions" / "2026" / "01" / "02"

    # A: a thread the person started in an editor, with every kind of item.
    a = Rollout()
    a.add("session_meta", meta(A, "vscode", "user", "/work/alpha", "codex_vscode", git={"branch": "main"}))
    a.add("turn_context", {"model": "example-model", "cwd": "/work/alpha"})
    a.add("event_msg", {"type": "task_started", "turn_id": "t1", "started_at": 1767348000})
    a.add("response_item", {"type": "message", "role": "developer",
                            "content": [{"type": "input_text", "text": "<environment_context>invented</environment_context>"}]})
    typed = ("# Context from my IDE setup:\n\n## Active file: src/lib.rs\n\n## Open tabs:\n- lib.rs: src/lib.rs\n\n"
             "## My request for Codex:\nPlease rename the parser module.")
    a.add("event_msg", item(A, "t1", {"type": "UserMessage", "id": "u1", "content": [
        {"type": "local_image", "path": "/tmp/invented.png"},
        {"type": "text", "text": typed, "text_elements": []}]}))
    a.add("event_msg", item(A, "t1", {"type": "Reasoning", "id": "r1", "summary_text": ["Invented reasoning."], "raw_content": []}))
    a.add("response_item", {"type": "custom_tool_call", "name": "shell", "input": "secret command"})
    a.add("event_msg", item(A, "t1", {"type": "CommandExecution", "id": "c1", "command": ["bash", "-lc", "invented secret"],
                                      "cwd": "file:///work/alpha", "source": "agent", "status": "completed",
                                      "aggregated_output": "invented output", "exit_code": 0,
                                      "duration": {"secs": 0, "nanos": 250000000}}))
    a.add("event_msg", item(A, "t1", {"type": "McpToolCall", "id": "m1", "server": "notes", "tool": "search",
                                      "arguments": {"q": "invented"}, "status": "failed",
                                      "error": {"message": "invented"}, "duration": {"secs": 2, "nanos": 0}}))
    a.add("event_msg", item(A, "t1", {"type": "FileChange", "id": "f1", "changes": {
        "/work/alpha/a.rs": {"type": "update", "unified_diff": "@@ invented diff", "move_path": None},
        "/work/alpha/b.rs": {"type": "add", "content": "invented"}}, "status": "completed"}))
    a.add("event_msg", item(A, "t1", {"type": "AgentMessage", "id": "a1", "content": [{"type": "Text", "text": "Looking at the parser."}], "phase": "commentary"}))
    a.add("event_msg", item(A, "t1", {"type": "AgentMessage", "id": "a2", "content": [{"type": "Text", "text": "Renamed the module."}], "phase": "final_answer"}))
    a.add("event_msg", {"type": "token_count", "info": None})
    a.add("compacted", {"message": "", "replacement_history": [{"type": "message", "role": "user", "content": []}]})
    a.add("event_msg", item(A, "t1", {"type": "ContextCompaction", "id": "cc1"}))
    a.add("event_msg", {"type": "task_complete", "turn_id": "t1"})
    reply = ('<send_user_message_question_reply>\n[{"answer":"Yes, keep the old name as an alias.",'
             '"question":"Keep an alias?","questionItemId":"q1"}]\n</send_user_message_question_reply>')
    a.add("event_msg", item(A, "t2", {"type": "UserMessage", "id": "u2", "content": [{"type": "text", "text": reply}]}))
    a.add("event_msg", item(A, "t2", {"type": "SubAgentActivity", "id": "s1", "kind": "started", "agent_thread_id": B, "agent_path": "/root/helper", "model": None, "reasoning_effort": None}))
    a.add("event_msg", item(A, "t2", {"type": "AgentMessage", "id": "a3", "content": [{"type": "Text", "text": "Added the alias."}], "phase": "final_answer"}))
    partial = {"timestamp": "2026-01-02T10:59:59.000Z", "ordinal": a.n, "type": "event_msg", "payload": {"type": "item_completed"}}
    write(day / f"rollout-2026-01-02T10-00-00-{A}.jsonl", a.lines, partial=partial)

    # B: a subagent whose first lines copy the parent's.
    b = Rollout()
    b.add("session_meta", meta(B, {"subagent": {"thread_spawn": {"parent_thread_id": A, "depth": 1, "agent_path": "/root/helper",
                                                                "agent_nickname": "Helper", "agent_role": "explorer"}}},
                               "subagent", "/work/alpha", "codex_vscode", subagent_history_start_ordinal=4,
                               agent_nickname="Helper", agent_role="explorer", agent_path="/root/helper"))
    b.add("session_meta", meta(A, "vscode", "user", "/work/alpha", "codex_vscode"))
    b.add("event_msg", item(A, "t1", {"type": "UserMessage", "id": "u1", "content": [{"type": "text", "text": typed}]}))
    b.add("event_msg", item(A, "t1", {"type": "AgentMessage", "id": "a2", "content": [{"type": "Text", "text": "Renamed the module."}]}))
    b.add("inter_agent_communication_metadata", {"trigger_turn": True})
    b.add("response_item", {"type": "agent_message", "id": "am1", "author": "/root", "recipient": "/root/helper",
                            "content": [{"type": "input_text", "text": "Find every caller of the parser."},
                                        {"type": "encrypted_content", "encrypted_content": "opaque"}]})
    b.add("event_msg", item(B, "tb1", {"type": "CommandExecution", "id": "c9", "command": ["rg", "invented"], "status": "completed", "exit_code": 1}))
    b.add("event_msg", item(B, "tb1", {"type": "AgentMessage", "id": "b1", "content": [{"type": "Text", "text": "Found three callers."}], "phase": "final_answer"}))
    write(day / f"rollout-2026-01-02T10-05-00-{B}.jsonl", b.lines)

    # G: an automatic reviewer, left out by default.
    g = Rollout()
    g.add("session_meta", meta(G, {"subagent": {"other": "guardian"}}, "guardian_review", "/work/alpha", "codex_vscode"))
    g.add("event_msg", item(G, "tg", {"type": "UserMessage", "id": "gu", "content": [
        {"type": "text", "text": "The following is the Codex agent history whose request action you are assessing."},
        {"type": "text", "text": ">>> TRANSCRIPT START\ninvented\n>>> TRANSCRIPT END\n"}]}))
    g.add("event_msg", item(G, "tg", {"type": "AgentMessage", "id": "ga", "content": [{"type": "Text", "text": "Approved."}]}))
    write(day / f"rollout-2026-01-02T10-06-00-{G}.jsonl", g.lines)

    # F: a fork that refers to A's history instead of copying it, held in a
    # container where the same repository is at another path. The session
    # records the repository's address itself.
    f = Rollout(start=12)
    f.add("session_meta", meta(F, "cli", "user", "/workspace/alpha", "codex-tui", forked_from_id=A,
                               history_base={"thread_id": A, "end_ordinal_exclusive": 12, "end_byte_offset": 4000},
                               git={"branch": "main", "repository_url": "https://git.example.com/Team/Alpha.git"}))
    f.add("event_msg", item(F, "tf", {"type": "UserMessage", "id": "fu", "content": [{"type": "text", "text": "Try a different name instead."}]}))
    f.add("event_msg", item(F, "tf", {"type": "AgentMessage", "id": "fa", "content": [{"type": "Text", "text": "Used another name."}]}))
    write(day / f"rollout-2026-01-02T11-00-00-{F}.jsonl", f.lines)

    # C: an archived thread from the command line, compressed.
    c = Rollout()
    c.add("session_meta", meta(C, "exec", "user", "/work/gamma", "codex_exec"))
    c.add("event_msg", item(C, "tc", {"type": "UserMessage", "id": "cu", "content": [
        {"type": "text", "text": "Summarize this log.\n\n<stdin>\ninvented piped text\n</stdin>"}]}))
    c.add("event_msg", item(C, "tc", {"type": "AgentMessage", "id": "ca", "content": [{"type": "Text", "text": "The log shows two restarts."}]}))
    text = "".join(json.dumps(l, separators=(",", ":")) + "\n" for l in c.lines)
    arch = base / "archived_sessions"
    arch.mkdir(parents=True, exist_ok=True)
    (arch / f"rollout-2026-01-01T09-00-00-{C}.jsonl.zst").write_bytes(zstd.compress(text.encode(), level=3))

    # L: an older rollout without ordinals.
    legacy = [
        {"timestamp": "2025-12-01T09:00:00.000Z", "type": "session_meta",
         "payload": {"id": L, "timestamp": "2025-12-01T09:00:00.000Z", "cwd": "/work/delta", "originator": "codex_cli_rs",
                     "cli_version": "0.0.0", "source": "cli"}},
        {"timestamp": "2025-12-01T09:00:01.000Z", "type": "event_msg", "payload": {"type": "user_message", "message": "List the open tasks."}},
        {"timestamp": "2025-12-01T09:00:02.000Z", "type": "event_msg", "payload": {"type": "agent_reasoning", "text": "Invented."}},
        {"timestamp": "2025-12-01T09:00:03.000Z", "type": "event_msg", "payload": {"type": "agent_message", "message": "There are two."}},
    ]
    write(base / "sessions" / "2025" / "12" / "01" / f"rollout-2025-12-01T09-00-00-{L}.jsonl", legacy)

    write(base / "session_index.jsonl", [
        {"id": A, "thread_name": "Parser rename", "updated_at": "2026-01-02T10:10:00Z"},
        {"id": C, "thread_name": "Log summary", "updated_at": "2026-01-01T09:10:00Z"},
        {"id": A, "thread_name": "Parser rename and alias", "updated_at": "2026-01-02T10:20:00Z"},
    ])


# ----------------------------------------------------------- Claude Code

S1 = "aaaaaaaa-0000-4000-8000-000000000001"
S2 = "aaaaaaaa-0000-4000-8000-000000000002"
S3 = "aaaaaaaa-0000-4000-8000-000000000003"
S4 = "aaaaaaaa-0000-4000-8000-000000000004"
S5 = "aaaaaaaa-0000-4000-8000-000000000005"


class Session:
    def __init__(self, session, cwd="/work/beta", agent=None):
        self.session, self.cwd, self.agent = session, cwd, agent
        self.lines, self.last, self.n = [], None, 0

    def conv(self, type_, uuid, parent="last", **fields):
        line = {"type": type_, "uuid": uuid, "parentUuid": self.last if parent == "last" else parent,
                "sessionId": self.session, "timestamp": f"2026-01-03T08:{self.n // 60:02d}:{self.n % 60:02d}.000Z",
                "isSidechain": self.agent is not None, "cwd": self.cwd, "gitBranch": "main", "version": "0.0.0",
                "entrypoint": "cli", "userType": "external", **fields}
        if self.agent:
            line["agentId"] = self.agent
        self.lines.append(line)
        self.last = uuid
        self.n += 1
        return line

    def plain(self, type_, **fields):
        self.lines.append({"type": type_, "sessionId": self.session, **fields})

    def user(self, uuid, content, **f):
        return self.conv("user", uuid, message={"role": "user", "content": content}, **f)

    def assistant(self, uuid, block, **f):
        return self.conv("assistant", uuid, message={"id": "msg_" + uuid, "role": "assistant", "model": "example",
                                                     "content": [block], "stop_reason": None}, **f)


def claude():
    base = ROOT / "claude" / "projects"
    shutil.rmtree(ROOT / "claude", ignore_errors=True)
    proj = base / "-work-beta"

    s = Session(S1)
    s.plain("queue-operation", operation="enqueue", timestamp="2026-01-03T08:00:00.000Z", content="Add a health check endpoint.")
    s.user("k01", [{"type": "text", "text": "<ide_selection>invented selection</ide_selection>"},
                   {"type": "text", "text": "Add a health check endpoint."}], origin={"kind": "human"}, promptId="p1")
    s.conv("attachment", "k02", attachment={"type": "invented_reminder", "content": "Invented harness text."})
    s.assistant("k03", {"type": "thinking", "thinking": "Invented thinking.", "signature": "opaque"})
    s.assistant("k04", {"type": "text", "text": "I will add the endpoint."})
    s.assistant("k05", {"type": "tool_use", "id": "toolu_1", "name": "Read", "input": {"file_path": "/work/beta/app.py"}, "caller": {}})
    s.user("k06", [{"type": "tool_result", "tool_use_id": "toolu_1", "content": "invented file contents"}],
           toolUseResult={"file": "invented"}, sourceToolAssistantUUID="k05")
    s.assistant("k07", {"type": "tool_use", "id": "toolu_2", "name": "Bash", "input": {"command": "invented secret"}, "caller": {}})
    s.user("k08", [{"type": "tool_result", "tool_use_id": "toolu_2", "content": "invented error", "is_error": True}],
           sourceToolAssistantUUID="k07")
    s.assistant("k09", {"type": "tool_use", "id": "toolu_3", "name": "Agent", "input": {"prompt": "invented"}, "caller": {}})
    s.plain("ai-title", aiTitle="Health check endpoint")
    s.user("k10", [{"type": "tool_result", "tool_use_id": "toolu_3", "content": [{"type": "text", "text": "invented report"}]}],
           sourceToolAssistantUUID="k09")
    s.plain("custom-title", customTitle="Health endpoint work")
    s.plain("custom-title", customTitle="Health endpoint work")
    s.plain("ai-title", aiTitle="A lower-ranked generated title")
    s.conv("system", "k11", parent=None, subtype="compact_boundary", logicalParentUuid="k10",
           compactMetadata={"trigger": "auto", "preTokens": 1000})
    s.user("k12", "Invented summary of the earlier conversation.", isCompactSummary=True)
    s.user("k13", "Invented harness note.", isMeta=True)
    s.user("k14", "<task-notification>invented output</task-notification>", origin={"kind": "task-notification"})
    s.user("k15", "x", isMeta=True, origin={"kind": "peer", "from": "session-x", "name": "reviewer",
                                             "body": "The endpoint needs a test.", "msg_id": "m1"})
    s.user("k16", "<local-command-stdout>invented</local-command-stdout>")
    s.assistant("k17", {"type": "text", "text": "Added a test as asked."}, isApiErrorMessage=False)
    s.assistant("k18", {"type": "text", "text": "API Error: invented"}, isApiErrorMessage=True)
    s.assistant("k19", {"type": "tool_use", "id": "toolu_4", "name": "Edit", "input": {}, "caller": {}})
    s.plain("last-prompt", lastPrompt="invented", leafUuid="k19")
    s.plain("pr-link", prNumber=1, prUrl="https://example.invalid/pr/1", prRepository="example/repo", timestamp="2026-01-03T08:30:00.000Z")
    s.plain("file-history-snapshot", snapshot={"invented": True})
    s.plain("api-request", body="invented")
    # Out of time order: an earlier time on a later line.
    s.lines[-6]["timestamp"] = "2026-01-03T07:00:00.000Z"
    partial = {"type": "user", "uuid": "k20", "parentUuid": "k19", "sessionId": S1, "message": {"content": "half"}}
    write(proj / f"{S1}.jsonl", s.lines, partial=partial)

    sub = Session(S1, agent="a1")
    sub.user("sa1", "Check the endpoint returns 200.")
    sub.assistant("sa2", {"type": "tool_use", "id": "toolu_s1", "name": "Bash", "input": {"command": "invented"}, "caller": {}})
    sub.user("sa3", [{"type": "tool_result", "tool_use_id": "toolu_s1", "content": "invented"}], sourceToolAssistantUUID="sa2")
    sub.assistant("sa4", {"type": "text", "text": "It returns 200."})
    subdir = proj / S1 / "subagents"
    write(subdir / "agent-a1.jsonl", sub.lines)
    (subdir / "agent-a1.meta.json").write_text(json.dumps({"agentType": "general", "description": "Endpoint check",
                                                           "spawnDepth": 1, "toolUseId": "toolu_3"}))

    wf = []
    for agent in ("w1", "w2"):
        wf.append({"type": "started", "agentId": agent, "key": agent, "label": f"Workflow step {agent}", "phase": "check"})
    w1, w2 = Session(S1, agent="w1"), Session(S1, agent="w2")
    w1.user("w1a", "Look at the routes.")
    w2.user("w2a", "Look at the tests.")
    w1.assistant("w1b", {"type": "text", "text": "Routes look fine."})
    w2.assistant("w2b", {"type": "text", "text": "Tests look fine."})
    wf += [w1.lines[0], w2.lines[0], w1.lines[1], w2.lines[1]]
    wf.append({"type": "result", "agentId": "w1", "key": "w1", "result": {"invented": True}})
    write(subdir / "workflows" / "wf_1" / "agent-w.jsonl", wf)

    # S2 continues S1 in a worktree of the same repository: its first lines
    # are copies with S1's session id.
    s2 = Session(S2, cwd="/work/beta-wt")
    s2.lines = [dict(l) for l in s.lines if l.get("uuid") in ("k01", "k02", "k03", "k04")]
    s2.last = "k04"
    s2.n = 40
    s2.user("m01", "Now add a readiness check too.", origin={"kind": "human"})
    s2.assistant("m02", {"type": "text", "text": "Added the readiness check."})
    s2.plain("custom-title", customTitle="Readiness check")
    write(proj / f"{S2}.jsonl", s2.lines)

    # S4 and S5 are side chats opened from S1: each file replays S1's lines
    # with S1's session id, and its own session holds only titles and
    # harness lines. S4 has no own line with a time; S5 has one and was
    # renamed later. They are kept apart, in `claude-side`, for the tests
    # that lay them beside these files.
    shutil.rmtree(ROOT / "claude-side", ignore_errors=True)
    side_proj = ROOT / "claude-side" / "projects" / "-work-beta"
    for side, renamed in ((S4, False), (S5, True)):
        sc = Session(side)
        sc.lines = [dict(l) for l in s.lines if l.get("uuid") in ("k01", "k02", "k03", "k04", "k05", "k06")]
        sc.lines.append({"type": "file-history-snapshot", "messageId": "k06", "snapshot": {"invented": True}})
        sc.plain("custom-title", customTitle="Side chat")
        sc.plain("agent-name", agentName="Side chat")
        sc.plain("mode", mode="normal")
        if renamed:
            sc.last, sc.n = "k06", 600
            sc.user("q01", "<task-notification>invented output</task-notification>",
                    origin={"kind": "task-notification"}, promptSource="system")
            sc.plain("custom-title", customTitle="Side notes")
        write(side_proj / f"{side}.jsonl", sc.lines)

    # S3 was started by another agent.
    s3 = Session(S3, cwd="/work/epsilon")
    s3.user("n01", "x", isMeta=True, origin={"kind": "peer", "from": "session-y", "name": "planner", "body": "Please draft the release notes."})
    s3.assistant("n02", {"type": "text", "text": "Drafted the release notes."})
    write(base / "-work-epsilon" / f"{S3}.jsonl", s3.lines)


# ------------------------------------------------------ working folders

def work():
    base = ROOT / "work"
    shutil.rmtree(base, ignore_errors=True)
    base.mkdir(parents=True)
    (base / "dot-git").write_text("not a repository\n")

    def config(folder, remotes):
        text = "[core]\n\trepositoryformatversion = 0\n\tfilemode = true\n\tbare = false\n"
        for name, url in remotes:
            text += f'[remote "{name}"]\n\turl = {url}\n\tfetch = +refs/heads/*:refs/remotes/{name}/*\n'
        text += '[branch "main"]\n\tremote = origin\n\tmerge = refs/heads/main\n'
        path = base / folder / "dot-git" / "config"
        path.parent.mkdir(parents=True)
        path.write_text(text)

    # Codex A, B and F: one repository, in the short form here and as a
    # URL in F's own record.
    config("alpha", [("upstream", "https://git.example.org/upstream/alpha.git"),
                     ("origin", "git@git.example.com:Team/Alpha.git")])
    # Codex L: two remotes and none named origin, so no project.
    config("delta", [("one", "https://git.example.com/one/delta"), ("two", "https://git.example.com/two/delta")])
    # Claude Code S1, and S2 in a worktree of the same repository.
    config("beta", [("origin", "https://git.example.com/team/beta.git")])
    wt = base / "beta" / "dot-git" / "worktrees" / "beta-wt"
    wt.mkdir(parents=True)
    (wt / "commondir").write_text("../..\n")
    (wt / "gitdir").write_text("../../../../beta-wt/.git\n")
    (base / "beta-wt").mkdir()
    (base / "beta-wt" / "dot-git").write_text("gitdir: ../beta/.git/worktrees/beta-wt\n")
    # Codex C and Claude Code S3: folders without a repository.
    for folder in ("gamma", "epsilon"):
        (base / folder).mkdir()
        (base / folder / "notes.txt").write_text("An invented working folder without a repository.\n")


if __name__ == "__main__":
    codex()
    claude()
    work()
    print("wrote", ROOT / "codex", ROOT / "claude", ROOT / "claude-side", "and", ROOT / "work")
