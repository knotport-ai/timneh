#!/usr/bin/env node
// Copies a staged release's install.sh into this package and records its
// SHA-256, after checking it against the release manifest and the package
// version: package 0.1.0 pins release v0.1.0.
//
//   node scripts/fill-release.mjs RELEASE_DIRECTORY
//   node scripts/fill-release.mjs --check   (run before npm pack: refuses an unfilled package)
import { createHash } from 'node:crypto';
import { chmodSync, mkdirSync, readFileSync, renameSync, writeFileSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';

const root = dirname(dirname(fileURLToPath(import.meta.url)));
const semver = /^(0|[1-9]\d*)\.(0|[1-9]\d*)\.(0|[1-9]\d*)(?:-[0-9A-Za-z.-]+)?$/;

// Keep already staged and filled packages for the legacy release usable.
function matchesRelease(packageVersion, releaseVersion) {
  return releaseVersion === `v${packageVersion}` || releaseVersion === `native-v${packageVersion}`;
}

export function fill(releaseDirectory, packageRoot = root) {
  const { version } = JSON.parse(readFileSync(join(packageRoot, 'package.json'), 'utf8'));
  if (!semver.test(version)) throw Error('The package version is not a release version.');
  const manifest = JSON.parse(readFileSync(join(releaseDirectory, 'manifest.json'), 'utf8'));
  if (manifest.schema !== 1 || manifest.product !== 'timneh') throw Error('This is not a Timneh release manifest.');
  if (!matchesRelease(version, manifest.version)) {
    throw Error(`The package version ${version} does not pin release ${manifest.version}.`);
  }
  const installer = manifest.installer;
  if (installer?.name !== 'install.sh') throw Error('The manifest does not list install.sh.');
  const script = readFileSync(join(releaseDirectory, 'install.sh'));
  const digest = createHash('sha256').update(script).digest('hex');
  if (digest !== installer.sha256 || script.length !== installer.size) {
    throw Error('install.sh differs from the release manifest.');
  }
  if (!script.toString('utf8').includes(`version=${manifest.version}\n`)) {
    throw Error('install.sh does not install the manifest version.');
  }
  const record = { version: manifest.version, base: manifest.base, installer: { name: 'install.sh',
    size: script.length, sha256: digest } };
  const folder = join(packageRoot, 'release');
  mkdirSync(folder, { recursive: true });
  for (const [file, data] of [['install.sh', script], ['release.json', JSON.stringify(record, null, 2) + '\n']]) {
    const pending = join(folder, `.${file}.pending`);
    writeFileSync(pending, data);
    chmodSync(pending, file === 'install.sh' ? 0o755 : 0o644);
    renameSync(pending, join(folder, file));
  }
  return record;
}

// The filled record and script agree with each other and with the package version.
export function check(packageRoot = root) {
  const { version } = JSON.parse(readFileSync(join(packageRoot, 'package.json'), 'utf8'));
  let record;
  let script;
  try {
    record = JSON.parse(readFileSync(join(packageRoot, 'release', 'release.json'), 'utf8'));
    script = readFileSync(join(packageRoot, 'release', 'install.sh'));
  } catch {
    throw Error('Fill the package from a staged release first: node scripts/fill-release.mjs RELEASE_DIRECTORY');
  }
  if (!matchesRelease(version, record.version) ||
      createHash('sha256').update(script).digest('hex') !== record.installer?.sha256) {
    throw Error('The filled release does not match this package. Fill it again.');
  }
  return record;
}

if (process.argv[1] === fileURLToPath(import.meta.url)) {
  if (process.argv[2] === '--check' && process.argv.length === 3) {
    try {
      check();
    } catch (error) {
      process.stderr.write(`${error.message}\n`);
      process.exit(1);
    }
    process.exit(0);
  }
  if (process.argv.length !== 3) {
    process.stderr.write('Usage: node scripts/fill-release.mjs RELEASE_DIRECTORY\n');
    process.exit(2);
  }
  try {
    const record = fill(process.argv[2]);
    process.stdout.write(`Filled ${record.version}: install.sh ${record.installer.sha256}\n`);
  } catch (error) {
    process.stderr.write(`${error.message}\n`);
    process.exit(1);
  }
}
