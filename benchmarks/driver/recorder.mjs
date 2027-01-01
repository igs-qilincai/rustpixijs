// Measures until nothing was disturbed, and keeps every attempt. The rules are the same for all groups.

import { problemsOf } from './conditions.mjs';
import { withoutSecrets } from './store.mjs';

const ATTEMPTS = 3;

/** Why times cannot count, from what the page noticed itself. The frames of `alone` have a mean of their own. */
export function pausesOf({ display = [], longestMs = 0, frameMs, alone, isVisible = true }) {
    const problems = [];
    if (!isVisible) problems.push('the page was hidden');
    if (display.includes(null)) problems.push('the display was not refreshed');
    const seen = display.filter(Boolean);
    const wrong = seen.find(({ hz }) => Math.abs(hz - 60) > 2);
    if (wrong) problems.push(`the display was refreshed ${wrong.hz.toFixed(0)} times per second instead of 60`);
    if (seen.some((one) => one.longestMs > 100)) problems.push('the display stood still');
    for (const frames of [{ longestMs, frameMs }, ...(alone ? [alone] : [])]) {
        const isLong = frames.longestMs > Math.max(100, 20 * frames.frameMs);
        if (isLong) problems.push(`a frame took ${frames.longestMs.toFixed(0)} ms`);
    }
    return problems;
}

const divisor = (a, b) => (b === 0 ? a : divisor(b, a % b));

/**
 * The groups in another order each time: every repetition starts with another one, and goes on with larger steps, so that
 * none is always measured after the same one.
 */
export function inTurn(list, offset, repetition) {
    const count = list.length;
    const steps = list.map((_, i) => i).filter((step) => divisor(step, count) === 1);
    const step = steps[repetition % steps.length] ?? 1;
    return list.map((_, i) => list[(offset + repetition + i * step) % count]);
}

export class Recorder {
    #store;
    #watcher;
    #options;
    #isStrict;
    #log;
    /** What could not be measured at all. */
    failures = [];

    /** See `Session` for the parameters. */
    constructor({ store, watcher, options, isStrict, log = console.log }) {
        this.#store = store;
        this.#watcher = watcher;
        this.#options = options;
        this.#isStrict = isStrict;
        this.#log = log;
    }

    /**
     * Measures unless that is done already.
     *
     * @param run - what tells it from others: `id`, `group`, `metric`, `repetition` and `fingerprint`
     * @param start - measures, and resolves to the result
     * @param options.isTimed - others do not mind what else the machine does
     * @returns the run, or `undefined` if it cannot be measured
     */
    async measure(run, start, { isTimed }) {
        run = { ...run, options: this.#options };
        const earlier = this.#store.find(run);
        if (earlier) return earlier;
        const { id, group, metric } = run;
        const isStrict = isTimed && this.#isStrict;
        for (let attempt = 1; ; attempt++) {
            if (isStrict) await this.#waitForQuiet();
            const before = isTimed ? await this.#watcher.conditions() : undefined;
            const since = Date.now();
            let result;
            const problems = [];
            try {
                result = await start();
                if (result.messages) result.messages = result.messages.map((text) => withoutSecrets(text));
            } catch (error) {
                problems.push(withoutSecrets(error.message));
            }
            const conditions = isTimed
                ? { before, after: await this.#watcher.conditions(), others: await this.#watcher.since(since) }
                : undefined;
            if (isStrict && result) {
                problems.push(...problemsOf(conditions.after, this.#options), ...pausesOf(result));
                if (conditions.others?.cpu?.isBusy) problems.push('other programs were busy');
                if (conditions.others?.gpu?.isBusy) problems.push('other programs used the GPU');
            }
            const isLast = attempt === ATTEMPTS;
            // A pause that is there every time belongs to what is measured. Nothing else does.
            const isPause = result && problems.length > 0 && problems.every((one) => one.startsWith('a frame took'));
            const isOwnPause = isLast && isPause;
            const problem = problems.length > 0 && !isOwnPause ? problems.join('; ') : undefined;
            const pause = isOwnPause ? problems.join('; ') : undefined;
            const done = { ...run, time: new Date().toISOString(), attempt, conditions, result, problem, pause };
            this.#store.add(done);
            if (!problem) return done;
            this.#log(`  ${id} ${group} ${metric}: ${problem}`);
            if (isLast || !isStrict) {
                this.failures.push({ id, group, metric, problem });
                return undefined;
            }
        }
    }

    async #waitForQuiet() {
        for (let hasWaited = false; ; hasWaited = true) {
            await this.#watcher.quiet((names) => this.#log(`  waiting for other programs: ${names.join(', ')}`));
            const problems = problemsOf(await this.#watcher.conditions(), this.#options);
            if (problems.length === 0) return;
            if (!problems.every((problem) => problem.includes('hot'))) {
                throw new Error(`${problems.join('; ')}. What is done so far is kept`);
            }
            if (!hasWaited) this.#log('  waiting for the machine to cool down');
            await new Promise((resolve) => setTimeout(resolve, 10_000));
        }
    }
}
