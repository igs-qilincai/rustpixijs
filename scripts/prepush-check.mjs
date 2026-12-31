// Implementation of prepush-check.sh. Reports where a rule is broken, never the text that broke it.
import { isUtf8 } from 'node:buffer';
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
const r = String.raw;

// ---- Text rules ----

// "git@github.com" is how SSH addresses of repositories start.
const ALLOWED_EMAIL = /^(?:(?:noreply@(?:anthropic|github)|git@github)\.com|[^@]+@users\.noreply\.github\.com)$/i;
// Resolution suffixes such as "@2x.png" look like a domain.
const RETINA = /^\d+(?:\.\d+)?x(?:\.(?:png|jpe?g|webp|avif|gif|svg|json|fnt|ktx2?|basis|dds|astc|bc\d))+$/i;
const COPYRIGHT = /copyright|\(c\)|©/i;
const NOTICE_FILE = /^THIRD_PARTY_NOTICES\.md$|(?:^|\/)(?:licen[cs]e|copying|notice|ofl)(?:[-_][^/.]*)?(?:\.(?:md|txt))?$/i;

// Home and per-user temporary directories. "~" is a path separator, plain, JSON-escaped or URL-encoded.
const LOCAL_PATH = new RegExp(
    [
        r`~Users~[\p{L}\p{N}_-]`,
        // Not preceded by a word, so that web addresses ending in /home/... pass.
        r`(?<![\w.-])~home~[\p{L}\p{N}_-]`,
        r`[A-Za-z]:[\\/]+Users[\\/]+[\p{L}\p{N}_-]`,
        r`~var~folders~\w`,
        r`~private~tmp~\w`,
        // Tools that name a directory after a path turn its separators into dashes.
        r`(?<!\w)-Users-[\p{L}\p{N}]`,
    ]
        .join('|')
        .replaceAll('~', r`(?:\\?/|%2[Ff])`),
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
    /(?<![A-Za-z0-9])hf_[A-Za-z0-9]{30}/g,
    /(?<![A-Za-z0-9])cio[A-Za-z0-9]{32}(?![A-Za-z0-9])/g,
    /(?<![A-Za-z0-9])eyJ[\w-]{10,300}\.eyJ[\w-]{10}/g,
    /(?:api[_-]?key|secret|token|passw(?:or)?d)["']?\s*[:=]\s*["'][A-Za-z0-9+/_=-]{20,}["']/gi,
    // Unquoted values: with a digit after an upper-case name, otherwise with two separate numbers, which
    // identifiers in code hardly ever have. A "=" after the value makes it a type.
    /(?:API_?KEY|SECRET|TOKEN|PASSW(?:OR)?D)[A-Z0-9_]{0,40}\s*[:=]\s*(?=[\w+/=-]{0,99}\d)[\w+/=-]{16,}(?![\w(.:<[!]|\s*=)/g,
    /(?:api[_-]?key|secret|token|passw(?:or)?d)\w{0,40}\s*[:=]\s*(?=[\w+/=-]{0,99}\d[A-Za-z_+/=-]{1,99}\d)[\w+/=-]{20,}(?![\w(.:<[!]|\s*=)/gi,
];

function* emails(text, isNotice) {
    const host = /(?:@|%40|&#64;)((?:[\p{L}\p{N}-]+\.)+\p{L}{2,}|\d{1,3}(?:\.\d{1,3}){3})/gu;
    for (const { index, 1: domain } of text.matchAll(host)) {
        const [local] = /[^\s@<>()[\]{}"'`,;:|\\/=]*$/.exec(text.slice(Math.max(0, index - 64), index));
        if (local === '' || RETINA.test(domain) || ALLOWED_EMAIL.test(`${local}@${domain}`)) continue;
        if (isNotice && COPYRIGHT.test(lineAround(text, index))) continue;
        yield { index };
    }
}

function lineAround(text, index) {
    const end = text.indexOf('\n', index);
    return text.slice(text.lastIndexOf('\n', index) + 1, end < 0 ? undefined : end);
}

const lineNumber = (text, index) => text.slice(0, index).split('\n').length;

const isUtf16 = (bytes) => /^(?:fffe|feff)$/.test(bytes.toString('hex', 0, 2));

/** Decodes a file for searching. Text that is not valid UTF-8 keeps its readable parts. */
function decode(bytes) {
    if (bytes[0] === 0xff && bytes[1] === 0xfe) return new TextDecoder('utf-16le').decode(bytes);
    if (bytes[0] === 0xfe && bytes[1] === 0xff) return new TextDecoder('utf-16be').decode(bytes);
    const text = new TextDecoder().decode(bytes);
    if (!text.includes('\0')) return text;
    // Without its NULs, UTF-16 text inside a binary file becomes readable.
    return `${text.replaceAll('\0', '\n')}\n${text.replaceAll('\0', '')}`;
}

const isText = (bytes) => isUtf8(bytes) && !/[\0-\x08\x0b\x0e-\x1f\x7f]|^%PDF-/.test(bytes.toString());

// The limits keep the search fast on input that repeats the start of a match.
const DATA_URI = /\bdata:(?:[\w.+-]{1,60}\\?\/[\w.+-]{1,100})?(?:;[^\s,;"'<>]{1,100}){0,5},(?:<|[\w+/=%.~!*-]{12})/i;
// One long string, or several that are quoted or on lines of their own.
const ENCODED = /[\w+/-]{40,}(?:(?=[,+\s]{0,59}["'\n\\])["'`,+\\\s]{1,60}[\w+/-]{40,})*/g;

// Lists of bytes: 1, 2 or 0x01, 0x02 or \x01\x02, where the last may contain some plain characters.
const BYTE_LISTS = [
    { byte: /(?<![\w.])\d{1,3}(?:_?u8)?(?![\w.])/g, gap: /^\s*,\s*$/ },
    { byte: /(?<!\w)0x[0-9a-f]{1,2}(?:_?u8)?(?!\w)/gi, gap: /^\s*,\s*$/ },
    { byte: /\\x[0-9a-f]{2}/gi, gap: /^(?:[^\n]{0,8}|["'+,\\\s]*)$/ },
];

/** Tells binary data from pixels, indices and other short tables, which have few values or count up. */
function isBinaryData(bytes) {
    const steps = bytes.filter((byte, i) => Math.abs(byte - bytes[i - 1]) === 1).length;
    return (
        bytes.length >= 64 &&
        bytes.every((byte) => byte <= 255) &&
        bytes.some((byte) => byte >= 64) &&
        new Set(bytes).size >= 24 &&
        steps < bytes.length / 2
    );
}

function findByteList(text, { byte, gap }) {
    let list = [];
    let start = 0;
    let end = 0;
    for (const { index, 0: match } of text.matchAll(byte)) {
        if (index - end > 80 || !gap.test(text.slice(end, index))) {
            if (isBinaryData(list)) return start;
            list = [];
            start = index;
        }
        list.push(Number.parseInt(match.replace('\\', '0')));
        end = index + match.length;
    }
    return isBinaryData(list) ? start : -1;
}

/** Finds binary content written as text: a data URI, a list of bytes, long base64 or long hexadecimal. */
function findEmbeddedData(text) {
    const uri = text.search(DATA_URI);
    if (uri >= 0) return uri;
    for (const kind of BYTE_LISTS) {
        const list = findByteList(text, kind);
        if (list >= 0) return list;
    }
    for (const { index, 0: match } of text.matchAll(ENCODED)) {
        const data = match.replace(/["'`,+\\\s]/g, '');
        if (/^[0-9a-f]+$/i.test(data)) {
            // One checksum has up to 128 digits, and a few may follow each other. Numbers have ten symbols at most.
            const limit = data === match ? 128 : 256;
            if (data.length > limit && new Set(data.toLowerCase()).size > 10) return index;
            continue;
        }
        const mixed = /[a-z]/.test(data) && /[A-Z]/.test(data) && /\d/.test(data);
        // Web addresses and identifiers consist of much shorter words than base64.
        const words = data.split(/[/_-]+/).length;
        if (data.length >= 100 && mixed && data.length / words > 20) return index;
    }
    return -1;
}

/** Whether author and committer both use the given mailbox. Anything unusual counts as a no. */
function hasIdentity(commit, mailbox) {
    const header = commit.toString('latin1').split('\n\n', 1)[0].split('\n');
    return ['author', 'committer'].every((role) => {
        const found = header.filter((line) => line.startsWith(`${role} `));
        const person = /^\w+ [^<>]*<([^<>]*)> \d+ [+-]\d{4}$/.exec(found[0]);
        return found.length === 1 && person?.[1] === mailbox;
    });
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
    // SVG is text, so its metadata gets searched with the rest.
    const svg = /^\s*(?:<[?!][^>]*>\s*)*<svg\b/i.test(bytes.toString('utf8', 0, 4096));
    if (svg || paths.some((path) => /\.svg$/i.test(path))) return { metadata: [] };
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

/** Maps the id of every listed blob to its file name, waived rules, reason and line in the list. */
function readAllowList(commit) {
    const allowed = new Map();
    if (gitText('ls-tree', '--full-tree', commit, '--', ALLOW_FILE) === '') return allowed;
    git(['cat-file', 'blob', `${commit}:${ALLOW_FILE}`])
        .toString()
        .split(/\r?\n/)
        .forEach((line, index) => {
            if (/^\s*(?:#|$)/.test(line)) return;
            const fail = (problem) => {
                throw new Error(`${ALLOW_FILE}:${index + 1}: ${problem}`);
            };
            const entry = /^([0-9a-f]{40,64})\s+(.+?)(?:\s+\[([^\]]*)\])?:\s+(\S.*)$/.exec(line);
            if (!entry) fail('expected "<blob id> <file>: <reason>" or "<blob id> <file> [<rules>]: <reason>"');
            const [, id, file, rules, reason] = entry;
            if (allowed.has(id)) fail('this content is already listed');
            const waived = (rules?.split(',') ?? []).map((rule) => rule.trim());
            if (!waived.every((rule) => /^(?:email|denylist [1-9]\d*)$/.test(rule))) {
                fail('only "email" and "denylist <line number>" can be waived');
            }
            allowed.set(id, { file, waived, reason, line: index + 1 });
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

/** The only mailbox commits may use. */
function readMailbox() {
    const mailbox = spawnSync('git', ['config', 'user.email']).stdout.toString().trim();
    if (!/^(?:\d+\+)?[\w-]+@users\.noreply\.github\.com$/i.test(mailbox)) {
        throw new Error('git config user.email is not a GitHub noreply mailbox');
    }
    return mailbox;
}

/** Hides the account's noreply mailbox and this repository's own address, and nothing around them. */
function ownMask(mailbox) {
    const account = RegExp.escape(mailbox.replace(/^\d+\+|@.*$/g, ''));
    const own = [r`(?<![\w.%+-])(?:\d+\+)?` + account + r`@users\.noreply\.github\.com(?![\w-]|\.\w)`];
    const url = process.env.PREPUSH_REMOTE_URL ?? spawnSync('git', ['remote', 'get-url', 'origin']).stdout.toString();
    const host = /^(?:https:\/\/(?:[^/@]*@)?|(?:ssh:\/\/)?git@)github\.com[/:]/i;
    const name = host.test(url) && /^([\w-]+\/[\w.-]+?)(?:\.git)?\/?$/.exec(url.trim().replace(host, ''));
    if (name) {
        const repo = RegExp.escape(name[1]);
        own.push(r`(?<![\w.%+-])(?:https://|git@)github\.com[/:]` + repo + r`(?:\.git)?(?![\w-]|\.\w)`);
    }
    const pattern = new RegExp(own.join('|'), 'gi');
    return (text) => text.replace(pattern, ' ');
}

// ---- Main ----

function main([ref = 'refs/heads/main'], workDir) {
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
    const mailbox = readMailbox();
    const mask = ownMask(mailbox);
    const { blobs, paths, commits } = listBlobs(commit);

    let findings = [];
    const report = (rule, doc, line) => findings.push({ rule, doc, line });
    const docs = [];
    const docDir = join(workDir, 'docs');
    mkdirSync(docDir);

    const scan = (doc, content, isNotice = false) => {
        const text = mask(content.normalize('NFC'));
        writeFileSync(join(docDir, String(docs.push(doc) - 1)), `${text}\n`);
        // Finding the line takes a while in a large file. Paths are not limited, because all bad ones are withheld.
        const limit = doc.kind === 'path' ? Infinity : 20;
        const reportFirst = (rule, matches) => {
            for (const { index } of matches.take(limit)) report(rule, doc, lineNumber(text, index));
        };
        reportFirst('email', emails(text, isNotice));
        reportFirst('local path', text.matchAll(LOCAL_PATH));
        for (const key of KEYS) reportFirst('key or token', text.matchAll(key));
    };

    const names = { kind: 'path' };
    scan(names, paths.map((path) => path.replaceAll('\n', ' ')).join('\n'));

    // A second root means that a branch from another history was merged in.
    const roots = lines(gitText('rev-list', '--max-parents=0', commit));
    if (roots.length > 1) {
        for (const id of roots) report(`one of ${roots.length} root commits`, { kind: 'commit', id });
    }

    for (const [id, bytes] of readObjects(commits)) {
        const doc = { kind: 'commit', id };
        if (!hasIdentity(bytes, mailbox)) report('author or committer is not the configured mailbox', doc);
        // The object ids in the header are noise.
        const text = decode(bytes).replace(/^(?:tree|parent) [0-9a-f]{40,}$/gm, '');
        scan(doc, text);
        // Trailers may name mailboxes on hosts that do not look like one, such as a machine name.
        for (const [, address] of text.matchAll(/<([^<>\s]*@[^<>\s]*)>/g)) {
            if (!ALLOWED_EMAIL.test(address)) report('email', doc);
        }
    }

    for (const [id, bytes] of readObjects([...blobs.keys()])) {
        const blob = blobs.get(id);
        const blobPaths = [...blob.paths];
        let image = null;
        try {
            image = inspectImage(bytes, blobPaths);
            for (const kind of new Set(image?.metadata)) report(`image metadata (${kind})`, blob);
        } catch (error) {
            if (!(error instanceof RangeError)) throw error;
            report('image that cannot be read', blob);
        }
        const text = decode(image?.rest ?? bytes);
        blob.isText = isText(bytes);
        // Unlike text in other encodings.
        blob.isBinary = bytes.includes(0) && !isUtf16(bytes);
        scan(blob, text, blobPaths.length > 0 && blobPaths.every((path) => NOTICE_FILE.test(path)));
        if (isSpineExport(bytes, text, blobPaths)) report('Spine export', blob);
        // What cannot be searched, or not completely, needs a person to vouch for it.
        if (!allowed.has(id)) {
            if (image?.unread) report(`image with unchecked metadata, not in ${ALLOW_FILE}`, blob);
            else if (image) report(`image, not in ${ALLOW_FILE}`, blob);
            else if (!blob.isText) report(`not a text file, not in ${ALLOW_FILE}`, blob);
            else {
                const at = findEmbeddedData(text);
                if (at >= 0) report(`embedded data, not in ${ALLOW_FILE}`, blob, lineNumber(text, at));
            }
            if (bytes.length > LARGE_FILE) report(`file over 1 MB, not in ${ALLOW_FILE}`, blob);
        }
    }

    for (const { line: entry, pattern } of denylist) {
        const hits = grep(pattern, '-rn', docDir);
        if (hits === null) throw new Error('grep failed');
        for (const hit of hits) {
            const [, doc, line] = /^.*?\/docs\/(\d+):(\d+):/.exec(hit);
            report(`denylist ${entry}`, docs[doc], Number(line));
        }
    }

    // Waivers cover the content of their own blob only. Denied terms in text are never a coincidence.
    const isWaived = ({ rule, doc }) =>
        doc.kind === 'blob' && allowed.get(doc.id)?.waived.includes(rule) && (rule === 'email' || doc.isBinary);
    const used = new Set(findings.filter(isWaived).map(({ rule, doc }) => `${doc.id} ${rule}`));
    const listId = allowed.size > 0 ? gitText('rev-parse', `${commit}:${ALLOW_FILE}`) : '';
    // The list itself may break a rule, and then its text must not be printed.
    const isPrintable = blobs.get(listId)?.isText && !findings.some(({ doc }) => doc.id === listId);
    findings = findings.filter((finding) => !isWaived(finding));
    const waivers = [];
    for (const [id, { file, waived, reason, line }] of allowed) {
        const doc = { kind: 'entry' };
        const blob = blobs.get(id);
        if (!blob?.paths.has(file)) report('file name that this content never had', doc, line);
        for (const rule of waived) {
            if (used.has(`${id} ${rule}`)) {
                waivers.push(isPrintable ? `${file}: ${rule} - ${reason}` : `${ALLOW_FILE}:${line}: ${rule}`);
            } else if (rule !== 'email' && blob?.isBinary === false) {
                report('denylist waived for a text file', doc, line);
            } else {
                // The line numbers of the denylist may have shifted.
                report('waived rule that is not broken', doc, line);
            }
        }
    }

    // A path that breaks a rule is not printed either.
    const withheld = new Set(findings.filter(({ doc }) => doc === names).map(({ line }) => paths[line - 1]));
    const describe = (doc, line) => {
        if (doc.kind === 'entry') return `${ALLOW_FILE}:${line}`;
        if (doc.kind === 'commit') return `commit ${doc.id.slice(0, 10)}`;
        if (doc.kind === 'path') {
            const id = [...blobs.values()].find((blob) => blob.paths.has(paths[line - 1]))?.id;
            return `file name of ${id ? `blob ${id.slice(0, 10)}` : 'a submodule'}`;
        }
        const [path = '(no path)'] = doc.paths;
        const place = withheld.has(path) ? '(name withheld)' : path + (line && doc.isText ? `:${line}` : '');
        return `${place} (blob ${doc.id.slice(0, 10)}, added in ${doc.commit})`;
    };

    const total = `${commits.length} commits, ${blobs.size} files and ${paths.length} paths`;
    console.log(`Checked ${total} of ${commit.slice(0, 10)}, root ${roots[0].slice(0, 10)}.`);
    if (waivers.length > 0) console.log(`\nRules waived in ${ALLOW_FILE}:\n  ${waivers.join('\n  ')}`);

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
