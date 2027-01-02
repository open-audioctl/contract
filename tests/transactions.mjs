import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import vm from 'node:vm';

function load(script, exports, imports) {
    const source = readFileSync(new URL('../scripts/' + script, import.meta.url), 'utf8')
        .replace(/^\s*\.(?:pragma|import)\b[^\n]*$/gm, '');
    return vm.runInNewContext(`${source}\n;({ ${exports} });`, imports, { filename: script });
}

const base = 'open-audioctl';
const driver = 'open-audioctl-driver-sony';
const version = '1.2.0-1';
const distributions = ['debian:13', 'ubuntu:24.04', 'ubuntu:26.04'];
const pins = ['', 'sony', 'razer', 'technics', 'soundcore', 'fifine'].map(driverId => {
    const name = driverId ? 'open-audioctl-driver-' + driverId : base;
    return {
        driverId, package: name, version, aurVersion: version,
        aurRevision: driverId ? 'b'.repeat(40) : 'a'.repeat(40), distributions, architecture: 'amd64',
        repository: 'open-audioctl/' + (driverId ? 'driver-' + driverId : 'daemon'),
        tag: 'v1.2.0', file: `${name}_${version}_amd64.deb`, sha256: 'ab'.repeat(32),
    };
});
const sony = Object.freeze({
    modelId: 'sony/wh-1000xm6', driverId: 'sony', transport: 'bluetooth', role: 'headset',
    state: 'missing', reason: 'base_missing',
});
const vectors = JSON.parse(readFileSync(new URL('../spec/recommendations/v1/vectors.json', import.meta.url), 'utf8'));
const variants = ['sony-bt0f12', 'razer-dongle', 'razer-full', 'technics-audio', 'soundcore-usb', 'soundcore-full', 'fifine-am8', 'fifine-boom']
    .map(id => vectors.find(vector => vector.id === id).expected[0]);
const models = [];
for (const { modelId, driverId, transport, role } of variants) {
    let model = models.find(entry => entry.modelId === modelId);
    if (!model) {
        model = { modelId, driverId, rules: [] };
        models.push(model);
    }
    model.rules.push({ transport, role });
}
const Rules = load('Recommendations.js', 'model', { Catalog: { DATA: { models } } });
function planner(packages) {
    const Release = { PACKAGES: packages };
    const Deb = load('client/Deb.js', 'command, supports', { Release });
    return load('client/Transactions.js', 'plan, installedAtTarget', { Release, Rules, Deb });
}
const { plan, installedAtTarget } = planner(pins);
const arch = Object.freeze({
    family: 'arch', distribution: 'arch', architecture: 'x86_64', git: true, makepkg: true,
    terminal: 'konsole', installed: Object.freeze({}), running: false, last: null, source: 'none',
});
const clean = plan(arch, sony);
assert.equal(clean.error, '');
assert.equal(clean.driverId, 'sony');
assert.equal(clean.source, 'aur');
assert.equal(clean.helper, undefined);
assert.deepEqual([...clean.packages], [base, driver]);
assert.ok(clean.command.startsWith("sh -c '"));
assert.ok(clean.command.includes(pins[0].aurRevision));
assert.ok(clean.command.includes(pins[1].aurRevision));
assert.ok(!clean.command.includes('paru -S'));
const baseOnly = plan(arch, null);
assert.equal(baseOnly.error, '');
assert.deepEqual([...baseOnly.packages], [base]);
assert.ok(baseOnly.command.includes(pins[0].aurRevision));
assert.ok(!baseOnly.command.includes(pins[1].aurRevision));

function rejects(result, error) {
    assert.equal(result.error, error);
    assert.equal(result.command, '');
}

const missing = { ...sony, reason: 'driver_missing' };
const installed = { ...arch, installed: { [base]: version } };
const onlySony = plan(installed, missing).command;
const fifineMissing = {
    modelId: 'fifine/bm66pro', driverId: 'fifine', transport: 'usb_hid', role: 'accessory',
    state: 'missing', reason: 'driver_missing',
};
const fifinePlan = plan(installed, fifineMissing);
assert.equal(fifinePlan.error, '');
assert.deepEqual([...fifinePlan.packages], ['open-audioctl-driver-fifine']);
assert.ok(fifinePlan.command.includes(pins.find(pin => pin.driverId === 'fifine').aurRevision));
rejects(plan({ ...installed, git: false }, missing), 'no_helper');
rejects(plan({ ...installed, makepkg: false }, missing), 'no_helper');
const manual = plan({ ...installed, git: false, makepkg: false }, missing);
rejects(manual, 'no_helper');
assert.equal(manual.source, 'manual');
assert.equal(manual.url, 'https://aur.archlinux.org/packages/open-audioctl-driver-sony');
const copy = plan({ ...installed, terminal: '' }, missing);
assert.equal(copy.terminal, '');
assert.equal(copy.command, onlySony);

const attack = '$(touch /tmp/name);\n--noconfirm';
const malicious = plan({ ...installed, terminal: attack }, {
    ...missing, displayName: attack, package: attack, command: attack, deviceKey: attack,
}, attack);
assert.equal(malicious.command, onlySony);
assert.equal(malicious.terminal, '');
for (const fields of [
    { modelId: attack }, { modelId: '__proto__' }, { driverId: 'constructor' }, { driverId: attack },
    { driverId: 'razer' }, { transport: 'usb_hid' }, { role: 'dongle' },
    { state: 'bound' }, { state: attack }, { reason: attack },
]) {
    rejects(plan(installed, { ...missing, ...fields }), 'invalid_record');
}
rejects(plan(arch, undefined), 'invalid_record');
rejects(plan({ ...arch, running: true }, sony), 'busy');
rejects(plan({ ...installed, running: true }, { ...sony, state: 'busy', reason: 'active_job' }), 'active_job');
rejects(plan({ ...arch, family: 'unsupported' }, sony), 'unsupported_system');
rejects(plan({ ...arch, distribution: 'debian:13' }, sony), 'unsupported_system');
rejects(plan({ ...arch, architecture: 'aarch64' }, sony), 'unsupported_architecture');

const current = { ...arch, installed: { [base]: version, [driver]: version } };
const legacy = { ...sony, reason: 'base_outdated' };
const bound = { ...sony, state: 'bound', reason: 'ready' };
rejects(plan(arch, missing), 'local_base');
rejects(plan(arch, legacy), 'local_base');
for (const status of ['ready', 'legacy']) {
    rejects(plan({ ...arch, status }, null), 'local_base');
}
rejects(plan(installed, sony), 'activation_required');
rejects(plan({ ...current, status: 'absent' }, null), 'activation_required');
rejects(plan(installed, legacy), 'restart_required');
rejects(plan({ ...installed, status: 'legacy' }, null), 'restart_required');
rejects(plan(current, missing), 'not_registered');
rejects(plan(current, null), 'up_to_date');
rejects(plan(current, bound), 'ready');
rejects(plan(installed, bound), 'ready');
for (const [state, reason] of [
    ['busy', 'active_job'], ['conflict', 'other_owner'], ['conflict', 'user_override'],
    ['error', 'invalid_manifest'], ['error', 'binary_unavailable'], ['error', 'access_denied'],
    ['error', 'incompatible'], ['error', 'launch_failed'], ['error', 'probe_rejected'], ['error', 'driver_crashed'],
]) {
    for (const env of [current, installed]) {
        rejects(plan(env, { ...sony, state, reason }), reason);
    }
}

const old = { ...arch, installed: { [base]: '1.1.2-1', [driver]: '1.1.2-3' } };
assert.equal(plan(old, legacy).command, clean.command);
assert.equal(plan({ ...old, status: 'legacy' }, null).command, baseOnly.command);
for (const [state, reason] of [['busy', 'active_job'], ['conflict', 'other_owner'],
    ['conflict', 'user_override'], ['error', 'access_denied'], ['error', 'probe_rejected']]) {
    rejects(plan(old, { ...sony, state, reason }), reason);
}
const oldSony = { ...arch, installed: { [base]: version, [driver]: '1.1.99-10' } };
for (const record of [bound, missing, { ...sony, state: 'error', reason: 'incompatible' }]) {
    assert.equal(plan(oldSony, record).command, onlySony);
}
for (const newer of ['1.2.0-2', '1.2.0-10', '1.10.0-1', '2.0.0-1', '1:1.0.0-1']) {
    const env = { ...arch, installed: { [base]: newer, [driver]: newer } };
    rejects(plan(env, null), 'up_to_date');
    rejects(plan(env, missing), 'not_registered');
    assert.equal(plan({ ...arch, installed: { [base]: newer } }, missing).command, onlySony);
    assert.equal(plan({ ...arch, installed: { [driver]: newer } }, sony).command, baseOnly.command);
}
for (const value of ['1.x-1', '', attack, '1.1.2-git']) {
    rejects(plan({ ...arch, installed: { [base]: value } }, missing), 'unknown_version');
}

for (const variant of variants) {
    const choice = { ...missing, ...variant };
    const result = plan(installed, choice);
    assert.equal(result.error, '');
    assert.deepEqual([...result.packages], [`open-audioctl-driver-${variant.driverId}`]);
    assert.ok(result.command.includes(pins.find(pin => pin.driverId === variant.driverId).aurRevision));
}
for (const source of ['none', 'user', 'system', 'both']) {
    assert.equal(plan({ ...installed, source }, missing).command, onlySony);
}
for (const status of ['checking', 'starting']) {
    rejects(plan({ ...arch, status }, null), 'busy');
}
rejects(plan({ ...arch, status: 'failed' }, null), 'activation_required');

const deb = { ...arch, family: 'deb', architecture: 'amd64', distribution: 'debian:13' };
for (const distribution of distributions) {
    const env = { ...deb, distribution, terminal: '' };
    for (const [inventory, record, expected] of [
        [arch, sony, [base, driver]], [arch, null, [base]], [old, legacy, [base, driver]],
        [installed, missing, [driver]], [oldSony, bound, [driver]],
        [{ installed: { [base]: '1.1.2-1', [driver]: '1.2.0-10' } }, legacy, [base]],
    ]) {
        const result = plan({ ...env, installed: inventory.installed }, record);
        assert.equal(result.error, '');
        assert.equal(result.source, 'github');
        assert.equal(result.helper, undefined);
        assert.equal(result.terminal, '');
        assert.deepEqual([...result.packages], expected);
        assert.ok(result.command.includes(distribution));
        for (const pin of pins) {
            assert.equal(result.command.includes(pin.file), expected.includes(pin.package));
        }
    }
}
rejects(plan({ ...deb, architecture: 'arm64' }, sony), 'unsupported_architecture');
for (const distribution of ['ubuntu:22.04', 'debian:12', 'mint:22', attack]) {
    rejects(plan({ ...deb, distribution }, sony), 'unsupported_system');
}
const [basePin, sonyPin] = pins;
for (const subset of [undefined, [], [basePin], [sonyPin], [basePin, null], [basePin, sonyPin, sonyPin],
    [basePin, { ...sonyPin, distributions: ['ubuntu:24.04'] }],
    [basePin, { ...sonyPin, sha256: 'bad' }], [basePin, { ...sonyPin, architecture: 'arm64' }],
    [basePin, { ...sonyPin, package: attack }], [basePin, { ...sonyPin, repository: attack }],
    [basePin, { ...sonyPin, file: attack }], [basePin, { ...sonyPin, version: attack }],
]) {
    const rejected = planner(subset).plan(deb, sony);
    rejects(rejected, 'missing_pin');
    assert.deepEqual([...rejected.packages], []);
}
rejects(planner([basePin]).plan(arch, sony), 'missing_pin');
rejects(planner([basePin, { ...sonyPin, package: attack }]).plan(arch, sony), 'missing_pin');
rejects(planner([basePin, { ...sonyPin, aurRevision: 'main' }]).plan(arch, sony), 'missing_pin');
rejects(planner([basePin, { ...sonyPin, aurRevision: 'x'.repeat(40) }]).plan(arch, sony), 'missing_pin');
rejects(planner([basePin, { ...sonyPin, aurVersion: '1.2.0' }]).plan(arch, sony), 'missing_pin');
rejects(planner([basePin, sonyPin, { ...sonyPin, aurRevision: 'c'.repeat(40) }]).plan(arch, sony), 'missing_pin');
const split = planner([basePin, { ...sonyPin, distributions: ['debian:13'] },
    { ...sonyPin, distributions: ['ubuntu:24.04', 'ubuntu:26.04'] }]);
assert.equal(split.plan(arch, sony).command, clean.command);
assert.equal(split.plan(deb, sony).error, '');

// A successful subprocess can leave an older package in place.
for (const env of [deb, arch]) {
    for (const [value, expected] of [[undefined, false], ['1.1.2-1', false], [attack, false],
        ['1.2.0-1', true], ['1.10.0-2', true]]) {
        const inventory = { ...env, installed: { [base]: version, [driver]: value } };
        assert.equal(installedAtTarget(inventory, base), true);
        assert.equal(installedAtTarget(inventory, driver), expected);
        assert.equal(planner([basePin]).installedAtTarget(inventory, driver), false);
    }
    const fake = { ...sonyPin, package: 'other' };
    assert.equal(planner([fake]).installedAtTarget({ ...env, installed: { other: version } }, 'other'), false);
    assert.equal(installedAtTarget({ ...env, architecture: 'arm64', installed: current.installed }, base), false);
}
assert.equal(installedAtTarget({ ...current, family: 'unsupported' }, base), false);
console.log('Passed transaction tests for AUR, Debian and Ubuntu, version deltas and service diagnostics');