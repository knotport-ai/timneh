// Runs in the Codex programmatic tools runtime with an explicit owner selection.
async function syncCodexCloud(tools, {
  threadIds, enrollmentPath, timnehPath, expectedGateway, expectedSourceId, notBefore,
  watches, receipts, fingerprintHelperPath,
}) {
  const limit = 512 * 1024;
  const chunkSize = 16 * 1024;
  const deadline = Date.now() + 90000;
  const maxReads = 48;
  const maxPages = 32;
  const historyLimit = "history exceeds the bounded provider read";
  let reads = 0;
  const selectionValid = Array.isArray(threadIds)
    && threadIds.length >= 1 && threadIds.length <= 5
    && threadIds.every((id) => typeof id === "string" && /^[a-zA-Z0-9_-]{1,192}$/.test(id))
    && new Set(threadIds).size === threadIds.length;
  const absolutePath = (path) => typeof path === "string" && path.startsWith("/")
    && !/[\x00-\x1f\x7f]/.test(path);
  if (!selectionValid || !absolutePath(enrollmentPath) || !absolutePath(timnehPath)) {
    throw new Error("Supply one to five distinct selected thread IDs and absolute local paths.");
  }

  // A tool PTY accepts input while its process is running. Switch it to raw,
  // no-echo mode before sending data, then pass the frame to a real stdin pipe.
  const receiver = [
    "import json, runpy, signal, subprocess, sys, tty",
    "signal.alarm(90)",
    "tty.setraw(sys.stdin.fileno())",
    "print('ready', flush=True)",
    `frame = sys.stdin.buffer.readline(${limit + 2})`,
    "signal.alarm(0)",
    `if not frame.endswith(b'\\n') or len(frame) > ${limit + 1}: sys.exit(2)`,
    "helper, previous = sys.argv[1:3]",
    "try:",
    "    if helper:",
    "        fingerprint = runpy.run_path(helper)['visible_fingerprint']",
    "        receipt = fingerprint(json.loads(frame), int(previous))",
    "    result = subprocess.run(sys.argv[3:], input=frame[:-1],",
    "                            stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL,",
    "                            timeout=60, check=False)",
    "except (OSError, subprocess.TimeoutExpired, ValueError, TypeError, KeyError):",
    "    sys.exit(3)",
    "if result.returncode != 0: sys.exit(1)",
    "if helper: print(json.dumps(receipt), flush=True)",
  ].join("\n");
  const quote = (part) => "'" + part.replace(/'/g, "'\"'\"'") + "'";
  if ((expectedGateway !== undefined || expectedSourceId !== undefined)
      && (typeof expectedGateway !== "string" || typeof expectedSourceId !== "string")) {
    throw new Error("Provide both expected destination values.");
  }
  if (notBefore !== undefined && (!Number.isSafeInteger(notBefore) || notBefore <= 0)) {
    throw new Error("The registration must specify a valid chat creation cutoff.");
  }
  const sameThread = (response, id) => response.schemaVersion === 1
    && response.thread?.id === id && response.thread?.hostId === "durable" && response.thread?.kind === "codex";
  const read = async (threadId, options, itemPage = false) => {
    if (reads >= maxReads || Date.now() >= deadline) throw new Error(historyLimit);
    reads++;
    let timer;
    let result;
    try {
      result = await Promise.race([
        tools.mcp__codex_app__read_thread({ hostId: "durable", threadId, ...options }),
        new Promise((_, reject) => {
          timer = setTimeout(() => reject(new Error(historyLimit)), Math.max(0, deadline - Date.now()));
        }),
      ]);
    } finally {
      clearTimeout(timer);
    }
    if (Date.now() >= deadline) throw new Error(historyLimit);
    if (result.isError) throw new Error("read");
    const raw = result.content?.[0]?.text;
    if (typeof raw !== "string" || raw.length > limit) throw new Error(historyLimit);
    const response = JSON.parse(raw);
    if (itemPage ? response.threadId !== threadId : !sameThread(response, threadId)) {
      throw new Error("source");
    }
    return { response, size: raw.length };
  };
  const revision = (thread) => Number.isSafeInteger(thread.updatedAt)
    && thread.updatedAt >= thread.createdAt ? thread.updatedAt : null;
  // The provider reports whole seconds without a revision ID. An idle read
  // near that second is provisional and will be replayed on a later sweep.
  const quiet = (thread, readAt) => thread.status?.type === "idle"
    && revision(thread) !== null && readAt - 5000 >= thread.updatedAt * 1000;
  const sameRevision = (left, right) => left.createdAt === right.createdAt
    && revision(left) !== null && revision(left) === revision(right)
    && left.status?.type === right.status?.type;
  const usableCursor = (cursor) => typeof cursor === "string" && cursor.length > 0 && cursor.length <= 4096;
  const uncut = (object) => object && typeof object === "object"
    && ["partial", "truncated", "textTruncated", "hasMoreItems"]
    .every((flag) => !(flag in object) || object[flag] === false);
  const terminalUnsuccessful = new Set(["failed", "interrupted", "cancelled", "canceled"]);
  const history = async (id) => {
    const turnOptions = { turnLimit: 10, itemLimit: 100, maxOutputCharsPerItem: 20000,
      includeOutputs: false };
    const beganAt = Date.now();
    const { response: initial, size } = await read(id, turnOptions);
    let bytes = size;
    let pages = 1;
    const pageRead = async (options, itemPage) => {
      if (pages >= maxPages) throw new Error(historyLimit);
      pages++;
      const result = await read(id, options, itemPage);
      bytes += result.size;
      if (bytes > limit) throw new Error(historyLimit);
      if (result.response.thread && !sameRevision(initial.thread, result.response.thread)) {
        throw new Error("source changed during paging");
      }
      return result.response;
    };
    const turns = [];
    const turnIds = new Set();
    const turnCursors = new Set();
    const itemCursors = new Set();
    let itemCount = 0;
    let page = initial;
    for (;;) {
      if (!uncut(page) || !uncut(page.thread) || !uncut(page.page)
          || page.page.order !== "newest_first" || !Array.isArray(page.turns)
          || page.turns.length < 1 || page.turns.length > turnOptions.turnLimit) throw new Error("turn page");
      for (const turn of page.turns) {
        if (!uncut(turn) || typeof turn.id !== "string" || turnIds.has(turn.id)
            || !Array.isArray(turn.items) || (turn.items.length === 0 && !terminalUnsuccessful.has(turn.status))
            || turn.items.length > turnOptions.itemLimit) throw new Error("turn");
        turnIds.add(turn.id);
        const items = [...turn.items];
        let itemCursor = turn.nextItemCursor;
        while (itemCursor != null) {
          if (!usableCursor(itemCursor) || itemCursors.has(itemCursor)) throw new Error("item cursor");
          itemCursors.add(itemCursor);
          const older = await pageRead({ itemCursor, itemLimit: turnOptions.itemLimit,
            maxOutputCharsPerItem: turnOptions.maxOutputCharsPerItem, includeOutputs: false }, true);
          if (!uncut(older) || older.turnId !== turn.id
              || (older.hasMore !== undefined && older.hasMore !== (older.nextItemCursor != null))
              || !Array.isArray(older.items) || older.items.length < 1
              || older.items.length > turnOptions.itemLimit || !Object.hasOwn(older, "nextItemCursor")) {
            throw new Error("item page");
          }
          items.unshift(...older.items);
          itemCursor = older.nextItemCursor;
        }
        const itemIds = new Set();
        for (const item of items) {
          if (typeof item?.id !== "string" || itemIds.has(item.id)) throw new Error("item");
          itemIds.add(item.id);
        }
        itemCount += items.length;
        if (itemCount > 3200) throw new Error(historyLimit);
        turns.push({ ...turn, items, nextItemCursor: null });
      }
      const cursor = page.page.nextCursor;
      if (page.page.hasMore === false && cursor == null) break;
      if (page.page.hasMore !== true || !usableCursor(cursor) || turnCursors.has(cursor)) {
        throw new Error("turn cursor");
      }
      turnCursors.add(cursor);
      page = await pageRead({ ...turnOptions, cursor }, false);
    }
    if (pages > 1) {
      const end = await pageRead({ includeTurns: false, includeOutputs: false }, false);
      if (!quiet(initial.thread, beganAt) || !quiet(end.thread, Date.now())) {
        throw new Error("source changed during paging");
      }
    }
    return { ...initial, turns, page: { ...initial.page, hasMore: false, nextCursor: null } };
  };
  if (fingerprintHelperPath !== undefined && !absolutePath(fingerprintHelperPath)) {
    throw new Error("Supply the absolute path of the fingerprint helper.");
  }
  const command = (previousCount) => [
    "python3", "-I", "-c", receiver, fingerprintHelperPath ?? "", String(previousCount ?? -1),
    timnehPath, "environment", "import-session",
    "--format", "codex-cloud-chat", "--enrollment", enrollmentPath,
    ...(expectedGateway === undefined && expectedSourceId === undefined
      ? [] : ["--expected-gateway", expectedGateway, "--expected-source", expectedSourceId]),
    "-",
  ].map(quote).join(" ");

  const report = [];
  for (const threadId of threadIds) {
    let frame;
    let receipt;
    const previous = watches?.get(threadId);
    try {
      let metadata;
      if (notBefore !== undefined) {
        metadata = (await read(threadId, { includeTurns: false, includeOutputs: false })).response.thread;
        if (!Number.isSafeInteger(metadata.createdAt)) throw new Error("creation time");
        if (metadata.createdAt < notBefore) {
          report.push("chat predates registration enrollment");
          continue;
        }
        if (previous?.[1] === true && (!fingerprintHelperPath || typeof previous[3] === "string")
            && previous[0] === revision(metadata) && quiet(metadata, Date.now())) {
          report.push("unchanged confirmed chat");
          continue;
        }
      }
      const readAt = Date.now();
      const response = await history(threadId);
      if (metadata && response.thread.createdAt !== metadata.createdAt) {
        throw new Error("source");
      }
      if (metadata) {
        const updatedAt = revision(response.thread);
        const settled = updatedAt === revision(metadata) && quiet(metadata, readAt) && quiet(response.thread, readAt);
        receipt = [updatedAt, settled];
      }
      const body = JSON.stringify(response);
      // ASCII frames make the size limit exact and keep chunk boundaries safe.
      frame = body.replace(/[\u007f-\uffff]/g,
        (character) => "\\u" + character.charCodeAt(0).toString(16).padStart(4, "0"));
      if (frame.length > limit) {
        report.push("history exceeds the transfer limit");
        continue;
      }
    } catch (error) {
      report.push(error.message === historyLimit ? historyLimit : "could not read the selected cloud chat");
      continue;
    }

    let sessionId;
    try {
      let operation = await tools.exec_command({
        cmd: command(previous?.[2]), tty: true, login: false, yield_time_ms: 1000, max_output_tokens: 150,
      });
      sessionId = operation.session_id;
      if (sessionId === undefined || operation.output.trim() !== "ready") {
        report.push("local import could not start");
        continue;
      }
      for (let offset = 0; offset < frame.length; offset += chunkSize) {
        operation = await tools.write_stdin({
          session_id: sessionId, chars: frame.slice(offset, offset + chunkSize),
          yield_time_ms: 250, max_output_tokens: 50,
        });
        if (operation.exit_code !== undefined) break;
      }
      if (operation.exit_code === undefined) {
        operation = await tools.write_stdin({
          session_id: sessionId, chars: "\n", yield_time_ms: 1000, max_output_tokens: 150,
        });
        const importDeadline = Date.now() + 65000;
        let output = operation.output;
        while (operation.exit_code === undefined && Date.now() < importDeadline) {
          operation = await tools.write_stdin({
            session_id: sessionId, chars: "", yield_time_ms: 5000, max_output_tokens: 150,
          });
          output += operation.output;
        }
        if (operation.exit_code === undefined) throw new Error("local import timed out");
        if (operation.exit_code !== 0) {
          report.push("local import failed");
        } else {
          let edited = false;
          if (fingerprintHelperPath) {
            const [count, digest, prefix] = JSON.parse(output);
            const hash = (value) => typeof value === "string" && /^[a-f0-9]{64}$/.test(value);
            if (!Number.isInteger(count) || count < 1 || count > 3200 || !hash(digest)
                || (prefix !== null && !hash(prefix))) throw new Error("fingerprint");
            edited = hash(previous?.[3]) && previous[3] !== prefix;
            receipt?.push(count, digest);
          }
          if (receipt) receipts?.set(threadId, receipt);
          report.push(edited ? "append-only import confirmed; prior content changed" : "append-only import confirmed");
        }
      } else {
        report.push("local input closed before import");
      }
      sessionId = undefined;
    } catch {
      report.push("local import could not be verified");
    } finally {
      if (sessionId !== undefined) {
        // An incomplete frame has no delimiter and expires without importing.
        try {
          await tools.write_stdin({
            session_id: sessionId, chars: "", yield_time_ms: 5000, max_output_tokens: 50,
          });
        } catch {
          // The receiver's own timeout still bounds its lifetime.
        }
      }
    }
  }
  return report;
}
