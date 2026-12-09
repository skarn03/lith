const { spawn } = require('node:child_process');
const assert = require('node:assert/strict');
const fs = require('node:fs/promises');
const os = require('node:os');
const path = require('node:path');

async function run() {
    const windows = process.platform === 'win32';
    const base = path.resolve('dist', windows ? 'win-unpacked' : process.arch === 'arm64' ? 'mac-arm64' : 'mac');
    const host = process.argv[2] || path.join(base, windows ? 'Lith.exe' : 'Lith.app/Contents/MacOS/Lith');
    const resources = windows ? path.join(path.dirname(host), 'resources') : path.resolve(path.dirname(host), '../Resources');
    const native = path.join(resources, 'native-editor', windows ? 'lith-native.exe' : 'lith-native');
    await fs.access(host);
    await fs.access(native);
    const folder = await fs.mkdtemp(path.join(os.tmpdir(), 'lith-native-smoke-'));
    try {
        const input = path.join(folder, 'fixture.dng');
        await fs.writeFile(input, require('./raw-test-fixture.cjs')());
        const child = spawn(native, ['--smoke-render', input, folder], {
            env: { ...process.env, LITH_RAW_NODE: host },
            windowsHide: true,
        });
        const code = await new Promise((resolve, reject) => {
            const timer = setTimeout(() => { child.kill(); reject(new Error('Native render timed out')); }, 60000);
            child.once('error', error => { clearTimeout(timer); reject(error); });
            child.once('exit', result => { clearTimeout(timer); resolve(result); });
        });
        if (code !== 0) throw new Error(await fs.readFile(path.join(folder, 'error.txt'), 'utf8').catch(() => 'Native render failed'));
        assert.match(await fs.readFile(path.join(folder, 'result.txt'), 'utf8'), /Verified both full-size outputs/);
        assert.ok((await fs.stat(path.join(folder, 'Lith smoke-edited.jpg'))).size > 0);
        assert.ok((await fs.stat(path.join(folder, 'Lith smoke-edited.png'))).size > 0);
        console.log('Packaged Rust editor decoded RAW and exported JPEG and 16-bit PNG.');
    } finally {
        await fs.rm(folder, { recursive: true, force: true });
    }
}

run().catch(error => { console.error(error); process.exitCode = 1; });
