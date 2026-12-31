// Measures what the image decoders of the desktop would cost on the web, where the browser decodes instead:
//
//     node crates/rpixi/tests/measure-decoders.mjs [directory with PNG, JPEG and WebP files]
//
// Builds a WASM file with nothing but the decoders of src/assets/image, for several choices of them, and
// prints its size. "small" uses the profile `wasm-size` and `wasm-opt -Oz`, "fast" uses `opt-level = 3` and
// `wasm-opt -O3`. What a decoder adds is the difference to the line without any. All of them share the color
// management. With a directory, the fast build also decodes its files in Node; the best of 8 runs counts. Other
// work on the machine can triple these times, so run it more than once.
//
// Images to compare with: fighter.png and mc.png from examples/assets/spritesheet of PixiJS 8.24.0, saved by
// Pillow as RGBA PNG, as JPEG with quality 85, and as WebP with quality 80 and lossless. For the browser and
// the desktop see tests/assets/speed.rs.
//
// Finds wasm-opt in .tools (RPIXI_TOOLS_DIR) or with RPIXI_WASM_OPT. Writes to target/ only.

import { cpSync, mkdirSync, readFileSync, readdirSync, rmSync, writeFileSync } from 'node:fs';
import { join, resolve } from 'node:path';
import { gzipSync } from 'node:zlib';

import { ROOT, runOrThrow } from '../../../tests/visual/driver/tools.mjs';

const TOOLS = process.env.RPIXI_TOOLS_DIR ?? join(ROOT, '.tools');
const WASM_OPT = process.env.RPIXI_WASM_OPT ?? join(TOOLS, 'binaryen/bin/wasm-opt');
const PROJECT = join(ROOT, 'target/measure-decoders');
const FORMATS = ['png', 'jpeg', 'webp'];
const LIBRARIES = ['image-webp', 'moxcms', 'png', 'zune-core', 'zune-jpeg'];
// What Rust uses by default.
const WASM_FEATURES = [
    'bulk-memory',
    'multivalue',
    'mutable-globals',
    'nontrapping-float-to-int',
    'reference-types',
    'sign-ext',
].map((name) => `--enable-${name}`);

const LIB = `#![allow(dead_code)]

mod assets {
    pub mod error;
    pub mod image;
    pub use error::AssetError;

    #[derive(Clone, Copy)]
    pub struct AssetLimits {
        pub image_side: u32,
    }

    impl AssetLimits {
        pub fn check_image(&self, width: u32, height: u32) -> Result<(), AssetError> {
            if (1..=self.image_side).contains(&width) && (1..=self.image_side).contains(&height) {
                return Ok(());
            }
            Err(AssetError::invalid("image", "it is too large"))
        }
    }

    #[cfg(any(feature = "png", feature = "jpeg", feature = "webp"))]
    pub fn decode(bytes: &[u8]) -> Option<usize> {
        let image = image::decode(bytes, AssetLimits { image_side: 16_384 }).ok()?;
        Some(std::hint::black_box(image.pixels).len() / 4)
    }

    #[cfg(not(any(feature = "png", feature = "jpeg", feature = "webp")))]
    pub fn decode(bytes: &[u8]) -> Option<usize> {
        Some(std::hint::black_box(bytes.to_vec()).len())
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn reserve(length: usize) -> *mut u8 {
    Box::leak(vec![0; length].into_boxed_slice()).as_mut_ptr()
}

/// The number of pixels, or 0 if the file is damaged.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn decode(at: *const u8, length: usize) -> usize {
    assets::decode(unsafe { std::slice::from_raw_parts(at, length) }).unwrap_or(0)
}
`;

/** A crate with copies of the decoders, for which wasm32 is no reason to be left out. */
function writeProject() {
    const manifest = readFileSync(join(ROOT, 'crates/rpixi/Cargo.toml'), 'utf8');
    const entry = (name, opening) =>
        manifest.split('\n').find((line) => line.startsWith(`${name} = ${opening}`));
    const workspace = readFileSync(join(ROOT, 'Cargo.toml'), 'utf8');
    const small = workspace.match(/^\[profile\.wasm-size\]\n(?:.+\n)+/m)[0];
    const fast = small.replace('wasm-size', 'wasm-fast').replace(/^opt-level.*$/m, 'opt-level = 3');

    const source = join(PROJECT, 'src');
    rmSync(source, { recursive: true, force: true });
    mkdirSync(join(source, 'assets'), { recursive: true });
    for (const name of ['error.rs', 'image']) {
        const from = join(ROOT, 'crates/rpixi/src/assets', name);
        cpSync(from, join(source, 'assets', name), { recursive: true });
    }
    const images = join(source, 'assets/image');
    for (const name of readdirSync(images)) {
        const code = readFileSync(join(images, name), 'utf8')
            .replaceAll('not(target_arch = "wasm32")', 'all()')
            .replaceAll('cfg(target_arch = "wasm32")', 'cfg(any())');
        writeFileSync(join(images, name), code);
    }
    writeFileSync(join(source, 'lib.rs'), LIB);
    cpSync(join(ROOT, 'Cargo.lock'), join(PROJECT, 'Cargo.lock'));
    const lines = [
        '[package]\nname = "decoders"\nversion = "0.0.0"\nedition = "2024"',
        '[workspace]',
        '[lib]\ncrate-type = ["cdylib"]',
        '[features]',
        ...FORMATS.map((name) => entry(name, '[')),
        '[dependencies]',
        ...LIBRARIES.map((name) => entry(name, '{')),
        // Cargo.lock has the versions.
        'log = "*"\nthiserror = "*"',
        'rpixi-core = { path = "../../crates/rpixi-core" }',
        small,
        fast,
    ];
    writeFileSync(join(PROJECT, 'Cargo.toml'), lines.join('\n'));
}

async function build(formats, profile, level) {
    await runOrThrow('cargo', [
        ...['build', '--quiet', '--target', 'wasm32-unknown-unknown', '--profile', profile],
        ...['--manifest-path', join(PROJECT, 'Cargo.toml'), '--features', formats.join()],
    ]);
    const built = join(PROJECT, 'target/wasm32-unknown-unknown', profile, 'decoders.wasm');
    const optimized = join(PROJECT, 'decoders.wasm');
    await runOrThrow(WASM_OPT, [level, ...WASM_FEATURES, built, '-o', optimized]);
    return readFileSync(optimized);
}

async function time(wasm, directory) {
    const { instance } = await WebAssembly.instantiate(wasm, {});
    const { memory, reserve, decode } = instance.exports;
    for (const name of readdirSync(directory).sort()) {
        const bytes = readFileSync(join(directory, name));
        const at = reserve(bytes.length);
        new Uint8Array(memory.buffer).set(bytes, at);
        let best = Infinity;
        let pixels = 0;
        for (let run = 0; run < 8; run++) {
            const start = performance.now();
            pixels = decode(at, bytes.length);
            best = Math.min(best, performance.now() - start);
        }
        const speed = `${best.toFixed(1)} ms, ${(pixels / best / 1000).toFixed(0)} Mpx/s`;
        console.log(`${name}: ${pixels ? speed : 'cannot be decoded'}`);
    }
}

writeProject();
let wasm;
for (const formats of [[], ['png'], ['jpeg'], ['webp'], FORMATS]) {
    const sizes = [];
    for (const [title, profile, level] of [
        ['small', 'wasm-size', '-Oz'],
        ['fast', 'wasm-fast', '-O3'],
    ]) {
        wasm = await build(formats, profile, level);
        const gzip = gzipSync(wasm, { level: 9 }).length;
        sizes.push(`${title} ${wasm.length} bytes, ${gzip} with gzip`);
    }
    console.log(`${formats.join(' + ') || 'none'}: ${sizes.join('; ')}`);
}
if (process.argv[2]) await time(wasm, resolve(process.argv[2]));
