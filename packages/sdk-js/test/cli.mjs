#!/usr/bin/env node
import { existsSync, readFileSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import assert from 'node:assert/strict';

const [json, select, selector, ...args] = process.argv.slice(2);
const root = process.env.TIMNEH_CONFIG_DIR;
const modeFile = join(root, 'mode');
const mode = existsSync(modeFile) ? readFileSync(modeFile, 'utf8') : 'normal';
const stateFile = join(root, 'fixture-state.json');
const state = existsSync(stateFile) ? JSON.parse(readFileSync(stateFile, 'utf8')) : { entries: [] };
const wanted = 'notes@node.example';
const account = 'owner@example.org';
const source = { id: '00000000-0000-4000-8000-000000000001', adapter: 'example-journal', profile: 'Daily', status: 'active',
  retention_days: null, config: { file: 'private fixture setting' } };
const person = { address: wanted, kind: 'person' };
const [group, subcommand, ...rest] = args;
assert.equal(json, '--json');
assert.equal(select, '--node');
let answer;
if (group === 'whoami') {
  assert.ok([account, wanted].includes(selector));
  answer = { via: 'person', nodes: mode === 'mismatch' || mode === 'existing'
    ? [{ ...person, address: 'elsewhere@node.example' }]
    : selector === account && !state.created ? [] : [person] };
} else if (group === 'call') {
  assert.equal(rest[0], '--args');
  const input = JSON.parse(rest[1]);
  if (subcommand === 'node_create') {
    assert.equal(selector, account);
    assert.deepEqual(input, { name: 'notes', host: 'node.example', kind: 'person' });
    state.created = true;
    answer = person;
  } else {
    assert.equal(selector, wanted);
    if (subcommand !== 'entry_get') assert.equal(input.node, wanted);
    switch (subcommand) {
      case 'entry_list':
        assert.deepEqual(input.profiles, ['Daily']);
        answer = { items: state.entries, total: state.entries.length, offset: 0, limit: input.limit ?? 50 };
        break;
      case 'entry_get':
        answer = { entry: state.entries.find((entry) => entry.id === input.id), versions: [] };
        break;
      case 'context_write':
        if (mode === 'write-denied') {
          console.log(JSON.stringify({ message: 'raw fixture response must not escape' }));
          process.exit(1);
        }
        assert.deepEqual(input.profiles, ['Daily']);
        assert.equal(input.declared_by, 'person');
        answer = { id: '00000000-0000-4000-8000-000000000002', version: 1, status: 'active' };
        state.entries.push({ ...answer, ...input });
        break;
      default:
        assert.fail('Unexpected operation');
    }
  }
} else if (group === 'collect') {
  assert.equal(selector, wanted);
  switch (subcommand) {
    case 'status':
      answer = { collector: state.initialized
        ? { node: mode === 'wrong-collector' ? 'elsewhere@node.example' : wanted } : null };
      break;
    case 'init':
      assert.deepEqual(rest, ['--name', 'Notes']);
      state.initialized = true;
      answer = { collector: { id: 'collector', name: 'Notes' } };
      break;
    case 'adapters':
      answer = [{ name: source.adapter, path: 'timneh-adapter-example-journal', added: !!state.enrolled,
        title: 'Journal example', version: '0.1.0', problem: null }];
      break;
    case 'list':
      answer = state.enrolled ? [source] : [];
      break;
    case 'remove':
      assert.deepEqual(rest, [source.id]);
      assert.equal(state.enrolled, true);
      state.enrolled = false;
      answer = { ...source, status: 'removed' };
      break;
    case 'add':
      assert.equal(rest[0], 'example-journal');
      assert.deepEqual(rest.slice(1, 5), ['--profile', 'Daily', '--yes', '--set']);
      assert.equal(JSON.parse(rest[5].slice('file='.length)), join(root, 'journal.txt'));
      if (mode === 'enrollment-denied') process.exit(4);
      state.enrolled = true;
      answer = source;
      break;
    default:
      assert.fail('Unexpected collector command');
  }
} else {
  assert.fail('Unexpected command');
}
writeFileSync(stateFile, JSON.stringify(state));
console.log(JSON.stringify(answer));
