import assert from 'node:assert/strict';
import { execFileSync, spawn } from 'node:child_process';
import { once } from 'node:events';
import { mkdtempSync, readFileSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import vm from 'node:vm';

const source = readFileSync(new URL('../scripts/client/Terminal.js', import.meta.url), 'utf8')
    .replace(/^\.(?:import|pragma).*$/gm, '');
const api = vm.runInNewContext(source + '\n;({launch, shellCommand, transaction})', {
    Release: { PACKAGES: [{ driverId: 'sony' }, { driverId: '' }] },
});
const dir = mkdtempSync(join(tmpdir(), 'open-audioctl-lock-'));
const env = { PATH: '/usr/bin:/bin', XDG_RUNTIME_DIR: dir };
const marker = join(dir, 'open-audioctl-install', 'result');
const plan = { driverId: 'sony', terminal: 'konsole', command: 'echo acquired; read -r gate; test "$gate" = proceed' };
try {
    const [terminal, ...argv] = api.launch(plan);
    assert.equal(terminal, 'konsole');
    assert.deepEqual(argv.slice(0, 4), ['--separate', '-e', 'sh', '-c']);
    assert.equal(api.launch({ ...plan, terminal: 'konsole; exit 0' }).length, 0);
    assert.equal(api.launch({ ...plan, driverId: 'sony; exit 0' }).length, 0);
    const hostile = '" $(exit 81) ; \' `false`\nend';
    assert.equal(execFileSync('sh', ['-c', api.shellCommand(['printf', '%s', hostile])], { env, encoding: 'utf8' }), hostile);
    const child = spawn('sh', ['-c', api.transaction(plan)], { env });
    const finished = once(child, 'close');
    const [line] = await once(child.stdout, 'data');
    assert.equal(line.toString().trim(), 'acquired');
    assert.throws(() => execFileSync('sh', ['-c', api.transaction({ ...plan, command: 'true' })], { env, stdio: 'pipe' }),
        error => error.status === 75);
    child.stdin.end('proceed\n');
    assert.equal((await finished)[0], 0);
    assert.match(readFileSync(marker, 'utf8'), /^sony\t0\t[0-9]+\n$/);
    for (const code of [1, 42, 130]) {
        assert.throws(() => execFileSync('sh', ['-c', api.transaction({ ...plan, command: `exit ${code}` })], { env }),
            error => error.status === code);
        assert.equal(readFileSync(marker, 'utf8').split('\t')[1], String(code));
    }
    console.log('Verified concurrent lock, literal arguments, completion and cancellation');
} finally {
    rmSync(dir, { recursive: true, force: true });
}
