#!/usr/bin/env node
// `timneh install` runs the install script of the release this package pins.
// Every other command runs the installed native timneh. The package holds no
// part of the node: the script downloads it and checks its SHA-256.
import { spawn } from 'node:child_process';
import { createHash } from 'node:crypto';
import { existsSync, readFileSync, realpathSync } from 'node:fs';
import { homedir } from 'node:os';
import { dirname, isAbsolute, join, sep } from 'node:path';
import { fileURLToPath } from 'node:url';

const root = dirname(dirname(fileURLToPath(import.meta.url)));
const name = 'Timneh installer';
const platforms = { darwin: ['arm64'], linux: ['arm64', 'x64'] };

function fail(message, code = 1) {
  process.stderr.write(`${name}: ${message}\n`);
  process.exit(code);
}

// The native command install-timneh.sh links, unless that link leads back here.
function nativeCommand(env) {
  const bin = env.TIMNEH_INSTALL_BIN && isAbsolute(env.TIMNEH_INSTALL_BIN)
    ? env.TIMNEH_INSTALL_BIN : join(env.HOME || homedir(), '.local', 'bin');
  const command = join(bin, 'timneh');
  if (!existsSync(command)) return null;
  const target = realpathSync(command);
  return target.startsWith(realpathSync(root) + sep) ? null : command;
}

// curl reads HTTPS_PROXY and CURL_CA_BUNDLE; npm's own settings fill them when unset.
function downloadEnvironment(env) {
  const result = { ...env };
  const proxy = env.npm_config_https_proxy || env.npm_config_proxy;
  if (proxy && !env.HTTPS_PROXY && !env.https_proxy) result.HTTPS_PROXY = proxy;
  if (env.npm_config_cafile && !env.CURL_CA_BUNDLE) result.CURL_CA_BUNDLE = env.npm_config_cafile;
  return result;
}

function release() {
  let record;
  try {
    record = JSON.parse(readFileSync(join(root, 'release', 'release.json'), 'utf8'));
  } catch {
    fail('This package has no release record. Use a published version of the package.');
  }
  const script = join(root, 'release', 'install.sh');
  if (typeof record?.version !== 'string' || !/^[a-f0-9]{64}$/.test(record?.installer?.sha256 ?? '') ||
      !existsSync(script)) {
    fail('This package was built without a release. Use a published version of the package.');
  }
  const digest = createHash('sha256').update(readFileSync(script)).digest('hex');
  if (digest !== record.installer.sha256) fail('The install script failed its SHA-256 check. Reinstall the package.');
  return { ...record, script };
}

function run(command, args, env) {
  const child = spawn(command, args, { stdio: 'inherit', env });
  // The terminal sends Ctrl-C to the child as well; other signals are passed on.
  process.on('SIGINT', () => {});
  for (const signal of ['SIGTERM', 'SIGHUP']) process.on(signal, () => child.kill(signal));
  child.on('error', () => fail(`Could not run ${command}.`));
  child.on('exit', (code, signal) => {
    if (signal) {
      process.removeAllListeners(signal);
      process.kill(process.pid, signal);
    } else {
      process.exit(code ?? 1);
    }
  });
}

const usage = `Usage: timneh install [--dry-run] [--client-only] [--skill codex|claude|all] [--no-connect] [--no-scanner]
       timneh COMMAND   runs the installed Timneh
Installs Timneh for this user: the node in ~/.timneh/node and the timneh command in ~/.local/bin.
Run timneh install --help for every option.`;

const [command, ...rest] = process.argv.slice(2);
if (!platforms[process.platform]?.includes(process.arch)) {
  fail('Timneh runs on macOS on Apple silicon and on glibc Linux on arm64 or x86-64. Intel Mac and Windows support is planned.');
}
const native = nativeCommand(process.env);
if (command === 'install') {
  if (native && !rest.some((option) => option === '--help' || option === '-h' || option === '--dry-run')) {
    process.stdout.write(`Timneh is already installed at ${native}. Update it with: timneh node update\n`);
    process.exit(0);
  }
  const { script } = release();
  run('/bin/sh', [script, ...rest], downloadEnvironment(process.env));
} else if (native) {
  run(native, process.argv.slice(2), process.env);
} else if (command === undefined || command === '--help' || command === '-h' || command === 'help') {
  process.stdout.write(`${usage}\n`);
} else if (command === '--version') {
  const { version } = release();
  process.stdout.write(`Timneh installer for ${version}. Timneh is not installed yet.\n`);
} else {
  fail('Timneh is not installed on this computer yet. Install it with: timneh install');
}
