// Turns raw data into tables. Everything that is concluded here follows from the rules in stats.mjs.

import { GROUPS, PAIRS, WITH_GPU_TIMES, isNative } from './groups.mjs';
import {
    CLOCK_MS,
    compare,
    expectedOf,
    meanOf,
    median,
    medianOf,
    merge,
    objectsWithin,
    quantileOf,
    summarize,
    waitingShare,
} from './stats.mjs';

const ALL = Object.keys(GROUPS);
const IN_BROWSERS = ALL.filter((group) => !isNative(group));

/**
 * What is published: the runs that count, and why others do not.
 *
 * @param fingerprints - of everything as it is now, by the id of a case. Results of anything else are left out, and so are
 *     those with other options than the last ones
 * @param calibration - from calibrate.mjs, of the same build. Left out if it was another browser
 */
export function exportData({ runs, environment, fingerprints, calibration }) {
    const made = runs.filter(({ id, fingerprint }) => {
        if (environment?.build?.spine && (id === 'start' || id === 'size')) return false;
        return fingerprints.has(id) && fingerprints.get(id) === fingerprint;
    });
    const options = made.at(-1)?.options;
    const current = made.filter((run) => JSON.stringify(run.options) === JSON.stringify(options));
    const plain = ({ options, ...run }) => run;
    // Pictures that were refused are compared again later, and only the last time counts.
    const pictures = new Map();
    for (const run of current) if (run.metric === 'picture') pictures.set(`${run.id} ${run.group}`, run);
    const isLast = (run) => run.metric !== 'picture' || pictures.get(`${run.id} ${run.group}`) === run;
    return {
        environment,
        calibration: calibration?.options.chrome === options?.chrome ? calibration : undefined,
        options,
        runs: current.filter((run) => !run.problem && isLast(run)).map(plain),
        // With their times, so that everybody can see what the rules have left out.
        disturbed: current.filter((run) => run.problem).map(plain),
    };
}

/** Results by case, metric and group. */
function sort(runs) {
    const cases = new Map();
    for (const { id, metric, group, result } of runs) {
        if (!cases.has(id)) cases.set(id, {});
        const groups = (cases.get(id)[metric] ??= {});
        (groups[group] ??= []).push(result);
    }
    return cases;
}

const VALUES = {
    time: (result) => result.frameMs,
    cpu: (result) => medianOf(result.cpuUs) / 1000,
    change: (result) => result.changeMs,
    draw: (result) => result.drawMs,
    held: (result) => result.heldMs,
    page: (result) => result.used?.page,
    gpuProcess: (result) => result.used?.gpu,
    used: (result) => result.used && result.used.page + result.used.gpu,
    waiting: (result) => result.used && (waitingShare(meanOf(result.cpuUs) / 1000, result.used.page) ?? 0),
    gpu: (result) => medianOf(result.gpuUs) / 1000,
    start: (result) => result.firstFrameMs,
};

export function formatMs(ms) {
    return ms >= 100 ? ms.toFixed(0) : ms >= 10 ? ms.toFixed(1) : ms >= 1 ? ms.toFixed(2) : ms.toFixed(3);
}

export function formatSummary(summary) {
    if (!summary) return '–';
    if (summary.count === 1) return formatMs(summary.median);
    return `${formatMs(summary.median)} (${formatMs(summary.min)}–${formatMs(summary.max)})`;
}

/**
 * Compares a pair of groups. `undefined` unless both have all repetitions: what did not fail is not a sample of what was
 * asked for.
 *
 * @param byGroup - summaries
 * @param pair - ours and theirs
 * @param rule.clockMs - see `compare`
 * @param rule.floor - of the calibration, for the time per frame. If both take less than twice as long, the verdict is
 *     `near`. If only one of them does, it is certain which is faster, but not how many times, so there is no ratio
 * @param rule.waits - waiting shares for this scene, or `isUnknown` if calibration failed. Only for the main thread
 * @returns only the reason if either side waited or waiting cannot be determined. Otherwise what `compare` returns,
 *     and `isLonger` to indicate whether ours takes longer
 */
export function compareAll(byGroup, pair, repetitions, { clockMs, floor, waits } = {}) {
    const [ours, theirs] = pair.map((group) => byGroup[group]);
    if (![ours, theirs].every((summary) => summary?.count >= repetitions)) return undefined;
    if (pair.some((group) => waits?.[group]?.median > 0)) return { verdict: 'waiting' };
    if (pair.some((group) => waits?.[group]?.isUnknown)) return { verdict: 'unknown' };
    const result = { ...compare(ours, theirs, { clockMs }), isLonger: ours.median > theirs.median };
    // One limit for both. With a limit of its own, rpixi could hide what every frame costs it, whatever is drawn.
    const floors = pair.flatMap((group) => floor?.[group]?.frame ?? []);
    const near = [ours, theirs].filter(({ median }) => floors.length > 0 && median < 2 * Math.min(...floors));
    if (near.length > 0) result.ratio = undefined;
    return near.length < 2 ? result : { ...result, verdict: 'near' };
}

export function formatVerdict(result) {
    if (!result) return '–';
    if (result.verdict === 'waiting') return 'not compared (waiting)';
    if (result.verdict === 'unknown') return 'not compared (waiting unknown)';
    if (result.verdict === 'near') {
        return `near the limit of measuring, ${result.difference.toFixed(3)} ms ${result.isLonger ? 'longer' : 'shorter'}`;
    }
    if (result.verdict === 'same') return 'no significant difference';
    if (!result.ratio) return `**${result.difference.toFixed(3)} ms ${result.verdict}**`;
    const times = Math.max(result.ratio, 1 / result.ratio);
    return `**${times.toFixed(times < 10 ? 2 : 0)}× ${result.verdict}**`;
}

export const table = (head, rows) =>
    [head, head.map((_, i) => (i === 0 ? '---' : '---:')), ...rows].map((row) => `| ${row.join(' | ')} |`).join('\n');

export const isNumber = (value) => value !== undefined && Number.isFinite(value);

/** One row with both pairs and the desktop. */
function pairRow(name, byGroup, repetitions, rule) {
    const row = [name];
    for (const pair of PAIRS) {
        const [ours, theirs] = pair;
        const verdict = formatVerdict(compareAll(byGroup, pair, repetitions, rule));
        row.push(formatSummary(byGroup[theirs]), formatSummary(byGroup[ours]), verdict);
    }
    return [...row, formatSummary(byGroup['R-N'])];
}

const GPU_HEADING =
    'Time of the GPU per frame in ms, and the number of passes. It also depends on the pauses between the frames, so it does not tell which side is faster:';

const HELD_HEADING =
    'How long the same takes on the main thread while the GPU still has the frame before, in ms. The browser can let the thread wait then, and nothing tells waiting from work, so this is not compared:';

const USED_HEADING =
    'What the processes of Chrome use of the processor per frame, in ms: that of the page, and the one for the GPU. All threads count, also those that collect garbage or compile. The processor slows down while they wait, so the longer they wait, the more it is. It only tells which process has the work, and is not compared:';

const PAIR_HEAD = ['P-GPU', 'R-GPU', 'R-GPU is', 'P-GL', 'R-GL', 'R-GL is', 'R-N'];

/**
 * @param data - from `exportData`
 * @param scenes - from cases.mjs
 */
export function renderReport(data, scenes) {
    const { environment, options, runs, calibration } = data;
    const { repetitions } = options;
    const cases = sort(runs);
    const verdicts = [];
    // What the tables compare as well, but the overview does not count.
    const apart = [];
    const missing = [];
    const waiting = [];
    const usesMore = [];
    const unknownUse = IN_BROWSERS.filter((group) => runs.some((run) => run.group === group && run.result.usedProblem));
    const { frames, minMs, warmUp } = options;
    const parts = [
        '# Performance of rpixi and PixiJS',
        '',
        ...trial(data, 5),
        ...describeEnvironment(data),
        ...describeBatches(runs),
        ...describeUnknownUse(runs),
        `- ${repetitions} repetitions of at least ${frames} frames and ${minMs / 1000} s, after ${warmUp.minMs / 1000} to ${warmUp.maxMs / 1000} s of warming up`,
        '- Each value is the median of the repetitions, with the lowest and highest. If one is missing, nothing is compared',
        ...measurementNotes(runs),
        '',
        ...describeCalibration(calibration),
    ];

    const summaries = (metric, name = metric) => (id) => {
        const byGroup = {};
        for (const [group, results] of Object.entries(cases.get(id)?.[metric] ?? {})) {
            // A later calibration cannot supply the missing process times of an earlier repetition.
            if (name === 'waiting' && results.some((result) => result.usedProblem)) {
                byGroup[group] = { isUnknown: true };
                continue;
            }
            const values = results.map(VALUES[name]).filter(isNumber);
            if (values.length > 0) byGroup[group] = summarize(values);
        }
        return byGroup;
    };
    const [time, cpu, gpu] = [summaries('time'), summaries('time', 'cpu'), summaries('gpu')];
    const change = summaries('time', 'change');
    const draw = summaries('time', 'draw');
    const held = summaries('time', 'held');
    const [page, gpuProcess, used, waits] = ['page', 'gpuProcess', 'used', 'waiting'].map((name) => summaries('time', name));
    const ruleOf = (of, id) => {
        if (of === time) return { floor: calibration?.floor };
        return { clockMs: CLOCK_MS, waits: of === cpu ? waits(id) : undefined };
    };

    for (const { name, title, measures, variants = {}, isCalibration } of isIn(scenes, cases)) {
        parts.push(`## ${title}`, '', measures, '');
        for (const variant of Object.keys(variants)) {
            const ids = [...cases.keys()].filter((id) => id.startsWith(`${name}/${variant}/`));
            ids.sort((a, b) => countOf(a) - countOf(b));
            if (ids.length === 0) continue;
            parts.push(`### ${title}: ${variant}`, '');
            const rows = (of) => {
                const measured = ids.filter((id) => Object.keys(of(id)).length > 0);
                return measured.map((id) => pairRow(countOf(id), of(id), repetitions, ruleOf(of, id)));
            };
            const hasChanges = name !== 'spine' && ids.some((id) => Object.values(change(id)).some((summary) => summary.median > CLOCK_MS));
            const section = (heading, list, head = PAIR_HEAD) => {
                if (list.length > 0) parts.push(heading, '', table(['Objects', ...head], list), '');
            };
            section('Time per frame in ms, drawn as fast as possible:', rows(time));
            section('Time of the main thread per frame in ms, with one frame at a time:', rows(cpu));
            const waitingHere = ids.flatMap((id) => describeWaiting(id, waits(id)));
            waiting.push(...waitingHere);
            if (waitingHere.length > 0) parts.push(WAITING, '', ...waitingHere.map((entry) => `- ${entry}`), '');
            if (name === 'spine') {
                const split = ids.flatMap((id) => {
                    const poses = change(id);
                    const drawings = draw(id);
                    return ALL.filter((group) => poses[group] || drawings[group]).map((group) =>
                        [countOf(id), group, formatSummary(poses[group]), formatSummary(drawings[group])]);
                });
                section('Main thread per isolated frame. Each column has its own median, so the two may not add up to the total.',
                    split, ['Group', 'Pose update (ms)', 'Draw and submit (ms)']);
            }
            if (hasChanges) section('Of this, for changing the scene, before it is drawn:', rows(change));
            section('95 and 99 % of these frames took the main thread less than, in ms:', percentileRows(cases, ids), ALL);
            section(HELD_HEADING, heldRows(ids, held), ALL);
            const usedHead = IN_BROWSERS.flatMap((group) => [`${group}, page`, `${group}, GPU process`]);
            section(USED_HEADING, usedRows(ids, page, gpuProcess), usedHead);
            usesMore.push(...ids.flatMap((id) => describeUsesMore(id, used(id), repetitions)));
            section(GPU_HEADING, gpuRows(cases, ids, gpu), WITH_GPU_TIMES);
            section('Draw calls per frame:', drawRows(cases, ids), ALL);
            section('Memory in MB, of the page and of the GPU process:', memoryRows(cases, ids), ALL);
            const most = mostObjects(ids, time, repetitions);
            if (most) parts.push(`Objects at 60 frames per second: ${most}.`, '');
            const counted = isCalibration ? apart : verdicts;
            const compared = [['time per frame', time, counted], ['main thread', cpu, counted]];
            if (hasChanges) compared.push(['changing the scene', change, apart]);
            for (const id of ids) {
                for (const [what, of, list] of compared) {
                    for (const pair of PAIRS) {
                        const verdict = compareAll(of(id), pair, repetitions, ruleOf(of, id));
                        if (verdict?.verdict === 'waiting' || verdict?.verdict === 'unknown') continue;
                        if (verdict) list.push({ id, what, ours: pair[0], ...verdict });
                        else if (of === time && pair.some((group) => time(id)[group])) missing.push(`${id} with ${pair.join(' and ')}`);
                    }
                }
            }
        }
    }
    for (const pair of PAIRS) {
        const verdict = compareAll(summaries('start')('start'), pair, repetitions);
        if (verdict) apart.push({ id: 'First frame', what: 'from the start of the navigation', ours: pair[0], ...verdict });
    }
    parts.push(...startAndSize(cases, repetitions), ...overview({ verdicts, apart, missing, waiting, usesMore, unknownUse }), ...notMeasured(scenes, cases));
    parts.push(...incomplete(data), ...refusedPictures(runs), ...disturbedRuns(data));
    return `${parts.join('\n').trimEnd()}\n`;
}

const countOf = (id) => Number(id.split('/').at(-1));
const isIn = (scenes, cases) => scenes.filter(({ name }) => [...cases.keys()].some((id) => id.startsWith(`${name}/`)));

/**
 * Says so if nothing can be concluded.
 *
 * @param reasons - what is known already
 */
export function trial({ options, calibration }, repetitions, reasons = []) {
    reasons = [...reasons];
    if (options.repetitions < repetitions) reasons.push('it was too short');
    if (options.headless) reasons.push('there was no window');
    if (!calibration) reasons.push('this build was not calibrated');
    // What the processes use is only told, and is left out then.
    else if (!calibration.checks.every((check) => check.isRight || check.metric === 'processes')) reasons.push('the calibration has found something wrong');
    return reasons.length > 0 ? [`> **Only a trial**, because ${reasons.join(', and ')}. Nothing can be concluded from it.`, ''] : [];
}

/** Older runs did not record the state of the renderer's own scheduler. */
export function measurementNotes(runs) {
    const measured = runs.filter(({ metric }) => ['time', 'draws', 'gpu', 'memory', 'start'].includes(metric));
    const unverified = measured.filter(({ result }) => result?.scheduledGc !== false);
    const notes = [];
    if (unverified.length > 0) {
        notes.push(`- The renderer's scheduled resource collection was not confirmed off in ${unverified.length} of ${measured.length} runs`);
    } else if (measured.length > 0) {
        notes.push('- Scheduled resource collection was off in every measured renderer. Browser heap collection remains independent');
    }
    return [...notes, '- R-N is another platform. It is not comparable with PixiJS'];
}

export function describeEnvironment({ environment, options }) {
    const { processor, cores, gpuCores, memoryGb, system, displays = [], build } = environment;
    const changes = build.hasChanges ? ' with changes that are not committed' : '';
    return [
        `- ${processor}, ${cores} cores, ${gpuCores ?? '?'} GPU cores, ${memoryGb} GB, ${system}, ${displays[0] ?? 'no display'}`,
        `- ${options.chrome}, PixiJS ${options.pixi}, rpixi at ${build.commit}${changes}`,
        build.spine
            ? '- The benchmark build includes Spine. Startup and download size require the default build.'
            : '- The default benchmark build omits Spine.',
        `- ${build.rustc}, ${build.hasSimd ? 'with' : 'without'} SIMD, \`wasm-opt ${build.wasmOpt}\`, and this profile: \`${settingsOf(build.profile)}\``,
    ];
}

/** What one draw call can take at most, which decides how many there are. It depends on the device. */
function describeBatches(runs) {
    const ofGroup = (group) => runs.find((run) => run.group === group && run.result.texturesPerBatch)?.result.texturesPerBatch;
    const list = ALL.filter(ofGroup).map((group) => `${group} ${ofGroup(group)}`);
    return list.length > 0 ? [`- Textures in a batch: ${list.join(', ')}`] : [];
}

/** Why it is not known what the processes use, and what else is not known then. */
function describeUnknownUse(runs) {
    return IN_BROWSERS.flatMap((group) => {
        const timed = runs.filter((run) => run.group === group && run.metric === 'time');
        const without = timed.filter(({ result }) => result.usedProblem);
        if (without.length === 0) return [];
        const problems = [...new Set(without.map(({ result }) => result.usedProblem))].join('; ');
        const missing = `What the processes of Chrome use is missing for ${group}, in ${without.length} of ${timed.length} runs: ${problems}`;
        return [`- ${missing}. The report omits the main thread comparison for each affected pair. The time per frame still counts`];
    });
}

/** The levels of optimization and so on, as Cargo.toml has them, in one line. */
function settingsOf(profile = '') {
    const lines = profile.split('\n').filter((line) => line && !line.startsWith('#'));
    return lines.join(', ').replaceAll('],', ']');
}

const momentOf = (time) => `${time.slice(0, 16).replace('T', ' ')} UTC`;

/** What was found out before, so that everybody can see how far the times can be trusted. */
function describeCalibration(calibration) {
    if (!calibration) return [];
    const { checks, floor, history } = calibration;
    const isKept = ({ time }) => time !== history.at(-1).time;
    const rows = checks.map((check) => {
        const { name, group, value, isRight, time } = check;
        return [name, group, expectedOf(check), value.toFixed(2), isRight ? 'yes' : '**no**', `${momentOf(time)}${isKept(check) ? ', kept' : ''}`];
    });
    const kept = ['What is kept is from an earlier calibration of this build, because the last one did not measure it.', ''];
    const floors = ALL.filter((group) => floor[group]);
    return [
        '## Calibration',
        '',
        table(['Known difference', 'Group', 'x is', 'Measured', 'Right', 'When'], rows),
        '',
        ...(checks.some(isKept) ? kept : []),
        'What a frame with a single sprite takes, in ms. The lower one of PixiJS and rpixi is the limit of measuring for both: if neither takes twice as long per frame, they are not compared, and if only one does, there is no ratio.',
        '',
        table(['', ...floors], [
            ['Time per frame', ...floors.map((group) => formatMs(floor[group].frame))],
            ['Time of the main thread', ...floors.map((group) => formatMs(floor[group].cpu))],
        ]),
        '',
        ...describeIdle(calibration),
        ...describeHistory(calibration),
    ];
}

/** All calibrations of this build. One that was only right the second time says something about the machine. */
export function describeHistory({ history = [] } = {}) {
    const list = history.map(({ time, groups, problems }) => {
        const wrong = problems.map(({ group, metric, problem }) => `**${group}**, ${metric}, ${problem}`);
        return `- ${momentOf(time)}, ${groups.join(', ')}: ${wrong.join('; ') || 'everything was right'}`;
    });
    if (list.length === 0) return [];
    const head =
        'Every calibration of this build. What was wrong was not measured until another one was right. If something disturbed ' +
        'one, what the one before had found still counted:';
    return [head, '', ...list, ''];
}

/** Why times of the GPU are not compared. */
function describeIdle({ idle }) {
    if (!idle || Object.keys(idle.factors).length === 0) return [];
    const factors = Object.entries(idle.factors).map(([group, factor]) => `${factor.toFixed(2)} times as long with ${group}`);
    return [`With ${idle.ms} ms more between the frames, the GPU takes ${factors.join(', and ')}, for the same work.`, ''];
}

function gpuRows(cases, ids, gpu) {
    const cell = (id, group) => {
        const passes = cases.get(id).gpu?.[group]?.[0].passes;
        return `${formatSummary(gpu(id)[group])}${passes ? `, ${passes} ${passes === 1 ? 'pass' : 'passes'}` : ''}`;
    };
    return ids.filter((id) => cases.get(id).gpu).map((id) => [countOf(id), ...WITH_GPU_TIMES.map((group) => cell(id, group))]);
}

function heldRows(ids, held) {
    const measured = ids.filter((id) => Object.keys(held(id)).length > 0);
    return measured.map((id) => [countOf(id), ...ALL.map((group) => formatSummary(held(id)[group]))]);
}

function usedRows(ids, page, gpuProcess) {
    const measured = ids.filter((id) => Object.keys(page(id)).length > 0);
    const cells = (id, group) => [page, gpuProcess].map((of) => formatSummary(of(id)[group]));
    return measured.map((id) => [countOf(id), ...IN_BROWSERS.flatMap((group) => cells(id, group))]);
}

const WAITING =
    'The page used less CPU time than the elapsed time on its main thread. Chrome may have waited for commands from the same frame to finish. The following groups show the estimated minimum share spent waiting.';

/** @param byGroup - only a measured positive median identifies waiting */
function describeWaiting(id, byGroup) {
    const groups = Object.entries(byGroup).filter(([, { median }]) => median > 0);
    return groups.map(([group, { median }]) => `${id}, ${group}, ${(100 * median).toFixed(0)} %`);
}

/** Where both processes together use more with rpixi, by whatever little. */
function describeUsesMore(id, byGroup, repetitions) {
    return PAIRS.flatMap((pair) => {
        const [ours, theirs] = pair.map((group) => byGroup[group]);
        if (![ours, theirs].every((summary) => summary?.count >= repetitions) || ours.median <= theirs.median) return [];
        return [`- ${id}, ${pair[0]}: ${formatMs(ours.median)} ms instead of ${formatMs(theirs.median)}`];
    });
}

function percentileRows(cases, ids) {
    const cell = (results) => {
        const times = merge((results ?? []).map(({ cpuUs }) => cpuUs));
        return times.length > 0 ? [0.95, 0.99].map((share) => formatMs(quantileOf(times, share) / 1000)).join(' / ') : '–';
    };
    return ids.filter((id) => cases.get(id).time).map((id) => [countOf(id), ...ALL.map((group) => cell(cases.get(id).time[group]))]);
}

function drawRows(cases, ids) {
    const cell = (results) => {
        const last = results?.[0];
        if (!last) return '–';
        if (last.stats) return `${last.stats.at(-1)}`;
        const { all, indexed, instanced, bundled } = last.counts.at(-1);
        const details = Object.entries({ indexed, instanced, bundled }).filter(([, count]) => count > 0);
        return details.length > 0 ? `${all} (${details.map(([name, count]) => `${count} ${name}`).join(', ')})` : `${all}`;
    };
    return ids.filter((id) => cases.get(id).draws).map((id) => [countOf(id), ...ALL.map((group) => cell(cases.get(id).draws[group]))]);
}

function memoryRows(cases, ids) {
    const megabytes = (values) => (values.length > 0 ? (median(values) / 1024 ** 2).toFixed(0) : '–');
    const cell = (results) => {
        const processes = (results ?? []).map((result) => result.processes);
        const names = ['desktop', 'renderer', 'gpu'].filter((name) => processes.some((one) => isNumber(one[name])));
        return names.map((name) => megabytes(processes.map((one) => one[name]).filter(isNumber))).join(' + ') || '–';
    };
    return ids.filter((id) => cases.get(id).memory).map((id) => [countOf(id), ...ALL.map((group) => cell(cases.get(id).memory[group]))]);
}

function mostObjects(ids, time, repetitions) {
    const texts = ALL.flatMap((group) => {
        const points = ids.filter((id) => time(id)[group]?.count >= repetitions).map((id) => [countOf(id), time(id)[group].median]);
        const most = objectsWithin(points);
        if (!most) return [];
        if (most.count) return [`${group} ${most.count.toLocaleString('en')}`];
        return [`${group} ${most.above ? 'more' : 'less'} than ${(most.above ?? most.below).toLocaleString('en')}`];
    });
    return texts.join(', ');
}

function startAndSize(cases, repetitions) {
    const parts = [];
    const start = cases.get('start')?.start;
    if (start) {
        const groups = Object.entries(start).map(([group, results]) => [group, summarize(results.map(VALUES.start))]);
        const head = ['', ...PAIR_HEAD];
        parts.push('## First frame', '', 'Milliseconds from the start of the navigation, in a new Chrome. R-N starts a program instead.', '');
        parts.push(table(head, [pairRow('First frame', Object.fromEntries(groups), repetitions)]), '');
    }
    const size = cases.get('size')?.size;
    if (size) {
        const files = Object.entries(Object.values(size)[0][0]);
        const rows = files.map(([name, { raw, gzip, brotli }]) => [name, ...[raw, gzip, brotli].map((n) => (n / 1024).toFixed(0))]);
        parts.push('## Download', '', 'In KB. rpixi includes the default scenes and the font libraries. PixiJS is complete and bundlers can leave out parts of it.', '');
        parts.push(table(['File', 'Raw', 'gzip', 'Brotli'], rows), '');
    }
    return parts;
}

/**
 * @param verdicts - what is counted
 * @param apart - what is not, but nobody may overlook where rpixi is slower
 * @param missing - comparisons for which one side has no complete result
 * @param waiting - from `describeWaiting`, because a time that is not only work says less about the work
 * @param usesMore - from `describeUsesMore`
 * @param unknownUse - the groups for which nothing tells the last two
 */
function overview({ verdicts, apart, missing, waiting, usesMore, unknownUse }) {
    if (verdicts.length + apart.length === 0) return [];
    const count = (verdict) => verdicts.filter((one) => one.verdict === verdict).length;
    const near = count('near');
    const unknown = unknownUse.length > 0
        ? `Some runs of ${unknownUse.join(', ')} lack the process CPU data needed to detect waiting. ` +
          'The counts exclude the affected main thread comparisons. The reason is at the beginning.'
        : undefined;
    return [
        '## Overview',
        '',
        `Of ${verdicts.length - near} comparisons, rpixi is faster in ${count('faster')}, slower in ${count('slower')}, and ${countLonger(verdicts, 'same')} show no significant difference.${near > 0 ? ` Not compared, because they are near the limit of measuring: ${countNear(verdicts)}.` : ''}`,
        '',
        ...describeSlower(verdicts),
        ...describeSlower(apart, 'Not counted above, but slower as well'),
        ...(missing.length > 0 ? [`Not compared, because one side has no complete result: ${missing.join(', ')}.`, ''] : []),
        ...(waiting.length > 0 ? ['The counts exclude main thread comparisons where either side waited.', '', ...waiting.map((entry) => `- ${entry}`), ''] : []),
        ...(usesMore.length > 0 ? ['Not compared, but the processes of Chrome together use more of the processor with rpixi here, per frame:', '', ...usesMore, ''] : []),
        ...(unknown ? [unknown, ''] : []),
        'Memory, downloads, draw calls, times of the GPU, and the slowest frames are only in the tables. Nothing here tells where rpixi needs more of them.',
        '',
    ];
}

/** Scenes and variants without any result, because a reader cannot know that there are more. */
function notMeasured(scenes, cases) {
    const ids = [...cases.keys()];
    const list = scenes.filter(({ isCalibration }) => !isCalibration).flatMap(({ name, title, missing, variants = {} }) => {
        if (missing) return [`- ${title}: not written yet, ${missing}`];
        const left = Object.keys(variants).filter((variant) => !ids.some((id) => id.startsWith(`${name}/${variant}/`)));
        return left.map((variant) => `- ${title}: ${variant}`);
    });
    return list.length > 0 ? ['## Not measured', '', ...list, ''] : [];
}

/** How many have this verdict, and for how many of them rpixi takes longer, if there are any. */
export function countLonger(verdicts, verdict) {
    const all = verdicts.filter((one) => one.verdict === verdict);
    const longer = all.filter(({ isLonger }) => isLonger).length;
    return longer > 0 ? `${all.length} (rpixi takes longer for ${longer})` : `${all.length}`;
}

/** Says how many take rpixi longer, because nobody would expect that among those that are not compared. */
export function countNear(verdicts) {
    const near = verdicts.filter(({ verdict }) => verdict === 'near');
    return near.length > 0 ? `${near.length}, of which rpixi takes longer for ${near.filter(({ isLonger }) => isLonger).length}` : '0';
}

/**
 * Lists everything that takes rpixi longer, also if there is no ratio, or if it is near the limit of measuring.
 *
 * @param verdicts - results of `compareAll`, each also with `id`, `ours`, a group, and `what` was measured
 */
export function describeSlower(verdicts, heading = 'Where it is slower') {
    if (verdicts.length === 0) return [];
    const slower = verdicts.filter(({ verdict }) => verdict === 'slower').sort((a, b) => (a.ratio ?? 1) - (b.ratio ?? 1));
    const near = verdicts.filter(({ verdict, isLonger }) => verdict === 'near' && isLonger);
    const list = [...slower, ...near].map(({ id, what, ours, ratio, difference, verdict }) => {
        const much = ratio ? `${(1 / ratio).toFixed(2)}×` : `${difference.toFixed(3)} ms more`;
        return `- ${id}, ${ours}, ${what}: ${much}${verdict === 'near' ? ', near the limit of measuring' : ''}`;
    });
    return list.length > 0 ? [`${heading}:`, '', ...list, ''] : [`${heading}: nowhere.`, ''];
}

/** What failed or was always disturbed, and why. Nothing is concluded from the repetitions that are there. */
function incomplete({ options, runs, disturbed }) {
    const keyOf = ({ id, group, metric }) => `${id} ${group} ${metric}`;
    const counts = Map.groupBy(runs, keyOf);
    const last = new Map(disturbed.map((run) => [keyOf(run), run]));
    const list = [...last].flatMap(([key, { metric, problem }]) => {
        const wanted = metric === 'draws' ? 1 : options.repetitions;
        const count = counts.get(key)?.length ?? 0;
        return count < wanted ? [`- ${key}: ${count} of ${wanted} repetitions, ${problem.split('\n')[0]}`] : [];
    });
    return list.length > 0 ? ['## Not measured completely', '', ...list, ''] : [];
}

function refusedPictures(runs) {
    const refused = runs.filter(({ metric, result }) => metric === 'picture' && result.problem);
    if (refused.length === 0) return [];
    const list = refused.map(({ id, group, result }) => `- ${id} ${group}: ${result.problem}`);
    return ['## Not measured, because the pictures differ', '', ...list, ''];
}

/** @param uses - what `Watcher.since` says about one resource, of every run */
function describeUse(uses) {
    if (uses.length === 0) return '–';
    const most = Math.max(...uses.map((use) => use.most));
    return `${median(uses.map(({ mean }) => mean)).toFixed(0)}, at most ${most.toFixed(0)}`;
}

/** How often each group had to be measured again and why, and what came out when it did not count. */
export function disturbedRuns({ runs, disturbed }) {
    const isTimed = ({ metric }) => ['time', 'gpu', 'start'].includes(metric);
    const counted = runs.filter(isTimed);
    if (counted.length === 0) return [];
    const rows = ALL.map((group) => {
        const again = disturbed.filter((run) => isTimed(run) && run.group === group);
        const own = counted.filter((run) => run.group === group);
        const pauses = again.filter((run) => run.problem.includes('a frame took'));
        const use = ['cpu', 'gpu'].map((resource) => describeUse(own.flatMap(({ conditions }) => conditions?.others?.[resource] ?? [])));
        const windows = describeUse(own.flatMap(({ conditions }) => conditions?.others?.gpu?.windows ?? []));
        return [group, own.length, again.length, pauses.length, own.filter((run) => run.pause).length, ...use, windows];
    });
    const head = ['Group', 'Runs that count', 'Did not count', 'of these, for a long frame', 'Counted with a long frame'];
    head.push('Others, % of a core', 'Others, % of the GPU', 'Window server, % of the GPU');
    const rules =
        'The same rules hold for all groups. The data has the times of these runs as well. The last columns tell what other ' +
        'programs used during the runs that count: the median, and the most at any time. The window server of macOS is apart, ' +
        'because it also puts our own window on the screen. Nothing is refused for it, and R-N has no window.';
    const parts = ['## Disturbed runs', '', rules, ''];
    parts.push(table(head, rows), '');
    const list = disturbed.filter(isTimed).map(({ id, group, metric, repetition, attempt, problem, result }) => {
        const value = result && VALUES[metric](result);
        const time = isNumber(value) ? `${formatMs(value)} ms, ` : '';
        return `- ${id} ${group} ${metric} #${repetition}, attempt ${attempt}: ${time}${problem.split('\n')[0]}`;
    });
    if (list.length > 0) parts.push(...list, '');
    return parts;
}
