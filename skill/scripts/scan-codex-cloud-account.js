// Load with sync-codex-cloud.js in the verified, signed-in Codex desktop runtime.
function createCodexCloudAccountGuard(accountBinding, canaries) {
  const uuid = (value) => typeof value === "string"
    && /^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/.test(value)
    && value !== "00000000-0000-0000-0000-000000000000";
  if (!Array.isArray(canaries) || canaries.length !== 2
      || canaries[0]?.id === canaries[1]?.id
      || !canaries.every((entry) => uuid(entry?.id) && Number.isSafeInteger(entry.createdAt)
        && entry.createdAt > 0)) throw new Error("Pin two distinct private durable chat references.");
  const references = canaries.map(({ id, createdAt }) => ({ id, createdAt }));
  const verify = async (tools) => {
    for (const { id, createdAt } of references) {
      const result = await tools.mcp__codex_app__read_thread({
        threadId: id, hostId: "durable", includeTurns: false, includeOutputs: false,
      });
      const raw = result.content?.[0]?.text;
      if (result.isError || typeof raw !== "string" || raw.length > 64 * 1024) return null;
      const response = JSON.parse(raw);
      if (response.schemaVersion !== 1 || response.thread?.hostId !== "durable"
          || response.thread?.kind !== "codex" || response.thread?.id !== id
          || response.thread?.createdAt !== createdAt) return null;
    }
    return accountBinding;
  };
  Object.defineProperty(verify, "excludedThreadIds",
    { value: Object.freeze(references.map(({ id }) => id)) });
  Object.defineProperty(verify, "checkpointReferences",
    { value: JSON.stringify(references.map(({ id, createdAt }) => [id, createdAt]).sort()) });
  return verify;
}

async function scanCodexCloudAccount(tools, {
  timnehPath, enrollmentPath, gateway, exportSourceId, statePath, stateHelperPath,
  accountBinding, verifyAccount, notBefore, excludedThreadIds = [],
}) {
  const uuid = (value) => typeof value === "string"
    && /^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/.test(value)
    && value !== "00000000-0000-0000-0000-000000000000";
  const path = (value) => typeof value === "string" && value.startsWith("/")
    && !/[\x00-\x1f\x7f]/.test(value);
  const cursor = (value) => value === null || (typeof value === "string" && value.length > 0
    && value.length <= 2048 && !/[\x00-\x1f\x7f]/.test(value));
  if (![timnehPath, enrollmentPath, statePath, stateHelperPath].every(path)
      || !uuid(exportSourceId) || typeof verifyAccount !== "function"
      || typeof accountBinding !== "string" || !/^[a-zA-Z0-9_-]{1,200}$/.test(accountBinding)
      || !Number.isSafeInteger(notBefore) || notBefore <= 0 || notBefore >= Number.MAX_SAFE_INTEGER
      || typeof gateway !== "string" || !/^https?:\/\/[^\s/?#@]+(?:\/[^\s?#]*)?$/.test(gateway)
      || !Array.isArray(excludedThreadIds) || excludedThreadIds.length > 20
      || !excludedThreadIds.every(uuid)) {
    throw new Error("Supply the protected account binding, cutoff and exact private destination.");
  }

  const exclusions = new Set([...excludedThreadIds, ...(verifyAccount.excludedThreadIds ?? [])]);
  if (![...exclusions].every(uuid)) throw new Error("Invalid excluded chat identity.");
  const binding = JSON.stringify(["codex-cloud-account-v1", gateway, exportSourceId,
    accountBinding, notBefore, [...exclusions].sort(), verifyAccount.checkpointReferences ?? null]);
  const started = Date.now();
  const quote = (part) => "'" + String(part).replace(/'/g, "'\"'\"'") + "'";
  const checkAccount = async () => {
    let timer;
    try {
      const account = await Promise.race([
        verifyAccount(tools),
        new Promise((_, reject) => { timer = setTimeout(() => reject(new Error("account")), 10000); }),
      ]);
      if (account !== accountBinding) throw new Error("account");
    } finally {
      clearTimeout(timer);
    }
  };
  const checkpoint = async (action, ...args) => {
    let operation = await tools.exec_command({
      cmd: ["python3", "-I", stateHelperPath, statePath, binding, action, ...args].map(quote).join(" "),
      login: false, yield_time_ms: 1000, max_output_tokens: 1000,
    });
    let output = operation.output;
    for (let poll = 0; operation.session_id !== undefined && poll < 6; poll++) {
      operation = await tools.write_stdin({
        session_id: operation.session_id, chars: "", yield_time_ms: 3000, max_output_tokens: 1000,
      });
      output += operation.output;
    }
    if (operation.exit_code !== 0) throw new Error("checkpoint");
    return JSON.parse(output);
  };
  const invalidCursor = (result) => {
    const failure = result.structuredContent?.error ?? result.structuredContent;
    const code = failure?.code;
    if (["invalid_cursor", "expired_cursor", "cursor_invalid", "cursor_expired"].includes(code)) return true;
    const message = failure?.message ?? result.content?.[0]?.text;
    return typeof message === "string" && message.length <= 100
      && /^(?:error: )?(?:(?:invalid|expired) (?:pagination )?cursor|cursor (?:is )?(?:invalid|expired))[.!]?$/i.test(message.trim());
  };
  const list = async (archived, after = null) => {
    await checkAccount();
    const remaining = 30000 - (Date.now() - started);
    if (remaining <= 0) throw new Error("discovery expired");
    let timer;
    let result;
    const timedOut = Symbol("discovery expired");
    try {
      result = await Promise.race([
        Promise.resolve().then(() => tools.mcp__codex_app__list_threads({
          mode: "history", source: "codex", hostId: "durable", archived, limit: 20,
          ...(after === null ? {} : { cursor: after }),
        })),
        new Promise((resolve) => {
          timer = setTimeout(() => resolve(timedOut), remaining);
        }),
      ]).catch(() => null);
    } finally {
      clearTimeout(timer);
    }
    await checkAccount();
    if (!result || result === timedOut || result.isError) {
      if (after === null) throw new Error("discovery");
      return result?.isError && invalidCursor(result)
        ? { threads: [], nextCursor: null }
        : { threads: [], nextCursor: after, retry: true };
    }
    const raw = result.content?.[0]?.text;
    if (typeof raw !== "string" || raw.length > 128 * 1024) throw new Error("discovery");
    const page = JSON.parse(raw);
    if (!Array.isArray(page.threads) || page.threads.length > 20 || !cursor(page.nextCursor)) {
      throw new Error("discovery");
    }
    if (after !== null && page.nextCursor === after) return { ...page, retry: true };
    return page;
  };
  let stage = "account";
  try {
    await checkAccount();
    stage = "checkpoint";
    const state = await checkpoint("account-read");
    if (!cursor(state.active) || !cursor(state.archived) || !Number.isSafeInteger(state.revision)
        || state.revision < 0) throw new Error("checkpoint");
    stage = "discovery";
    const rows = new Map();
    const next = [];
    let discoveryRetry = 0;
    for (const [archived, after] of [[false, state.active], [true, state.archived]]) {
      const head = await list(archived);
      const tail = after === null ? head : await list(archived, after);
      for (const page of new Set([head, tail])) {
        for (const thread of page.threads) {
          if (thread?.kind !== "codex" || thread.hostId !== "durable" || !uuid(thread.id)
              || exclusions.has(thread.id)) continue;
          if (!Number.isSafeInteger(thread.updatedAt) || thread.updatedAt <= 0) {
            throw new Error("discovery metadata");
          }
          // Listing recency can avoid older candidates but cannot establish
          // eligibility. The import helper checks current provider creation time.
          if (thread.updatedAt <= notBefore) continue;
          rows.set(thread.id, Math.max(rows.get(thread.id) ?? 0, thread.updatedAt));
        }
      }
      if (tail.retry === true) discoveryRetry++;
      next.push(tail.nextCursor);
    }
    stage = "account";
    await checkAccount();
    stage = "checkpoint";
    const waiting = await checkpoint("account-discover", state.revision,
      ...next.map((value) => JSON.stringify(value)), JSON.stringify([...rows]));
    if (waiting.revision !== state.revision + 1 || !Array.isArray(waiting.watches)
        || waiting.watches.length > 5 || typeof waiting.more !== "boolean") throw new Error("checkpoint");
    const watches = new Map(waiting.watches);
    const ids = [...watches.keys()];
    if (watches.size !== waiting.watches.length || !ids.every((id) => uuid(id) && !exclusions.has(id))) {
      throw new Error("checkpoint");
    }
    const receipts = new Map();
    stage = "sync";
    const guardedTools = {
      exec_command: async (options) => {
        await checkAccount();
        return tools.exec_command(options);
      },
      write_stdin: (...args) => tools.write_stdin(...args),
      mcp__codex_app__read_thread: async (options) => {
        await checkAccount();
        const result = await tools.mcp__codex_app__read_thread(options);
        await checkAccount();
        return result;
      },
    };
    const statuses = ids.length === 0 ? [] : await syncCodexCloud(guardedTools, {
      threadIds: ids, watches, receipts, expectedGateway: gateway,
      expectedSourceId: exportSourceId, notBefore: notBefore + 1, enrollmentPath, timnehPath,
      fingerprintHelperPath: stateHelperPath,
    });
    stage = "account";
    await checkAccount();
    const byStatus = (status) => ids.filter((_, index) => statuses[index] === status);
    const edited = byStatus("append-only import confirmed; prior content changed");
    const imported = [...byStatus("append-only import confirmed"), ...edited];
    const bounded = statuses.filter((status) => status.startsWith("history exceeds")).length;
    const unchanged = byStatus("unchanged confirmed chat");
    const excluded = byStatus("chat predates registration enrollment");
    const resolved = new Set([...imported, ...unchanged, ...excluded]);
    const retry = ids.filter((id) => !resolved.has(id));
    const confirmed = [...imported, ...unchanged].map((id) =>
      [id, ...(receipts.get(id) ?? watches.get(id) ?? [null, false])]);
    stage = "checkpoint";
    await checkpoint("account-commit", waiting.revision,
      JSON.stringify(excluded), JSON.stringify(confirmed), JSON.stringify(retry));
    return { status: "scanned", imported: imported.length, unchanged: unchanged.length,
      skipped: excluded.length, retry: retry.length, bounded, edited: edited.length, discoveryRetry, more: waiting.more || next.some((value) => value !== null) };
  } catch {
    return { status: "scan stopped", stage };
  }
}
