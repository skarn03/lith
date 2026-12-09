const fs = require('node:fs/promises');
const path = require('node:path');
const { pathToFileURL } = require('node:url');

async function develop() {
    const [root, source, target, params, half] = process.argv.slice(2);
    const { PNG } = require(path.join(root, 'pngjs'));
    const library = path.dirname(require.resolve(path.join(root, 'libraw-wasm')));
    const { default: initialize } = await import(pathToFileURL(path.join(library, 'libraw.js')));
    const module = await initialize({ wasmBinary: await fs.readFile(path.join(library, 'libraw.wasm')) });
    const raw = JSON.parse(params);
    const original = new Uint8Array(await fs.readFile(source));
    let decoder = new module.LibRaw();
    try {
        decoder.open(original, { useCameraWb: true });
        const metadata = decoder.metadata(true);
        if (!metadata.width || !metadata.height || metadata.width * metadata.height > 100_000_000) {
            throw new Error('Unsupported RAW dimensions');
        }
        const options = {
            useCameraWb: raw.wb === 'camera', useAutoWb: raw.wb === 'auto',
            outputColor: 1, outputBps: 16, userQual: 3, halfSize: half === '1',
            noAutoBright: true, highlight: raw.highlight, expCorrec: true,
            expShift: 2 ** raw.exposure, expPreser: 1,
        };
        if (raw.wb === 'custom') {
            const data = metadata.color_data;
            const base = data?.cam_mul?.slice(0, 3).every(v => v > 0) ? data.cam_mul : data?.pre_mul;
            if (!base?.slice(0, 3).every(v => v > 0)) throw new Error('Custom white balance is unavailable for this file');
            const green = 2 ** (-raw.tint / 150);
            options.userMul = [base[0] * 2 ** (raw.temperature / 100), base[1] * green,
                base[2] * 2 ** (-raw.temperature / 100), (base[3] || base[1]) * green];
        }
        decoder.delete();
        decoder = new module.LibRaw();
        decoder.open(original, options);
        const image = decoder.imageData();
        if (!image || image.bits !== 16 || image.colors !== 3) throw new Error('LibRaw did not return 16-bit RGB');
        await fs.writeFile(target, PNG.sync.write(image, { bitDepth: 16, inputColorType: 2, colorType: 2, inputHasAlpha: false, deflateLevel: 1 }));
    } finally {
        decoder.delete();
    }
}

develop().catch(error => { console.error(error.message); process.exitCode = 1; });
