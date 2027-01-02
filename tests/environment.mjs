import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import { readFileSync } from 'node:fs';
import vm from 'node:vm';

const source = readFileSync(new URL('../scripts/client/Environment.js', import.meta.url), 'utf8');
const { inspectCommand, parse } = vm.runInNewContext(
    source.replace(/^\.pragma library$/m, '') + '\n;({ inspectCommand, parse });'
);
const plain = value => JSON.parse(JSON.stringify(value));
const empty = {
    family: 'unsupported', distribution: '', architecture: '', git: false, makepkg: false,
    terminal: '', installed: {}, running: false, last: null, source: 'none',
};
assert.deepEqual(plain(parse('')), empty);
assert.deepEqual(plain(parse(null)), empty);
assert.deepEqual(plain(parse('x'.repeat(8193))), empty);
assert.deepEqual(plain(parse([
    'environment\t1', 'platform\tdeb\tdebian:13\tamd64', 'git\t1', 'makepkg\t1',
    'terminal\tkonsole', 'installed\topen-audioctl\t2:1.2.0~rc1-1',
    'installed\topen-audioctl-driver-sony\t1.2.0-1', 'running\t1',
    'last\tsony\t0\t1798761600', 'source\tboth',
].join('\n'))), {
    ...empty, family: 'deb', distribution: 'debian:13', architecture: 'amd64', git: true, makepkg: true,
    terminal: 'konsole', installed: { 'open-audioctl': '2:1.2.0~rc1-1', 'open-audioctl-driver-sony': '1.2.0-1' },
    running: true, last: { driverId: 'sony', code: 0, time: 1798761600 }, source: 'both',
});
assert.deepEqual(plain(parse('environment\t1\nlast\tbase\t130\t1798761600')).last,
    { driverId: 'base', code: 130, time: 1798761600 });
for (const result of ['evil\t0\t123', 'sony\t-1\t123', 'sony\t256\t123',
    'sony\t0\t123\textra', 'sony\t0\t9007199254740992', 'sony\t0\t0']) {
    assert.equal(parse('environment\t1\nlast\t' + result).last, null, result);
}
assert.deepEqual(plain(parse([
    'environment\t1', 'platform\tdeb\tdebian:13\tamd64;sudo', 'terminal\tsh',
    'installed\tconstructor\t1', 'installed\topen-audioctl\t1;sudo', 'source\t/path',
    'command\tsudo something',
].join('\n'))), empty);

const images = [
    ['oac12-debian-kde:13', 'deb', 'debian:13', 'amd64', 'konsole'],
    ['oac12-kubuntu:26.04', 'deb', 'ubuntu:26.04', 'amd64', 'konsole'],
    ['ubuntu:24.04', 'deb', 'ubuntu:24.04', 'amd64', ''],
    ['oac12-arch-build:baseline', 'arch', 'arch', 'x86_64', ''],
    ['oac12-arch-clean:baseline', 'arch', 'arch', 'x86_64', ''],
];

function runContainer(image, script, flags = []) {
    const result = spawnSync('docker', ['run', '--rm', '-i', '--network=none', ...flags,
        '--entrypoint', '/bin/sh', image, '-s'], { input: script, encoding: 'utf8', timeout: 15000 });
    assert.equal(result.error, undefined, image);
    assert.equal(result.status, 0, `${image}: ${result.stderr}`);
    return plain(parse(result.stdout));
}

if (process.argv.includes('--docker')) {
    for (const [image, family, distribution, architecture, expectedTerminal] of images) {
        const environment = runContainer(image, inspectCommand);
        assert.equal(environment.family, family, image);
        assert.equal(environment.distribution, distribution, image);
        assert.equal(environment.architecture, architecture, image);
        if (expectedTerminal) assert.equal(environment.terminal, expectedTerminal, image);
        assert.equal(environment.running, false, image);
        assert.equal(environment.last, null, image);
        console.log(image, JSON.stringify(environment));
    }

    const state = runContainer('oac12-debian-kde:13', `
set -eu
export HOME=/tmp/user XDG_RUNTIME_DIR=/tmp/runtime XDG_DATA_HOME=/tmp/user-data XDG_DATA_DIRS=/tmp/system-data:/usr/share
export PATH=/tmp/helpers:$PATH
mkdir -p /tmp/helpers "$XDG_RUNTIME_DIR/open-audioctl-install" \\
    "$XDG_DATA_HOME/plasma/plasmoids/io.github.open_audioctl.plasma" \\
    /tmp/system-data/plasma/plasmoids/io.github.open_audioctl.plasma
touch "$XDG_DATA_HOME/plasma/plasmoids/io.github.open_audioctl.plasma/metadata.json" \\
    /tmp/system-data/plasma/plasmoids/io.github.open_audioctl.plasma/metadata.json
for tool in git makepkg; do
    printf '#!/bin/sh\\nexit 99\\n' > "/tmp/helpers/$tool"
    chmod +x "/tmp/helpers/$tool"
done
cd "$XDG_RUNTIME_DIR/open-audioctl-install"
printf 'base\\t130\\t1798761600\\n' > result
(
    flock -n 9
    ${inspectCommand}
) 9>lock
`);
    assert.equal(state.source, 'both');
    assert.equal(state.git, true);
    assert.equal(state.makepkg, true);
    assert.equal(state.running, true);
    assert.deepEqual(state.last, { driverId: 'base', code: 130, time: 1798761600 });

    const derivative = runContainer('oac12-arch-clean:baseline', `
rm -f /etc/os-release
printf 'ID=localtest\\nID_LIKE="unknown arch"\\nVERSION_ID=7\\n' > /etc/os-release
${inspectCommand}
`, ['--user', '0:0']);
    assert.equal(derivative.family, 'arch');
    assert.equal(derivative.distribution, 'arch');

    const immutable = runContainer('oac12-arch-clean:baseline', inspectCommand, ['--read-only']);
    assert.equal(immutable.family, 'unsupported');
    assert.equal(immutable.architecture, 'x86_64');
}
const packagesOption = process.argv.indexOf('--packages');
if (packagesOption !== -1) {
    const directory = process.argv[packagesOption + 1];
    assert.ok(directory?.startsWith('/'), '--packages requires an absolute fixture directory');
    const flags = ['--user', '0:0', '--mount', `type=bind,source=${directory},target=/fixtures,readonly`];
    const expected = { 'open-audioctl': '1.1.2-1', 'open-audioctl-driver-sony': '1.1.2-1' };
    for (const [image, family] of images) {
        const setup = family === 'arch'
            ? 'pacman -U --noconfirm -dd --dbonly /fixtures/open-audioctl-1.1.2-1-x86_64.pkg.tar.zst /fixtures/open-audioctl-driver-sony-1.1.2-1-x86_64.pkg.tar.zst'
            // The minimal Ubuntu image omits runtime dependencies. The fixture exercises dpkg metadata only.
            : 'dpkg --force-depends -i /fixtures/open-audioctl_1.1.2-1_amd64.deb /fixtures/open-audioctl-driver-sony_1.1.2-1_amd64.deb';
        const environment = runContainer(image, `(${setup}) >&2 || exit 1\n${inspectCommand}`, flags);
        assert.deepEqual(environment.installed, expected, image);
    }
}

console.log('Environment fixtures passed');
