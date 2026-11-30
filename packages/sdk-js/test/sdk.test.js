import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { copyFile, mkdir, mkdtemp, realpath, rm, writeFile } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { test } from 'node:test';
import { fileURLToPath } from 'node:url';
import { TimnehError, TimnehNode } from '../index.js';

const node = 'notes@node.example';
const entryId = '00000000-0000-4000-8000-000000000002';
const cli = fileURLToPath(new URL('./cli.mjs', import.meta.url));
const testRoot = fileURLToPath(new URL('..', import.meta.url));
const example = new URL('../../../examples/context-notes/', import.meta.url);
const unixFixture = { skip: process.platform === 'win32' };
const context = { profiles: ['Daily'], type: 'fact', category: 'general', text: 'A synthetic note.' };

async function fixture(t) {
  const configDir = await realpath(await mkdtemp(join(tmpdir(), 'timneh-sdk-')));
  t.after(() => rm(configDir, { recursive: true, force: true }));
  return {
    configDir,
    options: { cli, configDir, node },
    mode: (value) => writeFile(join(configDir, 'mode'), value),
    enrollment: { adapter: 'example-journal', profile: 'Daily',
      settings: { file: join(configDir, 'journal.txt') } },
  };
}

test('validates inputs and reports a missing CLI on the host platform', async (t) => {
  const { configDir } = await fixture(t);
  assert.throws(() => new TimnehNode(), TypeError);
  await assert.rejects(TimnehNode.connect({ node: 'notes' }), TypeError);
  await assert.rejects(TimnehNode.connect({ node, configDir: 'relative' }), TypeError);
  await assert.rejects(TimnehNode.create({ node, account: '--option' }), TypeError);
  await assert.rejects(TimnehNode.connect({ node, configDir, cli: join(configDir, 'missing-cli') }),
    { code: 'cli_missing', operation: 'whoami' });
});

test('creates an exact node and reconnects to it without falling back', unixFixture, async (t) => {
  const { options, mode } = await fixture(t);
  const created = await TimnehNode.create({ ...options, account: 'owner@example.org' });
  assert.ok(created instanceof TimnehNode);
  assert.equal(created.address, node);
  await assert.rejects(TimnehNode.create({ ...options, account: 'owner@example.org' }),
    { code: 'node_exists' });
  await mode('existing');
  await assert.rejects(TimnehNode.create({ ...options, account: 'owner@example.org' }),
    { code: 'node_exists' });
  await mode('mismatch');
  await assert.rejects(TimnehNode.connect(options), { code: 'node_mismatch' });
});

test('enrollment requires explicit scope and native approval', unixFixture, async (t) => {
  const { options, mode, enrollment } = await fixture(t);
  const client = await TimnehNode.connect(options);
  assert.equal((await client.listAdapters())[0].added, false);
  assert.deepEqual(await client.listSources(), []);
  await assert.rejects(client.enrollAdapter(enrollment), { code: 'collector_missing' });
  assert.equal((await client.initCollector('Notes')).id, 'collector');
  await assert.rejects(client.enrollAdapter({ ...enrollment, settings: {} }), TypeError);
  await mode('enrollment-denied');
  await assert.rejects(client.enrollAdapter(enrollment), { code: 'approval_declined', exitCode: 4 });
  assert.deepEqual(await client.listSources(), []);
  await mode('normal');
  const source = await client.enrollAdapter(enrollment);
  assert.equal(source.profile, 'Daily');
  assert.equal(source.config, undefined);
  assert.deepEqual(await client.listSources(), [source]);
  await mode('wrong-collector');
  await assert.rejects(client.enrollAdapter(enrollment), { code: 'collector_node_mismatch' });
  await mode('normal');
  assert.equal((await client.disableSource(source.id)).status, 'removed');
});

test('writes and reads entries and omits raw command errors', unixFixture, async (t) => {
  const { options, mode } = await fixture(t);
  const client = await TimnehNode.connect(options);
  assert.equal((await client.writeEntry(context)).id, entryId);
  assert.equal((await client.listEntries({ profiles: ['Daily'] })).items[0].text, context.text);
  assert.equal((await client.getEntry(entryId)).entry.text, context.text);
  await mode('write-denied');
  await assert.rejects(client.writeEntry(context), (error) => {
    assert.ok(error instanceof TimnehError);
    assert.equal(error.code, 'command_failed');
    assert.equal(error.exitCode, 1);
    assert.doesNotMatch(JSON.stringify(error), /raw fixture response/);
    assert.equal(error.cause, undefined);
    return true;
  });
});

test('runs the example from a packed SDK in an isolated directory', unixFixture, async (t) => {
  const { configDir } = await fixture(t);
  const packageDestination = join(configDir, 'node_modules', '@timneh', 'timneh-js');
  await mkdir(packageDestination, { recursive: true });
  const [{ filename }] = JSON.parse(execFileSync('npm', ['pack', '--json', testRoot], {
    cwd: configDir, encoding: 'utf8',
  }));
  execFileSync('tar', ['-xzf', join(configDir, filename), '--strip-components=1',
    '-C', packageDestination]);
  await copyFile(new URL('notes.mjs', example), join(configDir, 'notes.mjs'));
  await copyFile(new URL('journal.txt', example), join(configDir, 'journal.txt'));
  await copyFile(cli, join(configDir, 'timneh'));
  const invoke = (...args) => JSON.parse(execFileSync(process.execPath,
    ['notes.mjs', ...args], {
      cwd: configDir, encoding: 'utf8',
      env: { ...process.env, TIMNEH_CONFIG_DIR: configDir, PATH: `${configDir}:${process.env.PATH}` },
    }));
  assert.equal(invoke('create', node, 'owner@example.org').node, node);
  assert.equal(invoke('adapters', node).adapters[0].name, 'example-journal');
  assert.equal(invoke('init', node, 'Notes').name, 'Notes');
  assert.equal(invoke('enroll', node, 'Daily', 'journal.txt').adapter, 'example-journal');
  assert.equal(invoke('write', node, 'Daily', 'fact', 'general').id, entryId);
  assert.match(invoke('read', node, 'Daily').items[0].text, /community garden/);
});

test('packs only the SDK files and publishes as a public package', unixFixture, () => {
  const [packed] = JSON.parse(execFileSync('npm', ['pack', '--dry-run', '--json', testRoot], { encoding: 'utf8' }));
  assert.deepEqual(packed.files.map(({ path }) => path).sort(),
    ['LICENSE', 'NOTICE', 'README.md', 'index.d.ts', 'index.js', 'package.json']);
  const manifest = JSON.parse(execFileSync('npm', ['pkg', 'get', '--json'], { cwd: testRoot, encoding: 'utf8' }));
  assert.equal(manifest.private, undefined);
  assert.equal(manifest.publishConfig.access, 'public');
  assert.equal(manifest.repository.directory, 'packages/sdk-js');
  assert.equal(manifest.exports['.'].types, './index.d.ts');
});
