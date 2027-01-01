// The tables about the demos of the website. Only what was enlarged leads to conclusions.

import { CELLS, DEMO_VALUES, ENOUGH_MS, isClose } from './demos.mjs';
import { GROUPS, PAIRS } from './groups.mjs';
import {
    NOTES,
    compareAll,
    describeEnvironment,
    disturbedRuns,
    formatMs,
    formatSummary,
    formatVerdict,
    table,
    trial,
} from './report.mjs';
import { CLOCK_MS, geometricMean, summarize } from './stats.mjs';

const ALL = Object.keys(GROUPS);
const PAIR_HEAD = ['P-GPU', 'R-GPU', 'R-GPU is', 'P-GL', 'R-GL', 'R-GL is', 'R-N'];
const METRICS = { time: 'Time per frame', cpu: 'Time of the processor' };

/** The times of one demo with one number of copies. */
class Results {
    #runs;
    #options;
    #floor;
    #isEnlarged;

    constructor(data, id, { isEnlarged = false } = {}) {
        this.#isEnlarged = isEnlarged;
        this.#runs = [...data.runs, ...data.disturbed].filter((run) => run.id === id && run.metric === 'time');
        this.#options = data.options;
        this.#floor = data.calibration?.floor;
    }

    /** The repetitions that count. If a comparison was close, those that came later decide it alone. */
    #counted(group, pair) {
        const { repetitions, more } = this.#options;
        const isLate = (run) => run.repetition > repetitions;
        const wasClose = this.#runs.some((run) => pair.includes(run.group) && isLate(run));
        const runs = this.#runs.filter((run) => run.group === group && !run.problem && isLate(run) === wasClose);
        return { runs, wanted: wasClose ? more : repetitions };
    }

    #countedOf(group) {
        return this.#counted(group, PAIRS.find((pair) => pair.includes(group)) ?? [group]);
    }

    /** How many of the repetitions are there. */
    progress(group) {
        const { runs, wanted } = this.#countedOf(group);
        return { count: runs.length, wanted };
    }

    /** Whether the first repetitions are close, and those that have to decide are missing. */
    isUndecided(pair) {
        const { repetitions, more } = this.#options;
        const lists = pair.map((group) => this.#counted(group, pair));
        if (!this.#isEnlarged || !more) return false;
        // Only the first repetitions are there.
        const isEarly = ({ runs, wanted }) => wanted === repetitions && runs.length >= repetitions && runs[0].repetition <= repetitions;
        return lists.every(isEarly) && isClose(...lists.map(({ runs }) => runs.map(({ result }) => result)));
    }

    summary(group, metric) {
        const { runs } = this.#countedOf(group);
        return runs.length > 0 ? summarize(runs.map(({ result }) => DEMO_VALUES[metric](result))) : undefined;
    }

    compare(pair, metric) {
        if (this.isUndecided(pair)) return undefined;
        const byGroup = Object.fromEntries(pair.map((group) => [group, this.summary(group, metric)]));
        const { wanted } = this.#counted(pair[0], pair);
        return compareAll(byGroup, pair, wanted, metric === 'cpu' ? { clockMs: CLOCK_MS } : { floor: this.#floor });
    }

    /** Whether the processor waits for the GPU most of the time. */
    isLimitedByGpu(group) {
        const [time, cpu] = ['time', 'cpu'].map((metric) => this.summary(group, metric)?.median);
        return time !== undefined && cpu < time / 2;
    }
}

/**
 * @param data - from `exportData`
 * @param demos - those of demos.toml that the report is about, whether they were measured or not
 */
export function renderDemos(data, demos) {
    const known = new Set([...data.runs, ...data.disturbed].map(({ id }) => id.split('/')[0]));
    const missing = demos.filter(({ id }) => !known.has(id));
    demos = demos.filter(({ id }) => known.has(id));
    const rows = demos.map((demo) => {
        const copies = copiesOf(data, demo);
        return { demo, copies, asIs: new Results(data, `${demo.id}/1`), enlarged: new Results(data, `${demo.id}/${copies}`, { isEnlarged: true }) };
    });
    const { repetitions, more } = data.options;
    const parts = [
        '# Performance of the demos of the PixiJS website',
        '',
        ...trial(data, 3),
        ...describeEnvironment(data),
        `- Repetitions: ${repetitions}.${more > 0 ? ` If the enlarged demos overlap or are apart by 5 to 15 %, ${more} others decide` : ''}`,
        '- Each value is the median of the repetitions, with the lowest and highest. If one is missing, nothing is compared',
        ...NOTES,
        '',
        '## Overview',
        '',
        'Only from the enlarged demos. Near the limit are those that do not take twice as long as a single sprite with either side. They are not compared. If only one side is, there is no ratio.',
        '',
    ];
    const head = ['', 'Demos', 'Faster', 'No significant difference', 'Slower', 'Near the limit', 'Geometric mean'];
    const overview = Object.keys(METRICS).flatMap((metric) => PAIRS.map((pair) => overviewOf(rows, pair, metric)));
    parts.push(table(head, overview), '');
    for (const [metric, title] of Object.entries(METRICS)) {
        parts.push(`## Enlarged: ${title.toLowerCase()} in ms`, '');
        const list = rows.map((row) => [row.demo.id, row.copies ?? '–', ...pairCells(row.enlarged, metric), notesOf(data, row)]);
        parts.push(table(['Demo', 'Copies', ...PAIR_HEAD, 'Notes'], list), '');
    }
    parts.push('## As they are: time of the processor in ms', '');
    parts.push(table(['Demo', ...PAIR_HEAD], rows.map(({ demo, asIs }) => [demo.id, ...pairCells(asIs, 'cpu')])), '');
    parts.push('## As they are: draw calls in the last step', '');
    parts.push('What a demo draws into textures by itself is missing for R-N, because rpixi only counts the last drawing.', '');
    parts.push(table(['Demo', ...ALL], demos.map((demo) => [demo.id, ...ALL.map((group) => drawsOf(data, demo, group))])), '');
    parts.push(...disturbedRuns(data));
    if (missing.length > 0) {
        parts.push('## Not measured', '', `These ${missing.length}: ${missing.map(({ id }) => id).join(', ')}.`, '');
    }
    return `${parts.join('\n').trimEnd()}\n`;
}

/** If it was only tried out, it can be another number than that of demos.toml. */
function copiesOf(data, demo) {
    const measured = data.runs.filter(({ id }) => id.startsWith(`${demo.id}/`)).map(({ id }) => Number(id.split('/')[1]));
    return demo.copies ?? (Math.max(1, ...measured) > 1 ? Math.max(...measured) : undefined);
}

function pairCells(results, metric) {
    const cells = PAIRS.flatMap((pair) => {
        const [ours, theirs] = pair.map((group) => results.summary(group, metric));
        return [formatSummary(theirs), formatSummary(ours), formatVerdict(results.compare(pair, metric))];
    });
    return [...cells, formatSummary(results.summary('R-N', metric))];
}

function overviewOf(rows, pair, metric) {
    const all = rows.filter(({ copies }) => copies).flatMap(({ enlarged }) => enlarged.compare(pair, metric) ?? []);
    const verdicts = all.filter(({ isNearFloor }) => !isNearFloor);
    const count = (verdict) => verdicts.filter((one) => one.verdict === verdict).length;
    const ratios = verdicts.flatMap(({ ratio }) => ratio ?? []);
    const short = verdicts.length - ratios.length;
    const mean = ratios.length > 0 ? `${geometricMean(ratios).toFixed(2)}× as fast` : '–';
    const without = short > 0 ? `, without ${short} that ${short > 1 ? 'are' : 'is'} too short for a ratio` : '';
    const name = `${METRICS[metric]}, ${pair.join(' and ')}`;
    const near = all.length - verdicts.length;
    return [name, all.length, count('faster'), count('same'), count('slower'), near, mean + without];
}

function drawsOf(data, demo, group) {
    const run = data.runs.find((run) => run.id === `${demo.id}/1` && run.group === group && run.metric === 'draws');
    return run?.result.counts?.at(-1).all ?? run?.result.stats.at(-1) ?? '–';
}

/** Why something is missing, and what a reader has to know about the numbers. */
function notesOf(data, { demo, copies, enlarged }) {
    const notes = [];
    for (const group of ALL) {
        const state = demo[CELLS[group]];
        if (state === 'unsupported') notes.push(`${group}: PixiJS does not support it`);
        if (state === 'n/a') notes.push(`${group}: n/a, ${demo.not_applicable}`);
        const refused = data.runs.find((run) => run.id === demo.id && run.group === group && run.result.problem);
        const problems = data.disturbed.filter((run) => run.id === `${demo.id}/${copies}` && run.group === group);
        const reason = refused?.result.problem ?? (enlarged.summary(group, 'time') ? undefined : problems.at(-1)?.problem);
        const { count, wanted } = enlarged.progress(group);
        if (reason) notes.push(`${group}: not measured, ${reason.split('\n')[0]}`);
        else if (count > 0 && count < wanted) {
            const why = problems.length > 0 ? `, ${problems.at(-1).problem.split('\n')[0]}` : '';
            notes.push(`${group}: only ${count} of ${wanted} repetitions${why}`);
        }
    }
    for (const pair of PAIRS.filter((pair) => enlarged.isUndecided(pair))) {
        notes.push(`${pair.join(' and ')} are close, and the ${data.options.more} repetitions that decide are missing`);
    }
    if (demo.adapted) notes.push(`adapted: ${demo.adapted}`);
    if (demo.enlarge === 'canvas' && copies > 1) notes.push(`one copy on a canvas with ${copies} times the pixels`);
    for (const { copies, reason } of demo.copies_failed ?? []) notes.push(`PixiJS fails with ${copies} copies: ${reason}`);
    const time = enlarged.summary('P-GL', 'time')?.median;
    if (time < ENOUGH_MS) notes.push(`P-GL only needs ${formatMs(time)} ms, which says little`);
    const limited = ALL.filter((group) => enlarged.isLimitedByGpu(group));
    if (limited.length > 0) notes.push(`GPU limited: ${limited.join(', ')}`);
    return notes.join('; ').replaceAll('|', '\\|') || '–';
}
