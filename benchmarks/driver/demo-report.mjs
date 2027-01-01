// The tables about the demos of the website. Only what was enlarged leads to conclusions.

import { LAST_STEP } from '../../tests/demos/driver/capture.mjs';
import { CELLS, DEMO_VALUES, FULL_DEMOS, isClose } from './demos.mjs';
import { GROUPS, PAIRS } from './groups.mjs';
import {
    compareAll,
    countLonger,
    countNear,
    describeEnvironment,
    describeHistory,
    describeSlower,
    disturbedRuns,
    formatSummary,
    formatVerdict,
    measurementNotes,
    table,
    trial,
} from './report.mjs';
import { CLOCK_MS, geometricMean, meanOf, median, summarize } from './stats.mjs';

const ALL = Object.keys(GROUPS);
const PAIR_HEAD = ['P-GPU', 'R-GPU', 'R-GPU is', 'P-GL', 'R-GL', 'R-GL is', 'R-N'];
const METRICS = { time: 'Time per frame', cpu: 'Time of the main thread' };

const DEMO_NOTES = [
    '- All copies of a demo have the same texts, and both sides can use again what they made for one of them. So 16 copies are not like 16 times as many different texts',
    '- `limited outside the main thread`: on average, its time is less than half of the time per frame. The GPU, or the process of Chrome for it, needs the rest. Both times are from different steps, so this is only a hint',
    '- If a single frame has more commands than Chrome takes at once, the main thread waits for it, and that is in its time. Nothing marks this here, unlike in the report about the scenes',
];

function describeSteps({ until, skip }) {
    const parts = 'in six parts that take turns for both times';
    const without = skip > 0 ? `. The first ${skip} steps of each part do not count` : '';
    const few = 'A demo that ends earlier has other steps, and if they are less than 300, each time has all of them, in a Chrome of its own';
    return `- Steps ${LAST_STEP / 2 + 1} to ${until} are measured, ${parts}${without}. ${few}`;
}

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

    /**
     * Whether the main thread has nothing to do most of the time, because of the GPU, or the process for it in browsers.
     * The mean counts here, as it does for the time per frame.
     */
    isLimitedElsewhere(group) {
        const { runs } = this.#countedOf(group);
        const mean = median(runs.map(({ result }) => meanOf(result.cpuUs) / 1000));
        return runs.length > 0 && mean < this.summary(group, 'time').median / 2;
    }
}

/**
 * @param data - from `exportData`
 * @param demos - those of demos.toml that the report is about, whether they were measured or not
 * @param ported - ids of the demos that the build of rpixi contains
 */
export function renderDemos(data, demos, ported) {
    const notPorted = (demo) => (ported.includes(demo.id) ? undefined : `not ported yet (needs ${demo.features.join('; ')})`);
    const known = new Set([...data.runs, ...data.disturbed].map(({ id }) => id.split('/')[0]));
    const missing = demos.filter(({ id }) => !known.has(id));
    const measured = demos.filter(({ id }) => known.has(id));
    const rows = measured.map((demo) => {
        const copies = copiesOf(data, demo);
        const asIs = new Results(data, `${demo.id}/1`);
        const enlarged = new Results(data, `${demo.id}/${copies}`, { isEnlarged: true });
        return { demo, copies, asIs, enlarged, notPorted: notPorted(demo) };
    });
    const { repetitions, more, until, skip } = data.options;
    const hasOwnSteps = until !== FULL_DEMOS.until || skip !== FULL_DEMOS.skip;
    const history = describeHistory(data.calibration);
    const parts = [
        '# Performance of the demos of the PixiJS website',
        '',
        ...trial(data, 3, hasOwnSteps ? ['other steps were measured than in a formal run'] : []),
        ...describeEnvironment(data),
        `- Repetitions: ${repetitions}.${more > 0 ? ` If the enlarged demos overlap or are apart by 5 to 15 %, ${more} others decide` : ''}`,
        '- Each value is the median of the repetitions, with the lowest and highest. If one is missing, nothing is compared',
        ...measurementNotes(data.runs),
        describeSteps(data.options),
        ...DEMO_NOTES,
        '',
        '## Overview',
        '',
        'Only from the enlarged demos. Near the limit are those that neither side takes twice as long for as for a single sprite. They are not compared. If only one side does, there is no ratio.',
        '',
        ...leftOut(data, rows),
        ...overview(rows, demos),
        ...(history.length > 0 ? ['## Calibration', '', ...history] : []),
    ];
    for (const [metric, title] of Object.entries(METRICS)) {
        parts.push(`## Enlarged: ${title.toLowerCase()} in ms`, '');
        const list = rows.map((row) => [row.demo.id, row.copies ?? '–', ...pairCells(row.enlarged, metric), notesOf(data, row)]);
        parts.push(table(['Demo', 'Copies', ...PAIR_HEAD, 'Notes'], list), '');
    }
    parts.push('## As they are: time of the main thread in ms', '');
    const asTheyAre = rows.map((row) => [row.demo.id, ...pairCells(row.asIs, 'cpu'), cellOf(gapsOf(data, row.demo, 1, row.asIs))]);
    parts.push(table(['Demo', ...PAIR_HEAD, 'Notes'], asTheyAre), '');
    parts.push('## As they are: draw calls in the last step', '');
    parts.push(table(['Demo', ...ALL], measured.map((demo) => [demo.id, ...ALL.map((group) => drawsOf(data, demo, group))])), '');
    parts.push(...disturbedRuns(data));
    if (missing.length > 0) {
        const list = missing.map((demo) => `- ${demo.id}: ${notPorted(demo) ?? 'not measured yet'}`);
        parts.push('## Not measured', '', ...list, '');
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

/** Demos that hardly take PixiJS any time are counted apart. demos.toml says which, whatever they take today. */
function overview(rows, demos) {
    const enlarged = rows.filter(({ copies }) => copies);
    const [light, usual] = [true, false].map((isLight) => enlarged.filter(({ demo }) => (demo.light ?? false) === isLight));
    const keys = Object.keys(METRICS).flatMap((metric) => PAIRS.map((pair) => ({ metric, pair })));
    const verdictsOf = (rows, { metric, pair }) =>
        rows.flatMap(({ demo, enlarged }) => {
            const result = enlarged.compare(pair, metric);
            return result ? [{ id: demo.id, ours: pair[0], what: METRICS[metric].toLowerCase(), ...result }] : [];
        });
    const lines = (rows, needs) => keys.map((key) => overviewOf(verdictsOf(rows, key), key, needs));
    const slower = (rows, heading) => describeSlower(keys.flatMap((key) => verdictsOf(rows, key)), heading);
    // With one copy, it is the same as enlarged.
    const asIs = rows.filter(({ copies }) => copies !== 1).flatMap(({ demo, asIs }) =>
        PAIRS.flatMap((pair) => {
            const result = asIs.compare(pair, 'cpu');
            return result ? [{ id: demo.id, ours: pair[0], what: METRICS.cpu.toLowerCase(), ...result }] : [];
        }),
    );
    const head = ['', 'P-GL needs', 'Demos', 'Faster', 'No significant difference', 'Slower', 'Near the limit', 'Geometric mean'];
    return [
        table(head, [...lines(usual, '4 ms or more'), ...(light.length > 0 ? lines(light, 'less') : [])]),
        '',
        ...notCompared(rows, demos),
        ...slower(usual, 'Where rpixi is slower'),
        ...(light.length > 0 ? slower(light, 'Where rpixi is slower, with the demos that P-GL needs less than 4 ms for') : []),
        ...describeSlower(asIs, 'Not counted above, where rpixi is slower with the demos as they are'),
    ];
}

/** Demos that PixiJS can run, but that are not in the numbers above. Nobody may take them for demos where rpixi is fast. */
function notCompared(rows, demos) {
    const list = PAIRS.flatMap((pair) => {
        const possible = demos.filter((demo) => demo[CELLS[pair[1]]] === 'run');
        const ids = possible.map(({ id }) => id).filter((id) => !rows.find(({ demo }) => demo.id === id)?.enlarged.compare(pair, 'time'));
        return ids.length > 0 ? [`- ${pair.join(' and ')}, ${ids.length} of ${possible.length}: ${ids.join(', ')}`] : [];
    });
    return list.length > 0 ? ['Not compared, for the reasons below, so rpixi may be slower there as well:', '', ...list, ''] : [];
}

function overviewOf(verdicts, { metric, pair }, needs) {
    const count = (verdict) => verdicts.filter((one) => one.verdict === verdict).length;
    const ratios = verdicts.flatMap(({ ratio }) => ratio ?? []);
    const short = verdicts.length - count('near') - ratios.length;
    const mean = ratios.length > 0 ? `${geometricMean(ratios).toFixed(2)}× as fast` : '–';
    const without = short > 0 ? `, without ${short} that ${short > 1 ? 'are' : 'is'} too short for a ratio` : '';
    const name = `${METRICS[metric]}, ${pair.join(' and ')}`;
    return [name, needs, verdicts.length, count('faster'), countLonger(verdicts, 'same'), count('slower'), countNear(verdicts), mean + without];
}

function drawsOf(data, demo, group) {
    const run = data.runs.find((run) => run.id === `${demo.id}/1` && run.group === group && run.metric === 'draws');
    return run?.result.counts?.at(-1).all ?? run?.result.stats.at(-1) ?? '–';
}

/** Why something is missing, and what a reader has to know about the numbers. */
function notesOf(data, { demo, copies, enlarged, notPorted }) {
    const notes = notPorted ? [`rpixi: ${notPorted}`] : [];
    for (const group of ALL) {
        const state = demo[CELLS[group]];
        if (state === 'unsupported') notes.push(`${group}: PixiJS does not support it`);
        if (state === 'n/a') notes.push(`${group}: n/a, ${demo.not_applicable}`);
    }
    notes.push(...gapsOf(data, demo, copies, enlarged));
    for (const pair of PAIRS.filter((pair) => enlarged.isUndecided(pair))) {
        notes.push(`${pair.join(' and ')} are close, and the ${data.options.more} repetitions that decide are missing`);
    }
    if (demo.adapted) notes.push(`adapted: ${demo.adapted}`);
    if (demo.enlarge === 'canvas' && copies > 1) notes.push(`one copy on a canvas with ${copies} times the pixels`);
    for (const { copies, reason } of demo.copies_failed ?? []) notes.push(`PixiJS fails with ${copies} copies: ${reason}`);
    if (demo.light) notes.push('P-GL needs less than 4 ms even so, and it is counted apart');
    const limited = ALL.filter((group) => enlarged.isLimitedElsewhere(group));
    if (limited.length > 0) notes.push(`limited outside the main thread: ${limited.join(', ')}`);
    return cellOf(notes);
}

const cellOf = (notes) => notes.join('; ').replaceAll('|', '\\|') || '–';
const firstLine = (text) => text.split('\n')[0];
const resultsOf = (data, demo, group, metric) =>
    data.runs.filter((run) => run.id === demo.id && run.group === group && run.metric === metric);

/** The groups that were not measured with so many copies, or not often enough, and why. */
function gapsOf(data, demo, copies, results) {
    return ALL.flatMap((group) => {
        const refused = resultsOf(data, demo, group, 'picture').find(({ result }) => result.problem);
        if (refused) return [`${group}: not measured, ${firstLine(refused.result.problem)}`];
        const { count, wanted } = results.progress(group);
        if (count >= wanted) return [];
        const disturbed = data.disturbed.filter((run) => run.id === `${demo.id}/${copies}` && run.group === group);
        // Whatever came last, because a group that was left out can be measured on another day.
        const last = [...resultsOf(data, demo, group, 'calibration'), ...disturbed].sort((a, b) => (a.time < b.time ? -1 : 1)).at(-1);
        const why = last && firstLine(last.problem ?? last.result.problem);
        if (count === 0) return why ? [`${group}: not measured, ${why}`] : [];
        return [`${group}: only ${count} of ${wanted} repetitions${why ? `, ${why}` : ''}`];
    });
}

/** The groups that no calibration was right for when the turn of a demo came, and that are still missing there. */
function leftOut(data, rows) {
    const isMissing = ({ count, wanted }) => count < wanted;
    return ALL.flatMap((group) => {
        const ofGroup = rows.flatMap(({ demo, copies, asIs, enlarged }) => {
            const last = resultsOf(data, demo, group, 'calibration').at(-1);
            const results = copies ? [asIs, enlarged] : [asIs];
            return last && results.some((one) => isMissing(one.progress(group))) ? [{ demo, problem: last.result.problem }] : [];
        });
        if (ofGroup.length === 0) return [];
        const [{ demo, problem }] = ofGroup;
        return [`**${group} was left out**, of ${ofGroup.length} demos from ${demo.id} on: ${firstLine(problem)}.`, ''];
    });
}
