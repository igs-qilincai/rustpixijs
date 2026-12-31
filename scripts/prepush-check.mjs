// Implementation of prepush-check.sh. Reports where a rule is broken, never the text that broke it.
import { execFileSync, spawnSync } from 'node:child_process';
import { existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';

const LARGE_FILE = 1_000_000;
const ALLOW_FILE = 'scripts/prepush-allow.txt';
const READ_GROUP = 64_000_000;

// A replacement object would hide the original, which is what a push sends.
process.env.GIT_NO_REPLACE_OBJECTS = '1';

const git = (args, input) => execFileSync('git', args, { input, maxBuffer: Infinity });
const gitText = (...args) => git(args).toString().trim();
const lines = (text) => text.split('\n').filter((line) => line !== '');

// ---- Text rules ----

const ALLOWED_EMAIL = /^(?:noreply@(?:anthropic|github)\.com|[^@]+@users\.noreply\.github\.com)$/i;
// Resolution suffixes such as "@2x.png" look like a domain.
const RETINA = /^\d+(?:\.\d+)?x(?:\.(?:png|jpe?g|webp|avif|gif|svg|json|fnt|ktx2?|basis|dds|astc|bc\d))+$/i;
const COPYRIGHT = /copyright|\(c\)|©/i;
const NOTICE_FILE = /^THIRD_PARTY_NOTICES\.md$|(?:^|\/)(?:licen[cs]e|copying|notice|ofl)(?:[-_][^/.]*)?(?:\.(?:md|txt))?$/i;

const HOME = new RegExp(
    [
        String.raw`(?:/|%2[Ff])Users(?:\\?/|%2[Ff])[\p{L}\p{N}_-]`,
        // Not preceded by a word, so that web addresses ending in /home/... pass.
        String.raw`(?<![\w.-])(?:/|%2[Ff])home(?:\\?/|%2[Ff])[\p{L}\p{N}_-]`,
        String.raw`[A-Za-z]:[\\/]+Users[\\/]+[\p{L}\p{N}_-]`,
    ].join('|'),
    'gu',
);

const KEYS = [
    /-----BEGIN (?:[A-Z0-9]+ )*PRIVATE KEY/g,
    /(?<![A-Za-z0-9])(?:AKIA|ASIA)[A-Z0-9]{16}(?![A-Za-z0-9])/g,
    /aws_secret_access_key["']?\s*[:=]\s*["']?[A-Za-z0-9/+]{40}/gi,
    /AccountKey=[A-Za-z0-9+/]{60}/g,
    /(?<![A-Za-z0-9])gh[oprsu]_[A-Za-z0-9]{36}/g,
    /github_pat_[A-Za-z0-9_]{22}/g,
    /glpat-[\w-]{20}/g,
    /(?<![A-Za-z0-9])xox[a-z]-[A-Za-z0-9-]{10}/g,
    /hooks\.slack\.com\/services\/T\w+\/B\w+\/\w+/g,
    /(?<![A-Za-z0-9])AIza[\w-]{35}/g,
    /GOCSPX-[\w-]{20}/g,
    /(?<![A-Za-z0-9])ya29\.[\w-]{20}/g,
    /(?<![A-Za-z0-9])[rs]k_live_[A-Za-z0-9]{20}/g,
    /(?<![A-Za-z0-9-])sk-[\w-]{32}/g,
    /(?<![A-Za-z0-9])npm_[A-Za-z0-9]{36}/g,
    /(?<![A-Za-z0-9])cio[A-Za-z0-9]{32}(?![A-Za-z0-9])/g,
    /(?<![A-Za-z0-9])eyJ[\w-]{10,}\.eyJ[\w-]{10,}\.[\w-]{10}/g,
    /(?:api[_-]?key|secret|token|passw(?:or)?d)["']?\s*[:=]\s*["'][A-Za-z0-9+/_=-]{20,}["']/gi,
];

function* emails(text, isNotice) {
    for (const { index, 1: domain } of text.matchAll(/@((?:[\p{L}\p{N}-]+\.)+\p{L}{2,})/gu)) {
        const [local] = /[^\s@<>()[\]{}"'`,;:|\\/=]*$/.exec(text.slice(Math.max(0, index - 64), index));
        if (local === '' || RETINA.test(domain) || ALLOWED_EMAIL.test(`${local}@${domain}`)) continue;
        if (isNotice && COPYRIGHT.test(lineAround(text, index))) continue;
        yield index;
    }
}

function lineAround(text, index) {
    const end = text.indexOf('\n', index);
    return text.slice(text.lastIndexOf('\n', index) + 1, end < 0 ? undefined : end);
}

const lineNumber = (text, index) => text.slice(0, index).split('\n').length;

/** Decodes a file for searching. Text that is not valid UTF-8 keeps its readable parts. */
function decode(bytes) {
    if (bytes[0] === 0xff && bytes[1] === 0xfe) return new TextDecoder('utf-16le').decode(bytes);
    if (bytes[0] === 0xfe && bytes[1] === 0xff) return new TextDecoder('utf-16be').decode(bytes);
    const text = new TextDecoder().decode(bytes);
    if (!text.includes('\0')) return text;
    // Without its NULs, UTF-16 text inside a binary file becomes readable.
    return `${text.replaceAll('\0', '\n')}\n${text.replaceAll('\0', '')}`;
}

// ---- File rules ----

function isSpineExport(bytes, text, paths) {
    const extension = /\.(?:skel|spine|atlas)(?:\.(?:bytes|txt|json|asset))?$/i;
    if (paths.some((path) => extension.test(path))) return true;
    // Atlas: an image name followed by its page settings.
    if (/^\S.*\.(?:png|jpe?g|webp)[ \t]*\r?\n\s*size:.*\n(?:\s*format:.*\n)?\s*filter:/im.test(text)) return true;
    if (/^\s*\{/.test(text)) {
        if (/^\s*\{\s*["']?skeleton["']?\s*:\s*\{/.test(text)) return true;
        if (/\bbones["']?\s*:\s*\[/.test(text) && /\bslots["']?\s*:\s*\[/.test(text)) return true;
    }
    // Binary skeleton: a hash, then the editor version as a string prefixed with its length plus one.
    const head = bytes.toString('latin1', 0, 64);
    return (
        bytes.includes(0) &&
        [...head.matchAll(/([\x04-\x20])([2-4]\.\d{1,2}(?:\.\d{1,3})?(?:-[a-z0-9.-]+)?)/g)].some(
            ([, size, version]) => size.charCodeAt(0) <= version.length + 1,
        )
    );
}

/** Finds text and EXIF metadata in an image. `rest` is the file without compressed pixels. */
function inspectImage(bytes, paths) {
    const head = bytes.toString('latin1', 0, 12);
    if (head.startsWith('\x89PNG\r\n\x1a\n')) return inspectPng(bytes);
    if (head.startsWith('\xff\xd8\xff')) return inspectJpeg(bytes);
    if (/^RIFF[^]{4}WEBP$/.test(head)) return inspectWebp(bytes);
    // SVG is text and gets searched like any other text file.
    if (paths.some((path) => /\.svg$/i.test(path))) return { metadata: [] };
    const other = /\.(?:a?png|jpe?g|webp|gif|bmp|ico|tiff?|avif|hei[cf]|tga|psd|ktx2?|basis|dds)$/i;
    return paths.some((path) => other.test(path)) ? { metadata: [], unread: true } : null;
}

function inspectPng(bytes) {
    const metadata = [];
    const rest = [];
    let at = 8;
    for (let type = ''; type !== 'IEND'; ) {
        const end = at + 12 + bytes.readUInt32BE(at);
        if (end > bytes.length) throw new RangeError('truncated chunk');
        type = bytes.toString('latin1', at + 4, at + 8);
        if (['tEXt', 'iTXt', 'zTXt', 'eXIf'].includes(type)) metadata.push(type);
        if (type !== 'IDAT' && type !== 'fdAT') rest.push(bytes.subarray(at, end));
        at = end;
    }
    return { metadata, rest: Buffer.concat([...rest, bytes.subarray(at)]) };
}

function inspectJpeg(bytes) {
    // APP1 holds EXIF and XMP, APP13 holds IPTC.
    const names = { 0xe1: 'APP1', 0xed: 'APP13', 0xfe: 'COM' };
    const metadata = [];
    let at = 2;
    for (;;) {
        if (bytes.readUInt8(at) !== 0xff) throw new RangeError('marker expected');
        const marker = bytes.readUInt8(at + 1);
        if (marker === 0xff) {
            at += 1;
            continue;
        }
        if (marker === 0xd9) return { metadata };
        if (names[marker]) metadata.push(names[marker]);
        at += 2 + bytes.readUInt16BE(at + 2);
        if (marker === 0xda) {
            // Skip the pixels, up to a marker that is neither an escaped 0xff nor a restart.
            const isMarker = (next) => next !== 0 && (next < 0xd0 || next > 0xd7);
            while (bytes.readUInt8(at) !== 0xff || !isMarker(bytes.readUInt8(at + 1))) at += 1;
        }
    }
}

function inspectWebp(bytes) {
    const metadata = [];
    for (let at = 12; at + 8 <= bytes.length; ) {
        const type = bytes.toString('latin1', at, at + 4);
        if (type === 'EXIF' || type === 'XMP ') metadata.push(type.trim());
        const size = bytes.readUInt32LE(at + 4);
        at += 8 + size + (size % 2);
    }
    return { metadata };
}

// ---- Repository ----

/** Maps every reachable blob to its paths and the oldest commit that introduced it. */
function listBlobs(commit) {
    const blobs = new Map();
    const onlyBlobs = ['--filter=object:type=blob', '--filter-provided-objects'];
    for (const id of lines(gitText('rev-list', '--objects', '--no-object-names', ...onlyBlobs, commit))) {
        blobs.set(id, { kind: 'blob', id, paths: new Set(), commit: null });
    }
    const paths = new Set();
    const history = git(['rev-list', commit]);
    const options = ['--root', '-m', '-r', '-z', '--no-renames', '--no-relative', '--no-abbrev'];
    const fields = git(['diff-tree', '--stdin', ...options], history).toString().split('\0');
    let current = '';
    for (let i = 0; i < fields.length; i += 1) {
        const change = /^:\d+ \d+ [0-9a-f]+ ([0-9a-f]+) [A-Z]/.exec(fields[i]);
        if (!change) {
            current = fields[i].slice(0, 10);
            continue;
        }
        const path = fields[(i += 1)];
        paths.add(path);
        const blob = blobs.get(change[1]);
        if (blob) {
            blob.paths.add(path);
            blob.commit = current;
        }
    }
    return { blobs, paths: [...paths], commits: lines(history.toString()) };
}

function* readObjects(ids) {
    const input = `${ids.join('\n')}\n`;
    const sizes = lines(git(['cat-file', '--batch-check=%(objectsize)'], input).toString()).map(Number);
    for (let start = 0; start < ids.length; ) {
        let end = start + 1;
        for (let total = sizes[start]; end < ids.length && total + sizes[end] <= READ_GROUP; end += 1) {
            total += sizes[end];
        }
        const out = git(['cat-file', '--batch'], `${ids.slice(start, end).join('\n')}\n`);
        let at = 0;
        for (let i = start; i < end; i += 1) {
            const body = out.indexOf(10, at) + 1;
            at = body + sizes[i] + 1;
            yield [ids[i], out.subarray(body, at - 1)];
        }
        start = end;
    }
}

function readAllowList(commit) {
    const allowed = new Set();
    if (gitText('ls-tree', '--full-tree', commit, '--', ALLOW_FILE) === '') return allowed;
    git(['cat-file', 'blob', `${commit}:${ALLOW_FILE}`])
        .toString()
        .split('\n')
        .forEach((line, index) => {
            if (/^\s*(?:#|$)/.test(line)) return;
            const entry = /^([0-9a-f]{40,64})\s+\S/.exec(line);
            if (!entry) throw new Error(`${ALLOW_FILE}:${index + 1}: expected "<blob id> <file and reason>"`);
            allowed.add(entry[1]);
        });
    return allowed;
}

// ---- Denylist ----

function grep(pattern, ...args) {
    const { status, stdout, error } = spawnSync('/usr/bin/grep', ['-aiE', '-f', '/dev/stdin', ...args], {
        input: `${pattern}\n`,
        maxBuffer: Infinity,
        env: { LC_ALL: 'en_US.UTF-8' },
    });
    if (error || status === null || status > 1) return null;
    return lines(stdout.toString());
}

function readDenylist(commonDir, emptyFile) {
    const file = join(commonDir, 'info', 'denylist.txt');
    if (!existsSync(file)) throw new Error('info/denylist.txt is missing from the git directory');
    const patterns = readFileSync(file, 'utf8')
        .split('\n')
        .map((line, index) => ({ line: index + 1, pattern: line.trim().normalize('NFC') }))
        .filter(({ pattern }) => pattern !== '');
    if (patterns.length === 0) throw new Error('info/denylist.txt is empty');
    for (const { line, pattern } of patterns) {
        const count = grep(pattern, '-c', emptyFile);
        if (count === null) throw new Error(`info/denylist.txt:${line}: not a valid extended regex`);
        if (count[0] !== '0') throw new Error(`info/denylist.txt:${line}: matches everything`);
    }
    return patterns;
}

/** Hides the account name in the configured noreply mailbox and in this repository's own address, nowhere else. */
function accountMask() {
    const read = (...args) => spawnSync('git', args).stdout.toString().trim();
    const own = [];
    const mailbox = /^(?:\d+\+)?([\w-]+)@users\.noreply\.github\.com$/i.exec(read('config', 'user.email'));
    if (mailbox) {
        const account = RegExp.escape(mailbox[1]);
        own.push(`(?<![\\w.%+-])(?:\\d+\\+)?${account}@users\\.noreply\\.github\\.com(?![\\w-]|\\.\\w)`);
    }
    const url = process.env.PREPUSH_REMOTE_URL ?? read('remote', 'get-url', 'origin');
    const host = /^(?:https:\/\/(?:[^/@]*@)?|(?:ssh:\/\/)?git@)github\.com[/:]/i;
    const name = host.test(url) && /^([\w-]+\/[\w.-]+?)(?:\.git)?\/?$/.exec(url.replace(host, ''));
    if (name) {
        const repo = RegExp.escape(name[1]);
        own.push(`(?<=(?:https://|git@)github\\.com[/:])${repo}(?:\\.git)?(?![\\w-]|\\.\\w)`);
    }
    return own.length > 0 ? (text) => text.replace(new RegExp(own.join('|'), 'gi'), ' ') : (text) => text;
}

// ---- Main ----

function main([ref = 'refs/heads/main', published], workDir) {
    const commonDir = gitText('rev-parse', '--path-format=absolute', '--git-common-dir');
    const shallow = gitText('rev-parse', '--is-shallow-repository') !== 'false';
    if (shallow || existsSync(join(commonDir, 'info', 'grafts'))) {
        throw new Error('the local history is incomplete (shallow clone or grafts)');
    }
    const emptyFile = join(workDir, 'empty');
    writeFileSync(emptyFile, '\n');
    const denylist = readDenylist(commonDir, emptyFile);
    const commit = gitText('rev-parse', '--verify', '--end-of-options', `${ref}^{commit}`);
    const allowed = readAllowList(commit);
    const mask = accountMask();
    const { blobs, paths, commits } = listBlobs(commit);

    const findings = [];
    const report = (rule, doc, line) => findings.push({ rule, doc, line });
    const docs = [];
    const docDir = join(workDir, 'docs');
    mkdirSync(docDir);

    const scan = (doc, text, isNotice = false) => {
        writeFileSync(join(docDir, String(docs.push(doc) - 1)), `${mask(text.normalize('NFC'))}\n`);
        for (const index of emails(text, isNotice)) report('email address', doc, lineNumber(text, index));
        for (const { index } of text.matchAll(HOME)) report('home directory path', doc, lineNumber(text, index));
        for (const key of KEYS) {
            for (const { index } of text.matchAll(key)) report('key or token', doc, lineNumber(text, index));
        }
    };

    const names = { kind: 'path' };
    scan(names, paths.map((path) => path.replaceAll('\n', ' ')).join('\n'));

    for (const [id, bytes] of readObjects(commits)) {
        // The object ids in the header are noise.
        scan({ kind: 'commit', id }, decode(bytes).replace(/^(?:tree|parent) [0-9a-f]{40,}$/gm, ''));
    }

    const images = [];
    for (const [id, bytes] of readObjects([...blobs.keys()])) {
        const blob = blobs.get(id);
        const blobPaths = [...blob.paths];
        let searched = bytes;
        try {
            const image = inspectImage(bytes, blobPaths);
            if (image) {
                images.push({ blob, unread: image.unread });
                for (const kind of new Set(image.metadata)) report(`image metadata (${kind})`, blob);
                searched = image.rest ?? bytes;
            }
        } catch (error) {
            if (!(error instanceof RangeError)) throw error;
            images.push({ blob, unread: true });
            report('image that cannot be read', blob);
        }
        const text = decode(searched);
        scan(blob, text, blobPaths.length > 0 && blobPaths.every((path) => NOTICE_FILE.test(path)));
        if (bytes.length > LARGE_FILE && !allowed.has(id)) report(`file over 1 MB, not in ${ALLOW_FILE}`, blob);
        if (isSpineExport(bytes, text, blobPaths)) report('Spine export', blob);
    }

    for (const { line: entry, pattern } of denylist) {
        const hits = grep(pattern, '-rn', docDir);
        if (hits === null) throw new Error('grep failed');
        for (const hit of hits) {
            const [, doc, line] = /^.*?\/docs\/(\d+):(\d+):/.exec(hit);
            report(`denylist entry ${entry}`, docs[doc], Number(line));
        }
    }

    // A path that breaks a rule is not printed either.
    const withheld = new Set(findings.filter(({ doc }) => doc === names).map(({ line }) => paths[line - 1]));
    const describe = (doc, line) => {
        if (doc.kind === 'commit') return `commit ${doc.id.slice(0, 10)} (metadata or message)`;
        if (doc.kind === 'path') {
            const id = [...blobs.values()].find((blob) => blob.paths.has(paths[line - 1]))?.id;
            return `file name of ${id ? `blob ${id.slice(0, 10)}` : 'a submodule'}`;
        }
        const [path = '(no path)'] = doc.paths;
        const place = withheld.has(path) ? '(name withheld)' : path + (line ? `:${line}` : '');
        return `${place} (blob ${doc.id.slice(0, 10)}, added in ${doc.commit})`;
    };

    const total = `${commits.length} commits, ${blobs.size} files and ${paths.length} paths`;
    console.log(`Checked ${total} of ${commit.slice(0, 10)}.`);

    const old = published ? gitText('rev-list', '--objects', '--no-object-names', published) : '';
    const oldIds = new Set(lines(old));
    const review = images.filter(({ blob }) => !oldIds.has(blob.id));
    if (review.length > 0) {
        console.log('\nLook at these images for text that must not be published:');
        for (const { blob, unread } of review) {
            console.log(`  ${describe(blob)}${unread ? ' - metadata not checked' : ''}`);
        }
    }

    const failures = new Set(findings.map(({ rule, doc, line }) => `  ${rule}: ${describe(doc, line)}`));
    if (failures.size === 0) {
        console.log('\nNo violations found.');
        return 0;
    }
    console.log(`\n${failures.size} violations:\n${[...failures].join('\n')}`);
    return 1;
}

const workDir = mkdtempSync(join(tmpdir(), 'prepush-'));
try {
    process.exitCode = main(process.argv.slice(2), workDir);
} catch (error) {
    console.error(`prepush-check: ${error.message}`);
    process.exitCode = 2;
} finally {
    rmSync(workDir, { recursive: true });
}
