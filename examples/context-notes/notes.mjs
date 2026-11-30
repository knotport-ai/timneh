import { resolve } from 'node:path';
import { TimnehError, TimnehNode } from '@timneh/timneh-js';

try {
  const [action, node, ...args] = process.argv.slice(2);
  const arity = { create: 1, adapters: 0, init: 1, enroll: 2, read: 1, write: 3 };
  if (!Object.hasOwn(arity, action) || !node || args.length !== arity[action]) {
    throw new Error([
      'Usage: node notes.mjs <action> <node-address> [arguments]',
      '  create <saved-account>    Create a person node in the account',
      '  adapters                 List available programs and enrolled sources',
      '  init <collector-name>     Register this device as a collector',
      '  enroll <profile> <file>   Approve example-journal for one file',
      '  read <profile>            List active entries in the profile',
      '  write <profile> <type> <category>  Write a synthetic note',
    ].join('\n'));
  }

  const client = action === 'create'
    ? await TimnehNode.create({ account: args[0], node })
    : await TimnehNode.connect({ node });
  let result;
  switch (action) {
    case 'create':
      result = { node: client.address };
      break;
    case 'adapters':
      result = { adapters: await client.listAdapters(), sources: await client.listSources() };
      break;
    case 'init':
      result = await client.initCollector(args[0]);
      break;
    case 'enroll':
      result = await client.enrollAdapter({
        adapter: 'example-journal', profile: args[0], settings: { file: resolve(args[1]) },
      });
      break;
    case 'read':
      result = await client.listEntries({ profiles: [args[0]], limit: 20 });
      break;
    case 'write':
      result = await client.writeEntry({
        profiles: [args[0]], type: args[1], category: args[2],
        text: 'Synthetic example note about the community garden.',
      });
      break;
  }
  console.log(JSON.stringify(result, null, 2));
} catch (error) {
  console.error(error.message);
  process.exitCode = error instanceof TimnehError ? error.exitCode ?? 1 : 1;
}
