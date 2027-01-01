import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import { copyFileSync, existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import vm from 'node:vm';

const source = readFileSync(new URL('../scripts/client/Deb.js', import.meta.url), 'utf8')
    .replace(/^\s*\.(?:pragma|import)\b[^\n]*$/gm, '');
function client(pins) {
    return vm.runInNewContext(`${source}\n;command;`, { Release: { PACKAGES: pins } });
}

const distributions = ['debian:13', 'ubuntu:24.04', 'ubuntu:26.04'];
function pin(driverId, sha256 = 'a'.repeat(64)) {
    const name = driverId ? `open-audioctl-driver-${driverId}` : 'open-audioctl';
    return {
        driverId, package: name, repository: `open-audioctl/${driverId ? `driver-${driverId}` : 'daemon'}`,
        tag: 'v1.2.0', file: `${name}_1.2.0-1_amd64.deb`, version: '1.2.0-1', architecture: 'amd64', sha256, distributions,
    };
}

const base = pin('');
const sony = pin('sony');
const names = [base.package, sony.package];
const pins = [base, sony, pin('razer'), pin('technics'), pin('soundcore')];
const command = client(pins);
for (const selection of [null, [], [null], ['__proto__'], ['open-audioctl-plasma'], [sony.package, sony.package],
    [sony.package, pin('razer').package], [...names, pin('technics').package], [`${sony.package}'; id; '`]]) {
    assert.equal(command(selection, 'debian:13'), '');
}
for (const unsupported of ['ubuntu:22.04', 'debian:13\n', null, ['debian:13']]) {
    assert.equal(command(names, unsupported), '');
}
for (const release of [[], [base], [base, sony, sony], [base, { ...sony, distributions: ['ubuntu:26.04'] }]]) {
    assert.equal(client(release)(names, 'debian:13'), '');
}
for (const [field, value] of Object.entries(sony)) {
    for (const invalid of [undefined, null, [value], `${value}'; id; '`, `${value}\n`]) {
        assert.equal(client([base, { ...sony, [field]: invalid }])(names, 'debian:13'), '', field);
    }
}
for (const invalid of [
    { driverId: 'razer' }, { repository: base.repository }, { tag: 'v1.2.1' }, { architecture: 'arm64' },
    { version: '0.1.0-1' }, { file: base.file }, { sha256: 'g'.repeat(64) }, { sha256: 'a'.repeat(63) },
    { distributions: ['debian:13', 'any'] },
]) {
    assert.equal(client([base, { ...sony, ...invalid }])(names, 'debian:13'), '');
}
const unofficial = pin('another');
assert.equal(client([unofficial])([unofficial.package], 'debian:13'), '');
for (const dist of distributions) {
    for (const p of pins) {
        const script = command([p.package], dist);
        assert.ok(script, `${p.package} on ${dist}`);
        execFileSync('sh', ['-n', '-c', script]);
    }
}
console.log('Passed Debian release validation and copyable command syntax cases');

// Optional integration run: node tests/deb.mjs IMAGE DISTRIBUTION BASE.deb SONY.deb
// Only the two input archives are copied in. The image must already exist locally.
const [image, distribution, basePath, sonyPath] = process.argv.slice(2);
if (image) {
    assert.ok(distributions.includes(distribution) && basePath && sonyPath);
    const work = mkdtempSync(join(tmpdir(), 'deb-test-'));
    try {
        runContainerTests(work);
    } finally {
        rmSync(work, { recursive: true, force: true });
    }
}

function runContainerTests(work) {
    function run(input, mounts = []) {
        execFileSync('docker', ['run', '--pull=never', '--rm', '-i', '--network=none', '--read-only',
            '--cap-drop=ALL', '--security-opt=no-new-privileges', '--user', `${process.getuid()}:${process.getgid()}`,
            '--tmpfs', '/tmp', '-v', `${work}:/work`, '-w', '/work', ...mounts, image, 'sh', '-eu'],
        { input, stdio: ['pipe', 'inherit', 'inherit'] });
    }
    function tool(name, body) {
        writeFileSync(join(work, 'bin', name), `#!/bin/sh\nset -eu\n${body}\n`, { mode: 0o700 });
    }
    function fixture(name, driverId) {
        const bytes = readFileSync(join(work, `${name}.deb`));
        return pin(driverId, createHash('sha256').update(bytes).digest('hex'));
    }

    copyFileSync(basePath, join(work, 'original-base.deb'));
    copyFileSync(sonyPath, join(work, 'original-sony.deb'));
    run(`
        test "$(id -u)" != 0
        mkdir bin installed with-base no-curl
        ln -s /bin/sh no-curl/sh
        for name in base sony; do
            dpkg-deb -R "original-$name.deb" tree
            sed -i 's/^Version:.*/Version: 1.2.0-1/' tree/DEBIAN/control
            dpkg-deb --root-owner-group -Zgzip -z1 -b tree "$name.deb"
            if [ "$name" = sony ]; then
                cp tree/DEBIAN/control control
                repack() {
                    sed "s/^$1:.*/$1: $2/" control >tree/DEBIAN/control
                    dpkg-deb --root-owner-group -Zgzip -z1 -b tree "$3.deb"
                }
                repack Package open-audioctl-driver-razer wrong-name
                repack Version 1.1.0-1 wrong-version
                repack Architecture arm64 wrong-arch
                repack Depends nonexistent-audio-dependency missing-dependency
            fi
            rm -rf tree
        done
        dpkg-deb -f sony.deb | sed -e '/^Package:/a Status: install ok installed' -e 's/^Version:.*/Version: 2:1.0-1/' >installed/status
        cp /var/lib/dpkg/status with-base/status
        # Driver-only tests supply an installed base identity. Its dependencies
        # are resolved from the full archive in both base installation cases.
        dpkg-deb -f base.deb Package Version Architecture Maintainer Description |
            sed '/^Package:/a Status: install ok installed' >> with-base/status
        echo 'Dir::State::status "/work/with-base/status";' > with-base/apt.conf
    `);

    // Exercise the real package database reader, archive parser, checksums and
    // dependency resolver. Capture sudo's argv without ever requesting privileges.
    tool('sudo', `printf '%s\\n' "$@" >> "$log/sudo"
        [ "$scenario" != denied ] || exit 17`);
    for (const name of ['apt-get', 'dpkg-deb']) {
        tool(name, `echo "$*" >> "$log/${name}"; exec /usr/bin/${name} "$@"`);
    }
    tool('dpkg', `if [ "$scenario" = foreign-host ] && [ "$1" = --print-architecture ]; then echo arm64; exit; fi
        exec /usr/bin/dpkg "$@"`);
    tool('curl', `
        test "$(stat -c %a .)" = 700
        echo "$PWD" >> "$log/dirs"
        test "$1" = -q
        shift
        while [ "$#" -gt 0 ]; do
            case "$1" in
                --output) file=$2; shift ;;
                --write-out) test "$2" = '%{http_code}:%{redirect_url}'; shift ;;
                --proto) test "$2" = =https; protocol=yes; shift ;;
                --connect-timeout) test "$2" -gt 0; connect=yes; shift ;;
                --max-time) test "$2" -gt 0; time=yes; shift ;;
                --max-filesize) test "$2" -gt 0; size=yes; shift ;;
                --globoff) globoff=yes ;;
                --fail|--silent|--show-error) ;;
                --) shift; break ;;
                *) exit 64 ;;
            esac
            shift
        done
        test "$protocol$connect$time$size$globoff" = yesyesyesyesyes
        test "$#" = 1
        echo "$1" >> "$log/requests"
        case "$file" in
            ${base.file}) asset=base ;;
            ${sony.file}) asset=sony ;;
            *) exit 65 ;;
        esac
        case "$1" in
            https://github.com/*)
                case "$scenario" in
                    insecure) echo '302:http://release-assets.githubusercontent.com/x'; exit ;;
                    lookalike) echo '302:https://release-assets.githubusercontent.com.example.org/x'; exit ;;
                    userinfo) echo '302:https://objects.githubusercontent.com@example.org/x'; exit ;;
                esac
                echo '302:https://release-assets.githubusercontent.com/asset?token=a&file='"$asset"
                ;;
            https://release-assets.githubusercontent.com/*)
                if [ "$scenario" = redirect-loop ]; then echo '302:https://objects.githubusercontent.com/x'; exit; fi
                if [ "$asset" = sony ]; then
                    case "$scenario" in
                        missing) exit 22 ;;
                        truncated) echo '200:'; exit ;;
                        corrupt) echo corrupt >"$file"; echo '200:'; exit ;;
                        wrong-*|missing-dependency) asset=$scenario ;;
                    esac
                fi
                cp "/work/$asset.deb" "$file"
                echo '200:' ;;
            *) exit 66 ;;
        esac`);

    const verifiedBase = fixture('base', '');
    const verifiedSony = fixture('sony', 'sony');
    const cases = [
        ['ok'], ['base-only'], ['driver-only'], ['denied'], ['no-curl', /Install curl and ca-certificates/],
        ['no-certs', /Install curl and ca-certificates/], ['missing', /Download failed/], ['corrupt', /integrity/],
        ['truncated', /integrity/], ['foreign-host', /requires amd64/], ['wrong-os', /command requires/],
        ['insecure', /unsafe redirect/], ['userinfo', /unsafe redirect/], ['lookalike', /unsafe redirect/],
        ['redirect-loop', /asset response/], ['wrong-name', /Wrong package/], ['wrong-version', /Wrong package/],
        ['wrong-arch', /Wrong package/], ['downgrade', /downgrade/], ['missing-dependency', /resolve dependencies/],
    ];
    for (const [scenario] of cases) {
        const dir = join(work, scenario);
        if (scenario !== 'no-curl') mkdirSync(dir);
        const dist = scenario === 'wrong-os' ? distributions.find(d => d !== distribution) : distribution;
        const driver = /^(wrong-(name|version|arch)|missing-dependency)$/.test(scenario)
            ? fixture(scenario, 'sony') : verifiedSony;
        const selected = scenario === 'base-only' ? [base.package] : scenario === 'driver-only' ? [sony.package] : names;
        const script = client([verifiedBase, driver])(selected, dist);
        assert.ok(script, scenario);
        writeFileSync(join(dir, 'command'), script);
    }
    // The test transport never uses TLS. Supply only a presence marker on
    // minimal images with no certificate bundle and disable networking above.
    writeFileSync(join(work, 'certs'), '');
    run(`
        export PATH=/work/bin:/usr/bin:/bin
        for scenario in ${cases.map(([name]) => name).join(' ')}; do
            export scenario log=/work/$scenario
            if [ "$scenario" = no-certs ]; then : > certs; else echo 'offline test transport' > certs; fi
            (
                case "$scenario" in
                    no-curl) export PATH=/work/no-curl ;;
                    downgrade) export DPKG_ADMINDIR=/work/installed ;;
                    driver-only) export DPKG_ADMINDIR=/work/with-base APT_CONFIG=/work/with-base/apt.conf ;;
                esac
                sh "$log/command"
            ) >"$log/output" 2>&1 && status=0 || status=$?
            echo "$status" > "$log/status"
            if [ -e "$log/dirs" ]; then
                while read -r dir; do test ! -e "$dir" || exit 70; done < "$log/dirs"
            fi
        done
    `, ['-v', `${work}/certs:/etc/ssl/certs/ca-certificates.crt:ro`]);

    for (const [scenario, error] of cases) {
        const path = name => join(work, scenario, name);
        const read = name => readFileSync(path(name), 'utf8').trim();
        const report = `${distribution} ${scenario}: ${read('output')}`;
        const status = Number(read('status'));
        if (error) {
            assert.notEqual(status, 0, report);
            assert.match(read('output'), error, report);
            assert.ok(!existsSync(path('sudo')), report);
            assert.equal(existsSync(path('apt-get')), scenario === 'missing-dependency', report);
        } else {
            assert.equal(status, scenario === 'denied' ? 17 : 0, report);
            assert.match(read('apt-get'), /--simulate/, report);
            const selected = scenario === 'base-only' ? [base] : scenario === 'driver-only' ? [sony] : [base, sony];
            assert.deepEqual(read('sudo').split('\n'), ['apt', 'install', '--no-install-recommends',
                '--no-install-suggests', '--no-remove', ...selected.map(p => `./${p.file}`)], report);
            assert.deepEqual(read('requests').split('\n'), selected.flatMap(p => [
                `https://github.com/${p.repository}/releases/download/${p.tag}/${p.file}`,
                `https://release-assets.githubusercontent.com/asset?token=a&file=${p.driverId || 'base'}`,
            ]), report);
        }
        if (['foreign-host', 'wrong-os', 'no-curl', 'no-certs'].includes(scenario)) {
            assert.ok(!existsSync(path('requests')), report);
        }
        if (['missing', 'truncated', 'corrupt'].includes(scenario)) {
            assert.ok(!existsSync(path('dpkg-deb')), report);
        }
        if (['userinfo', 'lookalike', 'insecure', 'redirect-loop'].includes(scenario)) {
            assert.equal(read('requests').split('\n').length, scenario === 'redirect-loop' ? 2 : 1, report);
        }
    }
    console.log(`Passed ${cases.length} isolated ${distribution} package transactions`);
}
