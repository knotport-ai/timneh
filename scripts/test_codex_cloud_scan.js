const assert = require("node:assert/strict");
const { execFileSync } = require("node:child_process");
const { mkdtempSync, readFileSync, rmSync, statSync } = require("node:fs");
const os = require("node:os");
const path = require("node:path");
const test = require("node:test");

const scripts = path.resolve(__dirname, "../skill/scripts");
const syncSource = readFileSync(path.join(scripts, "sync-codex-cloud.js"), "utf8");
const scanSource = readFileSync(path.join(scripts, "scan-codex-cloud.js"), "utf8");
const uuid = (n) => `00000000-0000-4000-8000-${String(n).padStart(12, "0")}`;
const gateway = "https://node.example";
const nodeAddress = "owner@node.example";
const registrationSourceId = uuid(3);
const exportSourceId = uuid(4);
const importOptions = { expectedGateway: gateway, expectedSourceId: exportSourceId };
const scope = {
  gateway, nodeAddress, nodeId: uuid(1), environmentId: uuid(2),
  registrationSourceId, exportSourceId,
  timnehPath: "/sample/bin/timneh", enrollmentPath: "/sample/private/enrollment",
  stateHelperPath: path.join(scripts, "codex-cloud-scan-state.py"),
};
const page = {
  node_id: scope.nodeId, environment_id: scope.environmentId,
  registration_source_id: registrationSourceId, export_source_id: exportSourceId,
  not_before: 1800000000,
};
const success = (output) => ({ exit_code: 0, output: JSON.stringify(output) });

function fixture(t, provider) {
  const temp = mkdtempSync(path.join(os.tmpdir(), "timneh-scan-test-"));
  t.after(() => rmSync(temp, { force: true, recursive: true }));
  const options = { ...scope, statePath: path.join(temp, "checkpoint") };
  const run = (sync, toolOverrides) => {
    const scan = new Function("syncCodexCloud", scanSource + "\nreturn scanCodexCloud")(sync);
    return scan({
      ...toolOverrides,
      exec_command: async ({ cmd, tty }) => {
        if (tty && toolOverrides) return toolOverrides.exec_command();
        if (cmd.includes("'codex_cloud_registrations'")) {
          assert.ok(cmd.includes(gateway));
          assert.ok(cmd.includes(nodeAddress));
          assert.ok(cmd.includes(scope.environmentId));
          assert.ok(cmd.includes(registrationSourceId));
          assert.ok(cmd.includes(exportSourceId));
          return success(provider(cmd));
        }
        return { exit_code: 0, output: execFileSync("/bin/sh", ["-c", cmd], { encoding: "utf8" }) };
      },
    }, options);
  };
  return { run, options };
}

test("pages the scoped registration feed, checkpoints success and retries only failed IDs", async (t) => {
  const first = [10, 11, 12, 13, 14].map(uuid);
  const last = uuid(15);
  const cursor = uuid(20);
  const received = [];
  const { run, options } = fixture(t, (cmd) =>
    cmd.includes(cursor)
      ? { ...page, session_ids: [last], next_cursor: null }
      : { ...page, session_ids: first, next_cursor: cursor });
  const sync = async (_, args) => {
    assert.equal(args.expectedGateway, importOptions.expectedGateway);
    assert.equal(args.expectedSourceId, importOptions.expectedSourceId);
    assert.equal(args.notBefore, page.not_before);
    const unfinished = args.threadIds.filter((id) => !args.watches.get(id)?.[1]);
    received.push(unfinished);
    return args.threadIds.map((id) => {
      if (args.watches.get(id)?.[1]) return "unchanged confirmed chat";
      if (id === first[1] && received.length === 1) return "local import failed";
      args.receipts.set(id, [page.not_before, true]);
      return "append-only import confirmed";
    });
  };
  const start = await run(sync);
  assert.deepEqual([start.status, start.imported, start.retry, start.more], ["scanned", 4, 1, true]);
  assert.equal(statSync(options.statePath).mode & 0o777, 0o600);
  const end = await run(sync);
  assert.deepEqual([end.status, end.imported, end.retry, end.more], ["scanned", 1, 0, false]);
  const retry = await run(sync);
  assert.deepEqual([retry.status, retry.imported, retry.retry, retry.more], ["scanned", 1, 0, true]);
  assert.deepEqual(received, [first, [last], [first[1]]]);
});

test("refuses wrong node, sandbox, registration source, or export source before cloud read", async (t) => {
  for (const key of Object.keys(page)) {
    const { run } = fixture(t, () => ({ ...page, [key]: uuid(99), session_ids: [uuid(10)], next_cursor: null }));
    let reads = 0;
    assert.deepEqual(await run(async () => { reads++; }), { status: "scan stopped", stage: "registration" });
    assert.equal(reads, 0);
  }
});

test("checks creation time without retrieving an older chat's transcript", async () => {
  const sync = new Function(syncSource + "\nreturn syncCodexCloud")();
  const id = uuid(10);
  let metadataReads = 0;
  let transcriptReads = 0;
  const result = await sync({
    mcp__codex_app__read_thread: async (query) => {
      if (query.includeTurns === false) metadataReads++;
      else transcriptReads++;
      return {
        content: [{ text: JSON.stringify({
          schemaVersion: 1,
          thread: { id, hostId: "durable", kind: "codex", createdAt: page.not_before - 1 },
        }) }],
      };
    },
  }, {
    threadIds: [id], timnehPath: scope.timnehPath, enrollmentPath: scope.enrollmentPath,
    notBefore: page.not_before, ...importOptions,
  });
  assert.deepEqual(result, ["chat predates registration enrollment"]);
  assert.equal(metadataReads, 1);
  assert.equal(transcriptReads, 0);
});

test("refreshes later turns and replays same-second snapshots once settled", async (t) => {
  const id = uuid(10);
  const { run } = fixture(t, () => ({ ...page, session_ids: [id], next_cursor: null }));
  let updatedAt = page.not_before + 10;
  let now = (updatedAt + 10) * 1000;
  let status = "idle";
  let turnCount = 1;
  let metadataReads = 0;
  let fullReads = 0;
  let frame = "";
  const uploadedTurns = [];
  const sync = new Function("Date", syncSource + "\nreturn syncCodexCloud")({ now: () => now });
  const tools = {
    mcp__codex_app__read_thread: async (query) => {
      assert.equal(query.threadId, id);
      const response = {
        schemaVersion: 1,
        thread: { id, hostId: "durable", kind: "codex", status: { type: status },
          createdAt: page.not_before, updatedAt },
      };
      if (query.includeTurns === false) {
        metadataReads++;
      } else {
        fullReads++;
        response.page = { order: "newest_first", hasMore: turnCount > 10, nextCursor: null };
        response.turns = Array.from({ length: Math.min(turnCount, 10) }, (_, n) => ({
          id: "turn-" + n, items: [{ id: "item-" + n }], nextItemCursor: null,
        }));
      }
      return { content: [{ text: JSON.stringify(response) }] };
    },
    exec_command: async () => ({ output: "ready", session_id: 1 }),
    write_stdin: async ({ chars }) => {
      if (chars !== "\n") {
        frame += chars;
        return { output: "", session_id: 1 };
      }
      const snapshot = JSON.parse(frame);
      frame = "";
      if (snapshot.thread.status.type === "active") return { output: "", exit_code: 1 };
      uploadedTurns.push(snapshot.turns.length);
      return { output: "", exit_code: 0 };
    },
  };

  assert.equal((await run(sync, tools)).imported, 1);
  assert.equal((await run(sync, tools)).unchanged, 1);

  // This revision is reported while its update second is still current.
  updatedAt = now / 1000;
  turnCount = 2;
  assert.equal((await run(sync, tools)).imported, 1);

  // Another turn completes during the provider's same timestamp second.
  turnCount = 3;
  now += 10_000;
  assert.equal((await run(sync, tools)).imported, 1);
  assert.equal((await run(sync, tools)).unchanged, 1);

  // Active status invalidates an otherwise unchanged revision. A settled
  // reread with the same update timestamp is eligible for import again.
  status = "active";
  turnCount = 4;
  assert.equal((await run(sync, tools)).retry, 1);
  status = "idle";
  assert.equal((await run(sync, tools)).imported, 1);

  updatedAt++;
  turnCount = 11;
  const limited = await run(sync, tools);
  assert.equal(limited.retry, 1);
  assert.deepEqual(limited.results, ["could not read the selected cloud chat"]);

  assert.equal(metadataReads, 8);
  assert.equal(fullReads, 6);
  assert.deepEqual(uploadedTurns, [1, 2, 3, 4]);
});

test("assembles older turns and items and refuses cross-scope or unstable pages before importing", async () => {
  const sync = new Function(syncSource + "\nreturn syncCodexCloud")();
  const id = uuid(10);
  const thread = {
    id, hostId: "durable", kind: "codex", status: { type: "idle" },
    createdAt: 1600000000, updatedAt: 1600000010,
  };
  const turn = (turnId, ids, cursor = null) => ({
    id: turnId, items: ids.map((id) => ({ id })), nextItemCursor: cursor,
  });
  const tool = (response) => ({ content: [{ text: JSON.stringify(response) }] });
  const pageWith = (turns, nextCursor) => ({
    schemaVersion: 1, thread, turns,
    page: { order: "newest_first", hasMore: nextCursor !== null, nextCursor },
  });
  const options = { threadIds: [id], ...scope, ...importOptions };
  for (const fault of [null, "foreign", "wrong turn", "duplicate", "loop", "changed", "partial", "oversized"]) {
    let frame = "";
    let starts = 0;
    const result = await sync({
      mcp__codex_app__read_thread: async (query) => {
        assert.equal(query.threadId, id);
        assert.equal(query.hostId, "durable");
        assert.equal(query.includeOutputs, false);
        if (query.includeTurns === false) return tool({
          schemaVersion: 1,
          thread: fault === "changed" ? { ...thread, updatedAt: thread.updatedAt + 1 } : thread,
        });
        if (fault === "oversized") return { content: [{ text: "x".repeat(512 * 1024 + 1) }] };
        if (query.itemCursor === "items") return tool({
          threadId: fault === "foreign" ? uuid(90) : id,
          turnId: fault === "wrong turn" ? "old" : "new",
          items: [{ id: fault === "duplicate" ? "3" : "1" }, { id: "2" }],
          nextItemCursor: fault === "loop" ? "items" : null,
          ...(fault === "partial" ? { partial: true } : {}),
        });
        if (query.cursor === "turns") return tool(pageWith([turn("old", ["1"])], null));
        return tool(pageWith([turn("new", ["3"], "items")], "turns"));
      },
      exec_command: async () => { starts++; return { output: "ready", session_id: 1 }; },
      write_stdin: async ({ chars }) => {
        if (chars !== "\n") {
          frame += chars;
          return { output: "", session_id: 1 };
        }
        return { output: "", exit_code: 0 };
      },
    }, options);
    if (fault) {
      assert.deepEqual(result, [fault === "oversized"
        ? "history exceeds the bounded provider read" : "could not read the selected cloud chat"], fault);
      assert.equal(starts, 0, fault);
    } else {
      assert.deepEqual(result, ["append-only import confirmed"]);
      assert.equal(starts, 1);
      const assembled = JSON.parse(frame);
      assert.deepEqual(assembled.turns.map((turn) => turn.id), ["new", "old"]);
      assert.deepEqual(assembled.turns[0].items.map((item) => item.id), ["1", "2", "3"]);
      assert.equal(assembled.page.hasMore, false);
      assert.equal(assembled.page.nextCursor, null);
      assert.equal(assembled.turns[0].nextItemCursor, null);
    }
  }
});

test("keeps an immutable exclusion from being read in later sweeps", async (t) => {
  const id = uuid(10);
  const { run } = fixture(t, () => ({ ...page, session_ids: [id], next_cursor: null }));
  let checks = 0;
  const sync = async () => {
    checks++;
    return ["chat predates registration enrollment"];
  };
  assert.equal((await run(sync)).skipped, 1);
  assert.equal((await run(sync)).skipped, 0);
  assert.equal(checks, 1);
});
