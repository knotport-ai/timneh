import { readFileSync } from 'node:fs';

const USAGE = 'Usage: node verify-read.mjs <first|second|private|repeat|rewind> < thread-read.json'
  + ', or node verify-read.mjs excerpt <thread-id> < thread-read.json';
const counts = { first: 1, second: 2, private: 3, repeat: 3, rewind: 3 };

class Failure extends Error {
  constructor(message, code) {
    super(message);
    this.code = code;
  }
}

const usage = (reason) => new Failure(`${reason}. ${USAGE}`, 2);
const check = (ok, message) => {
  if (!ok) throw new Failure(message, 1);
};
const isObject = (value) => value !== null && typeof value === 'object' && !Array.isArray(value);

function parse(text, what) {
  try {
    return JSON.parse(text);
  } catch {
    throw usage(`${what} is not JSON`);
  }
}

// A bare thread_read result, or a full MCP tool result that carries it.
function unwrap(value) {
  if (!isObject(value) || 'thread' in value) return value;
  const text = Array.isArray(value.content) ? value.content[0]?.text : undefined;
  if (value.isError) {
    const message = value.structuredContent?.error?.message ?? text ?? 'no message';
    throw new Failure(`the tool returned an error: ${message}`, 1);
  }
  if (isObject(value.structuredContent)) return value.structuredContent;
  if (typeof text === 'string') return parse(text, 'the tool result text');
  return value;
}

function main() {
  const [stage, threadId, ...extra] = process.argv.slice(2);
  const excerpt = stage === 'excerpt';
  if (extra.length || (excerpt ? !threadId : !Object.hasOwn(counts, stage ?? '') || threadId)) {
    throw usage('wrong arguments');
  }
  if (process.stdin.isTTY) throw usage('no input on standard input');

  const updates = readFileSync(new URL('journal.txt', import.meta.url), 'utf8')
    .trimEnd().split(/\r?\n/);
  const expected = excerpt ? updates : updates.slice(0, counts[stage]);
  const result = unwrap(parse(readFileSync(0, 'utf8'), 'standard input'));
  if (!isObject(result) || !isObject(result.thread) || !Array.isArray(result.items)) {
    throw usage('standard input is not a thread_read result');
  }

  const { thread, items } = result;
  check(thread.source === 'example-journal', `thread.source is ${thread.source}, not example-journal.`);
  check(thread.title === 'Journal', `thread.title is ${thread.title}, not Journal.`);
  check(thread.records === expected.length,
    `thread.records is ${thread.records}; expected ${expected.length}.`);
  check(result.earlier === 0 && result.later === 0,
    'the read is not complete: earlier and later must both be 0.');
  check(items.length === expected.length,
    `the read returned ${items.length} item(s); expected ${expected.length}.`);
  items.forEach(({ kind, role, text }, index) => {
    check(kind === 'message' && role === 'person' && text === expected[index],
      `journal record ${index + 1} does not match the fixture.`);
  });

  if (excerpt) {
    check(thread.id === threadId, 'the thread ID does not match the one given.');
    console.log(JSON.stringify({ text: items[0].text }));
  } else {
    console.log(`Journal (${thread.source}): ${expected.length} verified record(s) after ${stage} collection.`);
  }
}

try {
  main();
} catch (error) {
  if (!(error instanceof Failure)) throw error;
  console.error(`verify-read: ${error.message}`);
  process.exitCode = error.code;
}
