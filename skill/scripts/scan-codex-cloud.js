// Load with sync-codex-cloud.js in the Codex programmatic tools runtime.
async function scanCodexCloud(tools, {
  timnehPath, enrollmentPath, gateway, nodeAddress, nodeId, environmentId,
  registrationSourceId, exportSourceId, statePath, stateHelperPath,
}) {
  const isUuid = (value) => typeof value === "string"
    && /^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/.test(value);
  const isPath = (value) => typeof value === "string" && value.startsWith("/")
    && !/[\x00-\x1f\x7f]/.test(value);
  const scope = [nodeId, environmentId, registrationSourceId, exportSourceId];
  if (!scope.every(isUuid) || registrationSourceId === exportSourceId
      || ![timnehPath, enrollmentPath, statePath, stateHelperPath].every(isPath)
      || typeof nodeAddress !== "string" || !/^[^\s@]+@[^\s@]+$/.test(nodeAddress)
      || typeof gateway !== "string" || !/^https?:\/\/[^\s/?#@]+(?:\/[^\s?#]*)?$/.test(gateway)) {
    throw new Error("Supply the exact node, sandbox, source, gateway and private file scope.");
  }

  const quote = (part) => "'" + String(part).replace(/'/g, "'\"'\"'") + "'";
  async function run(args) {
    let operation = await tools.exec_command({
      cmd: args.map(quote).join(" "), login: false,
      yield_time_ms: 1000, max_output_tokens: 1500,
    });
    let output = operation.output;
    for (let poll = 0; operation.session_id !== undefined && poll < 6; poll++) {
      operation = await tools.write_stdin({
        session_id: operation.session_id, chars: "", yield_time_ms: 5000, max_output_tokens: 1500,
      });
      output += operation.output;
    }
    if (operation.exit_code !== 0) throw new Error("local operation");
    return JSON.parse(output);
  }

  const binding = JSON.stringify([gateway, nodeAddress, ...scope]);
  const checkpoint = (action, ...args) => run(
    ["python3", "-I", stateHelperPath, statePath, binding, action, ...args]);
  let stage = "checkpoint";
  try {
    const state = await checkpoint("read");
    if (!Number.isSafeInteger(state.revision) || state.revision < 0
        || (state.cursor !== null && !isUuid(state.cursor))) {
      throw new Error("checkpoint");
    }

    stage = "registration";
    const args = {
      node: nodeAddress, environment: environmentId, registration_source: registrationSourceId,
      export_source: exportSourceId, limit: 5, purpose: "Find registered chats in the approved sandbox",
    };
    if (state.cursor !== null) args.after = state.cursor;
    const page = await run([timnehPath, "--json", "--node", gateway,
      "call", "codex_cloud_registrations", "--args", JSON.stringify(args)]);
    const ids = page.session_ids;
    const next = page.next_cursor;
    if (page.node_id !== nodeId || page.environment_id !== environmentId
        || page.registration_source_id !== registrationSourceId || page.export_source_id !== exportSourceId
        || !Number.isSafeInteger(page.not_before) || page.not_before <= 0
        || !Array.isArray(ids) || ids.length > 5 || !ids.every(isUuid)
        || new Set(ids).size !== ids.length
        || (next !== null && (!isUuid(next) || ids.length !== 5
          || (state.cursor !== null && next <= state.cursor)))) {
      throw new Error("registration scope");
    }

    stage = "checkpoint";
    const watchRows = await checkpoint("watch", state.revision, ...ids);
    const validWatch = (row) => Array.isArray(row) && row.length === 2 && ids.includes(row[0])
      && (row[1] === null || (Array.isArray(row[1]) && row[1].length === 2
        && (row[1][0] === null || Number.isSafeInteger(row[1][0])) && typeof row[1][1] === "boolean"));
    if (!Array.isArray(watchRows) || !watchRows.every(validWatch)) throw new Error("checkpoint");
    const watches = new Map(watchRows);
    if (watches.size !== watchRows.length) throw new Error("checkpoint");
    const pending = [...watches.keys()];
    const receipts = new Map();

    stage = "sync";
    const statuses = pending.length === 0 ? [] : await syncCodexCloud(tools, {
      threadIds: pending, enrollmentPath, timnehPath, watches, receipts,
      expectedGateway: gateway, expectedSourceId: exportSourceId, notBefore: page.not_before,
    });
    const byStatus = (status) => pending.filter((_, index) => statuses[index] === status);
    const imported = byStatus("append-only import confirmed");
    const bounded = pending.filter((_, index) => statuses[index].startsWith("history exceeds")).length;
    const unchanged = byStatus("unchanged confirmed chat");
    const excluded = byStatus("chat predates registration enrollment");
    const resolved = [...imported, ...unchanged, ...excluded];
    const retry = pending.filter((id) => !resolved.includes(id));

    stage = "checkpoint";
    const verified = imported.map((id) => [id, ...(receipts.get(id) ?? [null, false])]);
    await checkpoint("commit", state.revision, next ?? "",
      JSON.stringify(excluded), JSON.stringify(verified), JSON.stringify(retry));
    return { status: "scanned", imported: imported.length, unchanged: unchanged.length,
      skipped: excluded.length, retry: retry.length, bounded, more: next !== null, results: statuses };
  } catch {
    return { status: "scan stopped", stage };
  }
}
