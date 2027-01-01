// Keeps every run in a file of its own line, so that a comparison can be stopped at any time and go on later.

import { appendFileSync, existsSync, mkdirSync, readFileSync, truncateSync } from 'node:fs';
import { homedir, hostname, userInfo } from 'node:os';
import { dirname } from 'node:path';

import { ROOT } from './paths.mjs';

/**
 * Results may be published, so nothing in them may tell whose machine they are from.
 *
 * @param secrets - what must not be there. Names of less than three letters are not searched for
 */
export function assertPublic(text, secrets = ownSecrets()) {
    const lower = text.toLowerCase();
    for (const [what, secret] of Object.entries(secrets)) {
        if (secret.length >= 3 && lower.includes(secret.toLowerCase())) throw new Error(`the data contains ${what}`);
    }
}

/** Messages of programs can contain paths. */
export function withoutSecrets(text, secrets = ownSecrets()) {
    // The longest first, because paths contain names.
    const list = Object.values(secrets).filter((secret) => secret.length >= 3);
    list.sort((a, b) => b.length - a.length);
    for (const secret of list) text = text.replaceAll(new RegExp(RegExp.escape(secret), 'gi'), '…');
    return text;
}

function ownSecrets() {
    return {
        'the name of the machine': hostname().replace(/\.(local|lan)$/, ''),
        'the name of the user': userInfo().username,
        'the home directory': homedir(),
        'the directory of the repository': ROOT,
    };
}

/** What has to be the same for a run not to be repeated. */
const keyOf = ({ id, group, metric, repetition, fingerprint, options }) =>
    JSON.stringify([id, group, metric, repetition, fingerprint, options]);

export class Store {
    #file;
    /** Everything that was ever measured, also what does not count. */
    runs = [];
    #done = new Map();

    constructor(file) {
        this.#file = file;
        if (!existsSync(file)) return;
        const content = readFileSync(file);
        const end = content.lastIndexOf('\n') + 1;
        // The last line is incomplete if the machine was turned off.
        if (end < content.length) truncateSync(file, end);
        const lines = content.toString('utf8', 0, end).split('\n');
        for (const line of lines) if (line) this.#remember(JSON.parse(line));
    }

    #remember(run) {
        this.runs.push(run);
        if (!run.problem) this.#done.set(keyOf(run), run);
    }

    /** The same run, if it was measured and counts. */
    find(run) {
        return this.#done.get(keyOf(run));
    }

    /** @param run - with `problem` if it does not count, and then it is tried again */
    add(run) {
        const line = JSON.stringify(run);
        assertPublic(line);
        mkdirSync(dirname(this.#file), { recursive: true });
        appendFileSync(this.#file, `${line}\n`);
        this.#remember(run);
    }
}
