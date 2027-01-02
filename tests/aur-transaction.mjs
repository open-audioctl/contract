import assert from 'node:assert/strict';
import { chmodSync, mkdirSync, mkdtempSync, readFileSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { spawnSync } from 'node:child_process';
import vm from 'node:vm';

function load(script, imports) {
    const source = readFileSync(new URL('../scripts/' + script, import.meta.url), 'utf8')
        .replace(/^\s*\.(?:pragma|import)\b[^\n]*$/gm, '');
    return vm.runInNewContext(`${source}\n;({ plan, installedAtTarget });`, imports, { filename: script });
}

const base = 'open-audioctl';
const driver = 'open-audioctl-driver-sony';
const revisions = { [base]: 'a'.repeat(40), [driver]: 'b'.repeat(40) };
const pins = [base, driver].map((name, index) => ({
    driverId: index ? 'sony' : '', package: name, version: '1.2.0-1', aurVersion: '1.2.0-1',
    aurRevision: revisions[name], distributions: ['debian:13'], architecture: 'amd64',
    repository: 'open-audioctl/' + (index ? 'driver-sony' : 'daemon'),
    tag: 'v1.2.0', file: `${name}_1.2.0-1_amd64.deb`, sha256: 'ab'.repeat(32),
}));
const Rules = { model: () => ({ driverId: 'sony', rules: [{ transport: 'bluetooth', role: 'headset' }] }) };
const Deb = { supports: distribution => ['debian:13', 'ubuntu:24.04', 'ubuntu:26.04'].includes(distribution), command: () => '' };
const { plan, installedAtTarget } = load('client/Transactions.js', { Release: { PACKAGES: pins }, Rules, Deb });
const environment = {
    family: 'arch', distribution: 'arch', architecture: 'x86_64', git: true, makepkg: true,
    // Legacy fields let the before-fix run reach, but never execute, the mutable helper command.
    paru: true, yay: true,
    terminal: 'konsole', installed: {}, running: false, status: 'absent', last: null, source: 'none',
};
const record = {
    modelId: 'sony/wh-1000xm6', driverId: 'sony', transport: 'bluetooth', role: 'headset',
    state: 'missing', reason: 'base_missing',
};
const transaction = plan(environment, record);
assert.equal(transaction.error, '');
assert.deepEqual([...transaction.packages], [base, driver]);
assert.equal(transaction.helper, undefined);
for (const revision of Object.values(revisions)) assert.ok(transaction.command.includes(revision));
assert.ok(transaction.command.startsWith("sh -c '"), 'AUR recipes must be pinned before any shell execution');

const root = mkdtempSync(join(tmpdir(), 'open-audioctl-aur-transaction-'));
const bin = join(root, 'bin');
const log = join(root, 'calls.log');
writeFileSync(log, '');
const git = join(bin, 'git');
const makepkg = join(bin, 'makepkg');
mkdirSync(bin);
const gitScript = `#!/usr/bin/env node
const fs = require('node:fs');
const path = require('node:path');
const args = process.argv.slice(2);
fs.appendFileSync(process.env.FAKE_LOG, 'git ' + args.join(' ') + '\\n');
function metadata(directory, name) {
    const key = name.includes('-sony') ? 'FAKE_SONY_VERSION' : 'FAKE_BASE_VERSION';
    const value = process.env[key] || '1.2.0-1';
    const split = value.lastIndexOf('-');
    const pkgver = value.slice(0, split);
    const pkgrel = value.slice(split + 1);
    fs.writeFileSync(path.join(directory, '.SRCINFO'), 'pkgbase = ' + name + '\\n\\tpkgver = ' + pkgver + '\\n\\tpkgrel = ' + pkgrel + '\\n');
}
if (args[0] === 'clone') {
    const directory = args.at(-1);
    const name = path.basename(args.at(-2), '.git');
    fs.mkdirSync(directory, { recursive: true });
    metadata(directory, name);
} else if (args[0] === '-C' && args[2] === 'checkout') {
    fs.writeFileSync(path.join(args[1], '.revision'), args.at(-1));
} else if (args[0] === '-C' && args[2] === 'rev-parse') {
    process.stdout.write(fs.readFileSync(path.join(args[1], '.revision'), 'utf8') + '\\n');
} else {
    process.exit(64);
}
`;
writeFileSync(git, gitScript);
writeFileSync(makepkg, `#!/usr/bin/env node\nconst fs = require('node:fs');\nfs.appendFileSync(process.env.FAKE_LOG, 'makepkg ' + require('node:path').basename(process.cwd()) + '\\n');\n`);
chmodSync(git, 0o755);
chmodSync(makepkg, 0o755);
const env = {
    ...process.env, PATH: bin + ':' + process.env.PATH, FAKE_LOG: log,
    FAKE_BASE_VERSION: '1.2.0-1', FAKE_SONY_VERSION: '1.2.0-1',
};

writeFileSync(log, '');
let result = spawnSync('sh', ['-c', transaction.command], { env, encoding: 'utf8' });
assert.equal(result.status, 0, result.stderr);
let calls = readFileSync(log, 'utf8');
assert.ok(calls.includes(revisions[base]));
assert.ok(calls.includes(revisions[driver]));
assert.deepEqual(calls.split('\n').filter(line => line.startsWith('makepkg ')), [
    'makepkg ' + base, 'makepkg ' + driver,
]);

writeFileSync(log, '');
result = spawnSync('sh', ['-c', transaction.command], {
    env: { ...env, FAKE_SONY_VERSION: '9.9.9-1' }, encoding: 'utf8',
});
assert.notEqual(result.status, 0);
calls = readFileSync(log, 'utf8');
assert.ok(!calls.includes('makepkg '), 'no PKGBUILD may run when any pinned AUR version differs');

assert.equal(plan({ ...environment, git: false }, record).error, 'no_helper');
assert.equal(plan({ ...environment, makepkg: false }, record).error, 'no_helper');
const mixed = pins.map(pin => pin.package === driver ? { ...pin, version: '1.0.0-1', aurVersion: '1.0.0-13' } : pin);
const mixedPlanner = load('client/Transactions.js', { Release: { PACKAGES: mixed }, Rules, Deb });
assert.equal(mixedPlanner.installedAtTarget({ ...environment, installed: { [driver]: '1.0.0-13' } }, driver), true);
assert.equal(mixedPlanner.installedAtTarget({ ...environment, installed: { [driver]: '1.0.0-1' } }, driver), false);
for (const bad of [{ aurRevision: 'main' }, { aurRevision: 'x'.repeat(40) }, { aurVersion: '1.2.0' }]) {
    const invalid = pins.map(pin => pin.package === driver ? { ...pin, ...bad } : pin);
    assert.equal(load('client/Transactions.js', { Release: { PACKAGES: invalid }, Rules, Deb }).plan(environment, record).error, 'missing_pin');
}
console.log('Passed pinned AUR transaction execution, all-before-build validation and mixed channel versions');
