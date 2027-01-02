import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import vm from 'node:vm';

const source = readFileSync(new URL('../scripts/client/Hid.js', import.meta.url), 'utf8')
    .replace(/^\s*\.(?:pragma|import)\b[^\n]*$/gm, '');
const hid = vm.runInNewContext(`${source}\n;({ candidates, command });`);
const candidates = value => JSON.parse(JSON.stringify(hid.candidates(value)));
assert.match(hid.command, /bInterfaceClass/);
assert.match(hid.command, /bInterfaceSubClass/);
assert.doesNotMatch(hid.command, /\/dev\/hidraw/);

const actual = candidates([
    '00003142:00000066 3142 0066 01 10-4',
    'control 3142 a008 00 10-3',
].join('\n'));
assert.deepEqual(actual, [
    {
        endpointId: 'usb:10-4:01',
        transport: { kind: 'usb_hid', vid: 0x3142, pid: 0x66, interfaceNumber: 1, sysfsPort: '10-4' },
    },
    {
        endpointId: 'usb:10-3:00',
        transport: { kind: 'usb_control', vid: 0x3142, pid: 0xa008, interfaceNumber: 0, sysfsPort: '10-3' },
    },
]);
assert.deepEqual(candidates('control 3142 a008 01 10-3'), [{
    endpointId: 'usb:10-3:01',
    transport: { kind: 'usb_control', vid: 0x3142, pid: 0xa008, interfaceNumber: 1, sysfsPort: '10-3' },
}]);
assert.deepEqual(candidates('control 3142 a008 00'), []);
assert.deepEqual(candidates('control 3142 a008 00 10-3 extra'), []);
assert.deepEqual(candidates('control 3142 a008 00 relative'), []);
assert.deepEqual(candidates('00003142:00000066 3142 0067 01 10-4'), []);
assert.deepEqual(candidates('x'.repeat(16385)), []);
console.log('Passed bounded HID and UAC control discovery parser tests');
