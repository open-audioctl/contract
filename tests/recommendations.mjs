import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import vm from 'node:vm';

const catalogPath = process.argv[2];
assert.ok(catalogPath, 'Usage: node contract/tests/recommendations.mjs <generated-Catalog.js>');

function loadScript(path) {
    return readFileSync(path, 'utf8').replace(/^\s*\.(?:pragma|import)\b[^\n]*$/gm, '');
}

// The QML directives load the catalog in its own namespace. Mirror that in Node.
const catalog = vm.runInNewContext(`${loadScript(catalogPath)}\n;DATA;`);
const source = loadScript(new URL('../scripts/Recommendations.js', import.meta.url));
function loadMatcher(data) {
    return vm.runInNewContext(`${source}\n;({ identify, suggest, bluetoothCandidates, model });`,
        { Catalog: { DATA: data } });
}
const recommendations = loadMatcher(catalog);

function plain(value) {
    return JSON.parse(JSON.stringify(value));
}

const vectors = JSON.parse(readFileSync(new URL('../spec/recommendations/v1/vectors.json', import.meta.url), 'utf8'));
assert.ok(vectors.length > 0);
for (const vector of vectors) {
    const before = JSON.stringify(vector.candidates);
    assert.deepEqual(plain(recommendations.suggest(vector.candidates)), vector.expected, vector.id);
    assert.deepEqual(plain(recommendations.suggest([...vector.candidates].reverse())), vector.expected, `${vector.id} reversed`);
    assert.equal(JSON.stringify(vector.candidates), before, `${vector.id} mutated its input`);
    if (vector.candidates.length === 1) {
        const result = recommendations.identify(vector.candidates[0].transport);
        assert.deepEqual(plain(result), vector.expected[0] ?? null, `${vector.id} direct match`);
    }
}

for (const entry of catalog.models) {
    assert.deepEqual(plain(recommendations.model(entry.modelId)), plain(entry));
}
assert.equal(recommendations.model('missing/model'), null);
assert.equal(recommendations.identify({ kind: 'unknown_transport' }), null);

const usb = loadMatcher({ models: [
    { modelId: 'example/am8', driverId: 'example', rules: [
        { transport: 'usb_control', role: 'microphone', vid: 0x3142, pid: 0xa008, interfaceNumber: 0 },
    ] },
    { modelId: 'example/boom', driverId: 'example', rules: [
        { transport: 'usb_hid', role: 'accessory', vid: 0x3142, pid: 0x66, interfaceNumber: 1, usagePage: 12 },
    ] },
] });
const microphone = { kind: 'usb_control', vid: 0x3142, pid: 0xa008, interfaceNumber: 0, sysfsPort: '10-3' };
const boom = { kind: 'usb_hid', vid: 0x3142, pid: 0x66, interfaceNumber: 1, sysfsPort: '10-4', usagePages: [12] };
const microphoneMatch = { modelId: 'example/am8', driverId: 'example', transport: 'usb_control', role: 'microphone' };
const boomMatch = { modelId: 'example/boom', driverId: 'example', transport: 'usb_hid', role: 'accessory' };
assert.deepEqual(plain(usb.identify(microphone)), microphoneMatch);
assert.deepEqual(plain(usb.identify(boom)), boomMatch);
assert.deepEqual(plain(usb.identify({ ...boom, usagePages: [] })), boomMatch);
assert.equal(usb.identify({ ...boom, usagePages: [0xff00] }), null);
assert.equal(usb.identify({ ...microphone, interfaceNumber: 1 }), null);
assert.equal(usb.identify({ ...microphone, sysfsPort: '' }), null);
assert.deepEqual(plain(usb.suggest([
    { endpointId: 'mic', transport: microphone }, { endpointId: 'boom', transport: boom },
])), [boomMatch]);

// Deliberately overlapping local rules exercise cases the official catalog may never produce.
const overlapping = loadMatcher({ models: [
    { modelId: 'example/a', driverId: 'example', rules: [
        { transport: 'usb_hid', role: 'dongle', vid: 1, pid: 1 },
    ] },
    { modelId: 'other/b', driverId: 'other', rules: [
        { transport: 'usb_hid', role: 'dongle', vid: 1, pid: 1, interfaceNumber: 3 },
    ] },
] });
const ambiguous = { transport: { kind: 'usb_hid', vid: 1, pid: 1, sysfsPort: '1-1', interfaceNumber: 3 } };
const sibling = { transport: { ...ambiguous.transport, interfaceNumber: 4 } };
const otherPort = { transport: { ...sibling.transport, sysfsPort: '1-2' } };
assert.equal(overlapping.identify(ambiguous.transport), null);
assert.deepEqual(plain(overlapping.suggest([ambiguous, sibling])), []);
assert.deepEqual(plain(overlapping.suggest([sibling, ambiguous, otherPort])), [
    { modelId: 'example/a', driverId: 'example', transport: 'usb_hid', role: 'dongle' },
]);

const signature = 'a{oa{sa{sv}}}';
const originalName = '  Example Headset  ';
const audioUuid = '0000110B-0000-1000-8000-00805F9B34FB';
const address = '10:20:30:40:50:60';
const devicePath = '/org/bluez/hci0/dev_10_20_30_40_50_60';
const modalias = 'bluetooth:v0123p4567d89AB';
const qt = (type, value) => ({ type, value });
const busctl = (type, data) => ({ type, data });
const expected = [{
    endpointId: 'bt:0',
    transport: {
        kind: 'bluetooth', name: originalName, modalias, uuids: [audioUuid],
        connected: true, blocked: false,
    },
}];

const qtReply = { isError: false, value: qt(signature, {
    '/org/bluez/hci0': { 'org.bluez.Adapter1': { Address: qt('s', address) } },
    [devicePath]: qt('a{sa{sv}}', {
        'org.bluez.Device1': qt('a{sv}', {
            Address: qt('v', qt('s', address)),
            Alias: qt('v', qt('s', 'A different headset')),
            Name: qt('v', qt('s', originalName)),
            Modalias: qt('v', qt('s', modalias)),
            UUIDs: qt('v', qt('as', [qt('s', audioUuid)])),
            Connected: qt('v', qt('b', true)),
            Blocked: qt('v', qt('b', false)),
        }),
    }),
}) };
const busctlReply = busctl(signature, [{
    [devicePath]: {
        'org.bluez.Device1': {
            Address: busctl('s', address),
            Alias: busctl('s', 'A different headset'),
            Name: busctl('s', originalName),
            Modalias: busctl('s', modalias),
            UUIDs: busctl('as', [audioUuid]),
            Connected: busctl('b', true),
            Blocked: busctl('b', false),
        },
        'org.bluez.Battery1': { Percentage: busctl('y', 80) },
    },
}]);

for (const reply of [qtReply, qtReply.value, busctlReply, JSON.stringify(busctlReply)]) {
    assert.deepEqual(plain(recommendations.bluetoothCandidates(reply)), expected);
}

const aliasOnly = {
    [devicePath]: { 'org.bluez.Device1': { Alias: originalName, Connected: true, Blocked: false } },
};
assert.deepEqual(plain(recommendations.bluetoothCandidates(aliasOnly)), [{
    endpointId: 'bt:0', transport: { kind: 'bluetooth', uuids: [], connected: true, blocked: false },
}]);
assert.deepEqual(plain(recommendations.bluetoothCandidates({ isError: true, value: aliasOnly })), []);
assert.deepEqual(plain(recommendations.bluetoothCandidates('invalid JSON')), []);

console.log(`Passed ${vectors.length} recommendation vectors, catalog lookups and BlueZ reply tests`);
