import { execFile } from 'node:child_process';
import { isAbsolute } from 'node:path';
import { promisify } from 'node:util';

const run = promisify(execFile);
const client = Symbol('TimnehNode');

export class TimnehError extends Error {
  constructor(operation, code, exitCode) {
    super(`Timneh ${operation} failed (${code})`);
    this.name = 'TimnehError';
    this.operation = operation;
    this.code = code;
    this.exitCode = exitCode;
  }
}

function required(value, label) {
  if (typeof value !== 'string' || !value.trim() || value.includes('\0')) {
    throw new TypeError(`${label} must be a nonempty string`);
  }
  return value;
}

function argument(value, label) {
  value = required(value, label);
  if (value.startsWith('-')) throw new TypeError(`${label} cannot start with a dash`);
  return value;
}

function address(value) {
  value = required(value, 'node address').trim().toLowerCase();
  if (!/^[a-z0-9](?:[a-z0-9._-]{0,62}[a-z0-9])?@[a-z0-9][a-z0-9.-]*$/.test(value)) {
    throw new TypeError('Use a full node address such as notes@node.example');
  }
  return value;
}

function uuid(value, label) {
  if (!/^[a-f0-9]{8}(?:-[a-f0-9]{4}){3}-[a-f0-9]{12}$/i.test(required(value, label))) {
    throw new TypeError(`${label} must be a full UUID`);
  }
  return value;
}

function output(value, valid, operation) {
  if (!valid(value)) throw new TimnehError(operation, 'invalid_response');
  return value;
}

function identity(value) {
  return value?.via === 'person' && Array.isArray(value.nodes);
}

function collectorSource(value) {
  return typeof value?.id === 'string' && typeof value.profile === 'string'
    && typeof value.adapter === 'string' && typeof value.status === 'string'
    && (value.retention_days === null || Number.isInteger(value.retention_days));
}

function publicSource({ id, adapter, profile, status, retention_days }) {
  return { id, adapter, profile, status, retention_days };
}

async function invoke(runtime, selector, operation, args, confirmation = false) {
  let stdout;
  try {
    ({ stdout } = await run(runtime.cli, ['--json', '--node', selector, ...args], {
      env: runtime.env,
      maxBuffer: 16 * 1024 * 1024,
      timeout: confirmation ? undefined : 120_000,
    }));
  } catch (error) {
    const exitCode = Number.isInteger(error.code) ? error.code : undefined;
    const code = error.code === 'ENOENT' ? 'cli_missing'
      : exitCode === 4 ? 'approval_declined'
      : exitCode === 3 ? 'session_unavailable'
      : exitCode === 2 ? 'usage'
      : 'command_failed';
    throw new TimnehError(operation, code, exitCode);
  }

  let answer;
  try {
    answer = JSON.parse(stdout);
  } catch {
    throw new TimnehError(operation, 'invalid_response');
  }
  if (answer && Object.hasOwn(answer, 'approval_required')) {
    throw new TimnehError(operation, 'approval_required');
  }
  return answer;
}

function runtime({ cli = 'timneh', configDir } = {}) {
  const env = { ...process.env };
  if (configDir !== undefined) {
    required(configDir, 'configDir');
    if (!isAbsolute(configDir)) throw new TypeError('configDir must be an absolute path');
    env.TIMNEH_CONFIG_DIR = configDir;
  }
  return { cli: required(cli, 'cli'), env };
}

function call(runtime, selector, operation, args) {
  return invoke(runtime, selector, operation, ['call', operation, '--args', JSON.stringify(args)]);
}

export class TimnehNode {
  #runtime;
  #address;

  constructor(token, runtime, address) {
    if (token !== client) throw new TypeError('Use TimnehNode.connect or TimnehNode.create');
    this.#runtime = runtime;
    this.#address = address;
  }

  static async connect({ node, ...options }) {
    const wanted = address(node);
    const cli = runtime(options);
    const who = output(await invoke(cli, wanted, 'whoami', ['whoami']), identity, 'whoami');
    if (!who.nodes.some((candidate) => candidate?.kind === 'person' && candidate.address === wanted)) {
      throw new TimnehError('connect', 'node_mismatch');
    }
    return new TimnehNode(client, cli, wanted);
  }

  static async create({ account, node, displayName, ...options }) {
    const selector = argument(account, 'saved account selector');
    const wanted = address(node);
    const [name, host] = wanted.split('@');
    const cli = runtime(options);
    const who = output(await invoke(cli, selector, 'whoami', ['whoami']), identity, 'whoami');
    if (who.nodes.some((candidate) => candidate?.kind === 'person')) {
      throw new TimnehError('create', 'node_exists');
    }
    const result = await call(cli, selector, 'node_create', {
      name, host, kind: 'person', display_name: displayName,
    });
    if (result?.address !== wanted || result?.kind !== 'person') {
      throw new TimnehError('create', 'node_mismatch');
    }
    return TimnehNode.connect({ ...options, node: wanted });
  }
  get address() {
    return this.#address;
  }

  #command(operation, args, confirmation) {
    return invoke(this.#runtime, this.address, operation, args, confirmation);
  }

  #call(operation, args) {
    return call(this.#runtime, this.address, operation, args);
  }

  async #collector() {
    const operation = 'collect status';
    const status = output(await this.#command(operation, ['collect', 'status']),
      (value) => value && Object.hasOwn(value, 'collector'), operation);
    if (status.collector !== null && status.collector?.node !== this.address) {
      throw new TimnehError(operation, 'collector_node_mismatch');
    }
    return status.collector;
  }

  async initCollector(name) {
    const operation = 'collect init';
    name = argument(name, 'collector name');
    if (await this.#collector()) throw new TimnehError(operation, 'collector_exists');
    const result = await this.#command(operation, ['collect', 'init', '--name', name]);
    const collector = output(result?.collector,
      (value) => typeof value?.id === 'string' && typeof value.name === 'string', operation);
    return { id: collector.id, name: collector.name };
  }

  async listAdapters() {
    const operation = 'collect adapters';
    await this.#collector();
    return output(await this.#command(operation, ['collect', 'adapters']), Array.isArray, operation);
  }

  async listSources() {
    const operation = 'collect list';
    if (!await this.#collector()) return [];
    const sources = output(await this.#command(operation, ['collect', 'list']),
      (value) => Array.isArray(value) && value.every(collectorSource), operation);
    return sources.map(publicSource);
  }

  async enrollAdapter({ adapter, profile, settings, keepDays }) {
    const operation = 'collect add';
    if (!/^[a-z0-9][a-z0-9_-]*$/.test(required(adapter, 'adapter name'))) {
      throw new TypeError('Select an installed adapter by name');
    }
    profile = argument(profile, 'destination profile');
    if (!settings || typeof settings !== 'object' || Array.isArray(settings)
      || Object.keys(settings).length === 0) {
      throw new TypeError('Supply the adapter settings explicitly');
    }
    const args = ['collect', 'add', adapter, '--profile', profile, '--yes'];
    for (const [key, value] of Object.entries(settings)) {
      if (!/^[A-Za-z0-9][A-Za-z0-9_-]*$/.test(key)) throw new TypeError('Invalid setting name');
      const encoded = JSON.stringify(value);
      if (encoded === undefined) throw new TypeError('Adapter settings must be JSON values');
      args.push('--set', `${key}=${encoded}`);
    }
    if (keepDays !== undefined) {
      if (!Number.isInteger(keepDays) || keepDays < 1 || keepDays > 36500) {
        throw new RangeError('keepDays must be between 1 and 36500');
      }
      args.push('--keep-days', String(keepDays));
    }
    if (!await this.#collector()) throw new TimnehError(operation, 'collector_missing');
    const answer = await this.#command(operation, args, true);
    return publicSource(output(answer?.source ?? answer, collectorSource, operation));
  }

  async disableSource(id) {
    const operation = 'collect remove';
    id = uuid(id, 'source ID');
    if (!await this.#collector()) throw new TimnehError(operation, 'collector_missing');
    const answer = await this.#command(operation, ['collect', 'remove', id]);
    return publicSource(output(answer, collectorSource, operation));
  }

  async getEntry(id) {
    const operation = 'entry_get';
    const result = await this.#call(operation, { id: uuid(id, 'entry ID') });
    output(result, (value) => typeof value?.entry?.node === 'string' && Array.isArray(value.versions),
      operation);
    if (result.entry.node !== this.address) throw new TimnehError(operation, 'node_mismatch');
    return result;
  }

  async listEntries({ query, profiles, types, categories, limit, offset } = {}) {
    const operation = 'entry_list';
    const result = await this.#call(operation, {
      node: this.address, query, profiles, types, categories, limit, offset,
    });
    return output(result, (value) => Array.isArray(value?.items) && typeof value.total === 'number',
      operation);
  }

  async writeEntry({ profiles, type, category, text, data }) {
    if (!Array.isArray(profiles) || profiles.length === 0) {
      throw new TypeError('Supply at least one destination profile');
    }
    const operation = 'context_write';
    const result = await this.#call(operation, {
      node: this.address,
      profiles: profiles.map((profile) => required(profile, 'profile')),
      type: required(type, 'type'),
      category: required(category, 'category'),
      text: required(text, 'text'),
      data,
      declared_by: 'person',
    });
    return output(result, (value) => typeof value?.id === 'string'
      && typeof value.version === 'number', operation);
  }
}
