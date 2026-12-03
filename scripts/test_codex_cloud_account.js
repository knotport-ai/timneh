const assert = require("node:assert/strict");
const { execFileSync } = require("node:child_process");
const { mkdtempSync, readFileSync, rmSync, statSync } = require("node:fs");
const os = require("node:os");
const path = require("node:path");
const test = require("node:test");

const scripts = path.resolve(__dirname, "../skill/scripts");
const accountSource = readFileSync(path.join(scripts, "scan-codex-cloud-account.js"), "utf8");
const syncSource = readFileSync(path.join(scripts, "sync-codex-cloud.js"), "utf8");
const uuid = (n) => `00000000-0000-4000-8000-${String(n).padStart(12, "0")}`;
const cutoff = 1700000000;
const canaries = [{ id: uuid(1), createdAt: cutoff - 7 }, { id: uuid(2), createdAt: cutoff - 8 }];
const accountBinding = "approved-desktop-continuity";
const result = (value) => ({ content: [{ text: JSON.stringify(value) }] });
const row = (id, updatedAt, hostId = "durable", kind = "codex") => ({ id, updatedAt, hostId, kind });

function fixture(t) {
  const directory = mkdtempSync(path.join(os.tmpdir(), "timneh-account-scan-test-"));
  t.after(() => rmSync(directory, { force: true, recursive: true }));
  const { scanCodexCloudAccount, createCodexCloudAccountGuard } = new Function(
    syncSource + "\n" + accountSource + "\nreturn { scanCodexCloudAccount, createCodexCloudAccountGuard };",
  )();
  const options = {
    timnehPath: "/usr/bin/true", enrollmentPath: "/sample/private/enrollment",
    gateway: "https://node.example", exportSourceId: uuid(3), notBefore: cutoff, accountBinding,
    statePath: path.join(directory, "account.sqlite"),
    stateHelperPath: path.join(scripts, "codex-cloud-scan-state.py"),
    verifyAccount: createCodexCloudAccountGuard(accountBinding, canaries),
  };
  return { scanCodexCloudAccount, options };
}

test("enumerates active and archived durable chats and gates transcript reads on creation time", async (t) => {
  const { scanCodexCloudAccount, options } = fixture(t);
  const recent = uuid(4);
  const even = uuid(5);
  const older = uuid(6);
  const archived = uuid(7);
  const nextActive = uuid(8);
  let updatedAt = cutoff + 11;
  let frame = "";
  let receiverCommand;
  let prompt = "Initial prompt";
  let appended = 0;
  const discovery = [];
  const reads = [];
  const imported = [];
  const tools = {
    mcp__codex_app__list_threads: async (query) => {
      assert.deepEqual([query.mode, query.source, query.hostId], ["history", "codex", "durable"]);
      discovery.push([query.archived, query.cursor]);
      if (query.archived) return result({ threads: [row(archived, cutoff + 1)], nextCursor: null });
      if (query.cursor) return result({ threads: [row(nextActive, cutoff + 2)], nextCursor: null });
      return result({ threads: [
        row(recent, updatedAt), row(even, cutoff + 5), row(older, cutoff + 4),
        row(canaries[0].id, cutoff + 20), row(uuid(9), cutoff + 10, "local"),
        row(uuid(10), cutoff + 10, "durable", "chatgpt"), row(uuid(11), cutoff - 1),
      ], nextCursor: "next-active" });
    },
    mcp__codex_app__read_thread: async ({ threadId, hostId, includeTurns }) => {
      assert.equal(hostId, "durable");
      const ref = canaries.find(({ id }) => id === threadId);
      if (ref) assert.equal(includeTurns, false);
      else reads.push([threadId, includeTurns !== false]);
      const createdAt = ref?.createdAt ?? (threadId === older ? cutoff - 5 :
        threadId === even ? cutoff : cutoff + 1);
      return result({
        schemaVersion: 1,
        thread: { id: threadId, hostId: "durable", kind: "codex", createdAt,
          updatedAt: threadId === recent ? updatedAt : cutoff + (threadId === nextActive ? 2 : 1),
          status: { type: "idle" } },
        ...(includeTurns === false ? {} : {
          page: { hasMore: false, nextCursor: null, order: "newest_first" },
          turns: [
            ...Array.from({ length: threadId === recent ? appended : 0 }, (_, index) => ({
              id: `appended-${appended - index}`,
              items: [{ id: "reply", type: "agentMessage", phase: "final_answer", text: "Result" }],
            })),
            { id: "turn", items: [{ id: "item", type: "userMessage",
              content: [{ type: "text", text: prompt }] }], nextItemCursor: null },
          ],
        }),
      });
    },
    exec_command: async ({ cmd, tty }) => {
      if (!tty) return { exit_code: 0, output: execFileSync("/bin/sh", ["-c", cmd], { encoding: "utf8" }) };
      assert.ok(cmd.includes(options.exportSourceId));
      assert.ok(cmd.includes(options.gateway));
      receiverCommand = cmd;
      return { output: "ready", session_id: 1 };
    },
    write_stdin: async ({ chars }) => {
      assert.ok(receiverCommand);
      if (chars !== "\n") {
        frame += chars;
        return { output: "", session_id: 1 };
      }
      imported.push(JSON.parse(frame).thread.id);
      const output = execFileSync("python3", ["-I", "-c", [
        "import os, pty, subprocess, sys",
        "master, slave = pty.openpty()",
        "with subprocess.Popen(['/bin/sh', '-c', sys.argv[1]], stdin=slave, stdout=slave) as receiver:",
        "    with open(master, 'rb', closefd=False) as lines:",
        "        assert lines.readline().strip() == b'ready'",
        "        os.write(master, sys.stdin.buffer.read() + b'\\n')",
        "        sys.stdout.buffer.write(lines.readline())",
        "    assert receiver.wait(timeout=3) == 0",
        "os.close(slave)",
        "os.close(master)",
      ].join("\n"), receiverCommand], { input: frame, encoding: "utf8", timeout: 5000 });
      frame = "";
      receiverCommand = undefined;
      return { output, exit_code: 0 };
    },
  };

  const first = await scanCodexCloudAccount(tools, options);
  assert.deepEqual(first, { status: "scanned", imported: 2, unchanged: 0, skipped: 2, retry: 0, bounded: 0, edited: 0, discoveryRetry: 0, more: true });
  assert.deepEqual(imported, [archived, recent]);
  assert.equal(statSync(options.statePath).mode & 0o777, 0o600);
  assert.deepEqual(reads.filter(([id]) => id === even || id === older), [[older, false], [even, false]]);

  updatedAt += 10;
  appended++;
  const second = await scanCodexCloudAccount(tools, options);
  assert.equal(second.imported, 2);
  assert.equal(second.edited, 0);
  assert.deepEqual(imported, [archived, recent, nextActive, recent]);
  assert.deepEqual(discovery, [[false, undefined], [true, undefined],
    [false, undefined], [false, "next-active"], [true, undefined]]);
  updatedAt += 10;
  prompt = "Edited prompt";
  appended++;
  const third = await scanCodexCloudAccount(tools, options);
  assert.equal(third.imported, 1);
  assert.equal(third.edited, 1);
  assert.equal((await scanCodexCloudAccount(tools, { ...options, notBefore: cutoff + 1 })).stage, "checkpoint");
});

test("a changed canary stops before the durable history scan", async (t) => {
  const { scanCodexCloudAccount, options } = fixture(t);
  let listed = false;
  const tools = {
    mcp__codex_app__list_threads: async () => { listed = true; },
    mcp__codex_app__read_thread: async ({ threadId }) => result({
      schemaVersion: 1, thread: {
        id: threadId, hostId: "durable", kind: "codex",
        createdAt: canaries.find(({ id }) => id === threadId).createdAt + 1,
      },
    }),
  };
  assert.deepEqual(await scanCodexCloudAccount(tools, options), { status: "scan stopped", stage: "account" });
  assert.equal(listed, false);
});

test("selects never-attempted chats ahead of five eligible failures", (t) => {
  const { options } = fixture(t);
  const checkpoint = (action, ...args) => JSON.parse(execFileSync("python3",
    ["-I", options.stateHelperPath, options.statePath, "synthetic", action, ...args],
    { encoding: "utf8" }));
  const failed = [4, 5, 6, 7, 8].map(uuid);
  checkpoint("account-read");
  const first = checkpoint("account-discover", "0", "null", "null",
    JSON.stringify(failed.map((id) => [id, cutoff + 5])));
  assert.deepEqual(first.watches.map(([id]) => id), failed);
  checkpoint("account-commit", "1", "[]", "[]", JSON.stringify(failed));
  execFileSync("python3", ["-I", "-c", [
    "import sqlite3, sys",
    "with sqlite3.connect(sys.argv[1]) as db: db.execute('update account_chats set next_try = 1')",
  ].join("\n"), options.statePath]);
  const incoming = uuid(9);
  const next = checkpoint("account-discover", "2", "null", "null",
    JSON.stringify([[incoming, cutoff + 10]]));
  assert.equal(next.watches[0][0], incoming);
  assert.equal(next.more, true);
});

test("adds a fingerprint baseline to a settled legacy checkpoint", (t) => {
  const { options } = fixture(t);
  const id = uuid(4);
  execFileSync("python3", ["-I", "-c", [
    "import os, sqlite3, sys",
    "os.umask(0o077)",
    "with sqlite3.connect(sys.argv[1]) as db:",
    "    db.execute('create table account_scan (binding text, active text, archived text, revision integer)')",
    "    db.execute(\"insert into account_scan values ('synthetic', null, null, 6)\")",
    "    db.execute('create table account_chats (id text primary key, listed_at integer, imported_at integer, settled integer not null, excluded integer not null, next_try integer not null)')",
    "    db.execute('insert into account_chats values (?, 35, 35, 1, 0, 0)', (sys.argv[2],))",
  ].join("\n"), options.statePath, id]);
  const state = JSON.parse(execFileSync("python3",
    ["-I", options.stateHelperPath, options.statePath, "synthetic", "account-discover", "6", "null", "null", "[]"],
    { encoding: "utf8" }));
  assert.deepEqual(state.watches, [[id, [35, true, null, null]]]);
});

test("resumes a transient lane interruption and resets only an explicitly expired cursor", async (t) => {
  const { scanCodexCloudAccount, options } = fixture(t);
  const older = uuid(41);
  let sweep = 0;
  const requests = [];
  const metadata = [];
  const tools = {
    mcp__codex_app__list_threads: async ({ archived, cursor }) => {
      requests.push([sweep, archived, cursor]);
      if (cursor === undefined) return result({
        threads: [], nextCursor: archived ? "archived-backlog" : "active-backlog",
      });
      if (sweep === 2) return archived
        ? { isError: true, structuredContent: { code: "expired_cursor" } }
        : { isError: true, content: [{ text: "Authentication failed while validating cursor" }] };
      assert.equal(archived, false);
      return result({ threads: [row(older, cutoff + 5)], nextCursor: null });
    },
    mcp__codex_app__read_thread: async ({ threadId, includeTurns }) => {
      const canary = canaries.find(({ id }) => id === threadId);
      assert.equal(includeTurns, false);
      if (!canary) metadata.push(threadId);
      return result({
        schemaVersion: 1,
        thread: { id: threadId, hostId: "durable", kind: "codex", createdAt: canary?.createdAt ?? cutoff },
      });
    },
    exec_command: async ({ cmd, tty }) => {
      assert.equal(tty, undefined);
      return { exit_code: 0, output: execFileSync("/bin/sh", ["-c", cmd], { encoding: "utf8" }) };
    },
  };
  sweep = 1;
  assert.equal((await scanCodexCloudAccount(tools, options)).more, true);
  sweep = 2;
  const interrupted = await scanCodexCloudAccount(tools, options);
  assert.equal(interrupted.discoveryRetry, 1);
  assert.equal(interrupted.more, true);
  sweep = 3;
  const resumed = await scanCodexCloudAccount(tools, options);
  assert.equal(resumed.discoveryRetry, 0);
  assert.equal(resumed.skipped, 1);
  assert.deepEqual(metadata, [older]);
  assert.deepEqual(requests.filter(([run]) => run === 3), [
    [3, false, undefined], [3, false, "active-backlog"], [3, true, undefined],
  ]);
});
