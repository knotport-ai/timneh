import assert from 'node:assert/strict';
import { execFileSync, spawnSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import { chmodSync, cpSync, existsSync, mkdirSync, mkdtempSync, readFileSync, realpathSync, rmSync, symlinkSync,
  writeFileSync } from 'node:fs';
import { createServer } from 'node:https';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { test } from 'node:test';
import { fileURLToPath } from 'node:url';
import { check, fill } from '../scripts/fill-release.mjs';

const source = fileURLToPath(new URL('..', import.meta.url));
const version = 'v0.1.0';
const shipped = ['LICENSE', 'NOTICE', 'README.md', 'bin/timneh.mjs', 'package.json', 'release/install.sh',
  'release/release.json'];
// Stands in for the release's install.sh: reports what it was given and fetches one file.
const script = `#!/bin/sh
set -eu
version=${version}
printf 'install.sh %s\\n' "$*"
printf 'proxy=%s ca=%s\\n' "\${HTTPS_PROXY:-}" "\${CURL_CA_BUNDLE:-}"
if [ -n "\${TIMNEH_RELEASE_BASE_URL:-}" ]; then
  curl --proto '=https' -fsS "$TIMNEH_RELEASE_BASE_URL/$version/hello.txt"
fi
`;

function temporary(t) {
  const directory = realpathSync(mkdtempSync(join(tmpdir(), 'timneh-installer-')));
  t.after(() => rmSync(directory, { recursive: true, force: true }));
  return directory;
}

function stagedRelease(directory, body = script, overrides = {}) {
  const release = join(directory, 'staged');
  mkdirSync(release, { recursive: true });
  writeFileSync(join(release, 'install.sh'), body);
  const manifest = { schema: 1, product: 'timneh', version, base: `https://downloads.example.test/${version}/`,
    installer: { name: 'install.sh', size: Buffer.byteLength(body),
      sha256: createHash('sha256').update(body).digest('hex') }, ...overrides };
  writeFileSync(join(release, 'manifest.json'), JSON.stringify(manifest));
  return release;
}

// A copy of the package, filled from a staged release unless told otherwise.
function packageCopy(t, { filled = true } = {}) {
  const directory = temporary(t);
  const root = join(directory, 'package');
  for (const entry of ['bin', 'scripts', 'package.json', 'README.md', 'LICENSE', 'NOTICE']) {
    cpSync(join(source, entry), join(root, entry), { recursive: true });
  }
  if (filled) fill(stagedRelease(directory), root);
  const home = join(directory, 'home');
  mkdirSync(home);
  return { directory, root, home };
}

function launch({ root, home }, args, extra = {}, node = []) {
  const env = { PATH: process.env.PATH, HOME: home, ...extra };
  const result = spawnSync(process.execPath, [...node, join(root, 'bin', 'timneh.mjs'), ...args],
    { env, encoding: 'utf8', timeout: 30000 });
  return { code: result.status, stdout: result.stdout, stderr: result.stderr };
}

function nativeStandIn(bin) {
  mkdirSync(bin, { recursive: true });
  const command = join(bin, 'timneh');
  writeFileSync(command, '#!/bin/sh\nprintf "native %s\\n" "$*"\nexit 7\n');
  chmodSync(command, 0o755);
  return command;
}

test('fill pins the release of the package version and refuses anything else', (t) => {
  const { directory, root } = packageCopy(t, { filled: false });
  assert.throws(() => check(root), /Fill the package/);
  const record = fill(stagedRelease(directory), root);
  assert.equal(record.version, version);
  assert.equal(record.installer.sha256, createHash('sha256').update(script).digest('hex'));
  assert.equal(readFileSync(join(root, 'release', 'install.sh'), 'utf8'), script);
  assert.deepEqual(check(root), record);
  const cases = [
    [{ version: 'v0.2.0' }, /does not pin/],
    [{ version: 'native-v0.2.0' }, /does not pin/],
    [{ product: 'other' }, /not a Timneh release manifest/],
    [{ installer: { name: 'install.sh', size: 1, sha256: '0'.repeat(64) } }, /differs from the release manifest/],
    [{ installer: { name: 'install-timneh.sh' } }, /does not list install.sh/],
  ];
  for (const [overrides, message] of cases) {
    assert.throws(() => fill(stagedRelease(join(directory, 'bad'), script, overrides), root), message);
  }
  const other = script.replace(`version=${version}`, 'version=v9.9.9');
  assert.throws(() => fill(stagedRelease(join(directory, 'other'), other), root), /does not install/);
  writeFileSync(join(root, 'release', 'install.sh'), script + '# changed\n');
  assert.throws(() => check(root), /does not match/);
});

test('the legacy pinned release passes the prepack check and can launch', (t) => {
  const copy = packageCopy(t, { filled: false });
  const legacyVersion = `native-${version}`;
  const legacyScript = script.replace(`version=${version}`, `version=${legacyVersion}`);
  const staged = stagedRelease(copy.directory, legacyScript, { version: legacyVersion });
  const record = fill(staged, copy.root);
  assert.equal(record.version, legacyVersion);
  assert.deepEqual(check(copy.root), record);
  assert.deepEqual(launch(copy, ['--version']), {
    code: 0,
    stdout: `Timneh installer for ${legacyVersion}. Timneh is not installed yet.\n`,
    stderr: '',
  });
});

test('the packed package holds only the launcher, the install script and notices', { skip: process.platform === 'win32' },
  (t) => {
    const { directory, root } = packageCopy(t);
    const env = { ...process.env, npm_config_cache: join(directory, 'npm-cache'), npm_config_update_notifier: 'false' };
    const [packed] = JSON.parse(execFileSync('npm', ['pack', '--json', '--pack-destination', directory],
      { cwd: root, env, encoding: 'utf8' }));
    assert.deepEqual(packed.files.map((file) => file.path).sort(), shipped);
    assert.ok(packed.size < 32 * 1024, `packed size ${packed.size}`);
    const listed = execFileSync('tar', ['-tzf', join(directory, packed.filename)], { encoding: 'utf8' });
    assert.deepEqual(listed.trim().split('\n').map((line) => line.replace(/^package\//, '')).sort(), shipped);
    // An unfilled package cannot be packed or published.
    const empty = packageCopy(t, { filled: false });
    const refused = spawnSync('npm', ['pack', '--pack-destination', empty.directory],
      { cwd: empty.root, env, encoding: 'utf8' });
    assert.notEqual(refused.status, 0);
    assert.match(refused.stderr, /Fill the package/);
  });

test('install runs the checked install script with the options and npm network settings', (t) => {
  const copy = packageCopy(t);
  let result = launch(copy, ['install', '--skill', 'all', '--no-connect']);
  assert.equal(result.code, 0, result.stderr);
  assert.deepEqual(result.stdout.split('\n').slice(0, 2), ['install.sh --skill all --no-connect', 'proxy= ca=']);
  result = launch(copy, ['install', '--dry-run'], { npm_config_https_proxy: 'http://proxy.example.test:3128',
    npm_config_cafile: '/etc/example-ca.pem' });
  assert.equal(result.code, 0, result.stderr);
  assert.deepEqual(result.stdout.split('\n').slice(0, 2),
    ['install.sh --dry-run', 'proxy=http://proxy.example.test:3128 ca=/etc/example-ca.pem']);
  // Settings already in the environment win over npm's.
  result = launch(copy, ['install'], { HTTPS_PROXY: 'http://own.example.test:8080',
    npm_config_proxy: 'http://proxy.example.test:3128' });
  assert.match(result.stdout, /^proxy=http:\/\/own\.example\.test:8080 ca=$/m);
  writeFileSync(join(copy.root, 'release', 'install.sh'), script.replace('set -eu', 'set -eu\necho changed'));
  result = launch(copy, ['install']);
  assert.equal(result.code, 1);
  assert.match(result.stderr, /install script failed its SHA-256 check/);
  assert.doesNotMatch(result.stdout, /install\.sh/);
});

test('an unfilled package and an unsupported system install nothing', (t) => {
  let result = launch(packageCopy(t, { filled: false }), ['install']);
  assert.equal(result.code, 1);
  assert.match(result.stderr, /no release record/);
  const copy = packageCopy(t);
  result = launch(copy, ['install'], {}, ['--import',
    "data:text/javascript,Object.defineProperty(process, 'platform', { value: 'win32' })"]);
  assert.equal(result.code, 1);
  assert.match(result.stderr, /macOS on Apple silicon and on glibc Linux on arm64 or x86-64/);
  assert.equal(result.stdout, '');
  result = launch(copy, ['install'], {}, ['--import',
    "data:text/javascript,Object.defineProperty(process, 'platform', { value: 'darwin' });" +
    "Object.defineProperty(process, 'arch', { value: 'x64' })"]);
  assert.equal(result.code, 1);
  assert.match(result.stderr, /Intel Mac and Windows support is planned/);
  assert.equal(result.stdout, '');
});

test('every other command runs the installed timneh and keeps its exit code', (t) => {
  const copy = packageCopy(t);
  let result = launch(copy, ['node', 'status']);
  assert.equal(result.code, 1);
  assert.match(result.stderr, /not installed on this computer yet\. Install it with: timneh install/);
  result = launch(copy, []);
  assert.equal(result.code, 0);
  assert.match(result.stdout, /^Usage: timneh install/);
  result = launch(copy, ['--version']);
  assert.match(result.stdout, new RegExp(`Timneh installer for ${version}\\.`));

  const command = nativeStandIn(join(copy.home, '.local', 'bin'));
  result = launch(copy, ['node', 'status', '--json']);
  assert.equal(result.code, 7);
  assert.equal(result.stdout, 'native node status --json\n');
  result = launch(copy, ['install']);
  assert.equal(result.code, 0);
  assert.equal(result.stdout, `Timneh is already installed at ${command}. Update it with: timneh node update\n`);
  result = launch(copy, ['install', '--dry-run']);
  assert.match(result.stdout, /^install\.sh --dry-run$/m);

  const elsewhere = join(copy.directory, 'bin');
  nativeStandIn(elsewhere);
  rmSync(command);
  result = launch(copy, ['contacts'], { TIMNEH_INSTALL_BIN: elsewhere });
  assert.equal(result.stdout, 'native contacts\n');
  // A link back to this launcher is not an installed timneh.
  symlinkSync(join(copy.root, 'bin', 'timneh.mjs'), command);
  result = launch(copy, ['contacts']);
  assert.equal(result.code, 1);
  assert.match(result.stderr, /not installed on this computer yet/);
});

test('install downloads through curl from a loopback HTTPS server trusted by npm cafile',
  { skip: process.platform === 'win32' }, async (t) => {
    const copy = packageCopy(t);
    const key = join(copy.directory, 'key.pem');
    const cert = join(copy.directory, 'cert.pem');
    const made = spawnSync('openssl', ['req', '-x509', '-newkey', 'rsa:2048', '-nodes', '-days', '1',
      '-subj', '/CN=127.0.0.1', '-addext', 'subjectAltName=IP:127.0.0.1', '-keyout', key, '-out', cert]);
    if (made.status !== 0) return t.skip('openssl could not make a test certificate');
    const requests = [];
    const server = createServer({ key: readFileSync(key), cert: readFileSync(cert) }, (request, response) => {
      requests.push(request.url);
      if (request.url === `/releases/${version}/hello.txt`) response.end('served from the stub\n');
      else response.writeHead(404).end();
    });
    await new Promise((resolve) => server.listen(0, '127.0.0.1', resolve));
    t.after(() => server.close());
    const base = `https://127.0.0.1:${server.address().port}/releases`;
    const result = await new Promise((resolve) => {
      // Run asynchronously so the server in this process can answer.
      import('node:child_process').then(({ execFile }) => execFile(process.execPath,
        [join(copy.root, 'bin', 'timneh.mjs'), 'install', '--client-only'],
        { env: { PATH: process.env.PATH, HOME: copy.home, TIMNEH_RELEASE_BASE_URL: base, npm_config_cafile: cert },
          encoding: 'utf8', timeout: 30000 }, (error, stdout, stderr) => resolve({ error, stdout, stderr })));
    });
    if (result.error && /SSL|certificate/i.test(result.stderr)) return t.skip('this curl does not read CURL_CA_BUNDLE');
    assert.equal(result.error, null, result.stderr);
    assert.match(result.stdout, /^install\.sh --client-only$/m);
    assert.match(result.stdout, /^served from the stub$/m);
    assert.deepEqual(requests, [`/releases/${version}/hello.txt`]);
    assert.ok(!existsSync(join(copy.home, '.timneh')));
  });
