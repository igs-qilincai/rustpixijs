// Turns raw data into tables. Everything that is concluded here follows from the rules in stats.mjs.

import { GROUPS, PAIRS } from './groups.mjs';
import { compare, median, objectsWithin, quantile, summarize } from './stats.mjs';

const ALL = Object.keys(GROUPS);

/** What is published: the runs that count, all with the latest builds and options, and why others do not. */
export function exportData(runs, environment) {
    const options = JSON.stringify(runs.at(-1)?.options);
    const isCurrent = (run) => JSON.stringify(run.options) === options;
    const sideOf = ({ id, group }) => `${group} ${id.split('/')[0]}`;
    const latest = new Map(runs.filter(isCurrent).map((run) => [sideOf(run), run.fingerprint]));
    const current = runs.filter((run) => isCurrent(run) && latest.get(sideOf(run)) === run.fingerprint);
    const plain = ({ options, ...run }) => run;
    return {
        environment,
        options: options && JSON.parse(options),
        runs: current.filter((run) => !run.problem).map(plain),
        disturbed: current.filter((run) => run.problem).map(({ result, ...run }) => plain(run)),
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
    cpu: (result) => median(result.cpuUs) / 1000,
    gpu: (result) => median(result.gpuUs) / 1000,
    start: (result) => result.firstFrameMs,
};

export function formatMs(ms) {
    return ms >= 100 ? ms.toFixed(0) : ms >= 10 ? ms.toFixed(1) : ms >= 1 ? ms.toFixed(2) : ms.toFixed(3);
}

function formatSummary(summary) {
    if (!summary) return '–';
    if (summary.count === 1) return formatMs(summary.median);
    return `${formatMs(summary.median)} (${formatMs(summary.min)}–${formatMs(summary.max)})`;
}

function formatVerdict(result) {
    if (!result) return '–';
    if (result.verdict === 'same') return 'no significant difference';
    if (!result.ratio) return `**${result.difference.toFixed(3)} ms ${result.verdict}**`;
    const times = Math.max(result.ratio, 1 / result.ratio);
    return `**${times.toFixed(times < 10 ? 2 : 0)}× ${result.verdict}**`;
}

const table = (head, rows) =>
    [head, head.map((_, i) => (i === 0 ? '---' : '---:')), ...rows].map((row) => `| ${row.join(' | ')} |`).join('\n');

const isNumber = (value) => value !== undefined && Number.isFinite(value);

/** One row with both pairs and the desktop. */
function pairRow(name, byGroup) {
    const row = [name];
    for (const [ours, theirs] of PAIRS) {
        const [left, right] = [byGroup[theirs], byGroup[ours]];
        row.push(formatSummary(left), formatSummary(right), formatVerdict(left && right && compare(right, left)));
    }
    return [...row, formatSummary(byGroup['R-N'])];
}

const PAIR_HEAD = ['P-GPU', 'R-GPU', 'R-GPU is', 'P-GL', 'R-GL', 'R-GL is', 'R-N'];

/**
 * @param data - from `exportData`
 * @param scenes - from cases.mjs
 */
export function renderReport(data, scenes) {
    const { environment, options, runs, disturbed } = data;
    const cases = sort(runs);
    const verdicts = [];
    const parts = ['# Performance of rpixi and PixiJS', ''];
    if (options.repetitions < 5 || options.headless) {
        parts.push('> **Only a trial.** It was too short, or without a window, so nothing can be concluded from it.', '');
    }
    parts.push(...describeEnvironment(environment, options, disturbed.length), '');

    const summaries = (metric, name = metric) => (id) => {
        const groups = Object.entries(cases.get(id)?.[metric] ?? {});
        const entries = groups.map(([group, results]) => [group, results.map(VALUES[name]).filter(isNumber)]);
        return Object.fromEntries(entries.filter(([, values]) => values.length > 0).map(([g, v]) => [g, summarize(v)]));
    };
    const [time, cpu, gpu] = [summaries('time'), summaries('time', 'cpu'), summaries('gpu')];

    for (const { name, title, measures, variants = {}, isCalibration } of isIn(scenes, cases)) {
        parts.push(`## ${title}`, '', measures, '');
        for (const variant of Object.keys(variants)) {
            const ids = [...cases.keys()].filter((id) => id.startsWith(`${name}/${variant}/`));
            ids.sort((a, b) => countOf(a) - countOf(b));
            if (ids.length === 0) continue;
            parts.push(`### ${title}: ${variant}`, '');
            const rows = (of) => ids.filter((id) => Object.keys(of(id)).length > 0).map((id) => pairRow(countOf(id), of(id)));
            const section = (heading, list, head = PAIR_HEAD) => {
                if (list.length > 0) parts.push(heading, '', table(['Objects', ...head], list), '');
            };
            section('Time per frame in ms, drawn as fast as possible:', rows(time));
            section('Time of the processor per frame in ms:', rows(cpu));
            section('95 and 99 % of all frames took the processor less than, in ms:', percentileRows(cases, ids), ALL);
            section('Time of the GPU per frame in ms:', rows(gpu));
            section('Draw calls per frame:', drawRows(cases, ids), ALL);
            section('Memory in MB, of the page and of the GPU process:', memoryRows(cases, ids), ALL);
            const most = mostObjects(ids, time);
            if (most) parts.push(`Objects at 60 frames per second: ${most}.`, '');
            for (const id of isCalibration ? [] : ids) {
                for (const [what, of] of [['time per frame', time], ['processor', cpu]]) {
                    for (const [ours, theirs] of PAIRS) {
                        const groups = of(id);
                        if (!groups[ours] || !groups[theirs]) continue;
                        verdicts.push({ id, what, ours, theirs, ...compare(groups[ours], groups[theirs]) });
                    }
                }
            }
        }
    }
    parts.push(...startAndSize(cases), ...overview(verdicts), ...refusedPictures(runs));
    return `${parts.join('\n').trimEnd()}\n`;
}

const countOf = (id) => Number(id.split('/').at(-1));
const isIn = (scenes, cases) => scenes.filter(({ name }) => [...cases.keys()].some((id) => id.startsWith(`${name}/`)));

function describeEnvironment(environment, options, disturbed) {
    const { processor, cores, gpuCores, memoryGb, system, displays = [], build = {} } = environment;
    const { repetitions, frames, warmUp } = options;
    return [
        `- ${processor}, ${cores} cores, ${gpuCores ?? '?'} GPU cores, ${memoryGb} GB, ${system}, ${displays[0] ?? 'no display'}`,
        `- ${options.chrome}, PixiJS ${options.pixi}, rpixi at ${environment.commit}${environment.hasChanges ? ' with changes' : ''}`,
        `- ${environment.rustc}, wasm-opt ${build.wasmOpt}, profile \`wasm-release\``,
        `- ${repetitions} repetitions of ${frames} frames after ${warmUp.minMs / 1000} to ${warmUp.maxMs / 1000} s of warming up`,
        `- Each value is the median of the repetitions, with the lowest and highest. ${disturbed} measurements were disturbed and repeated`,
    ];
}

function percentileRows(cases, ids) {
    const cell = (results) => {
        const times = results?.flatMap(({ cpuUs }) => cpuUs) ?? [];
        return times.length > 0 ? [0.95, 0.99].map((share) => formatMs(quantile(times, share) / 1000)).join(' / ') : '–';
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

function mostObjects(ids, time) {
    const texts = ALL.flatMap((group) => {
        const points = ids.filter((id) => time(id)[group]).map((id) => [countOf(id), time(id)[group].median]);
        const most = objectsWithin(points);
        if (!most) return [];
        if (most.count) return [`${group} ${most.count.toLocaleString('en')}`];
        return [`${group} ${most.above ? 'more' : 'less'} than ${(most.above ?? most.below).toLocaleString('en')}`];
    });
    return texts.join(', ');
}

function startAndSize(cases) {
    const parts = [];
    const start = cases.get('start')?.start;
    if (start) {
        const groups = Object.entries(start).map(([group, results]) => [group, summarize(results.map(VALUES.start))]);
        const head = ['', ...PAIR_HEAD];
        parts.push('## First frame', '', 'Milliseconds from the start of the navigation, in a new Chrome. R-N starts a program instead.', '');
        parts.push(table(head, [pairRow('First frame', Object.fromEntries(groups))]), '');
    }
    const size = cases.get('size')?.size;
    if (size) {
        const files = Object.entries(Object.values(size)[0][0]);
        const rows = files.map(([name, { raw, gzip, brotli }]) => [name, ...[raw, gzip, brotli].map((n) => (n / 1024).toFixed(0))]);
        parts.push('## Download', '', 'In KB. rpixi includes all scenes and the font libraries. PixiJS is complete; bundlers can leave out parts of it.', '');
        parts.push(table(['File', 'Raw', 'gzip', 'Brotli'], rows), '');
    }
    return parts;
}

function overview(verdicts) {
    if (verdicts.length === 0) return [];
    const count = (verdict) => verdicts.filter((one) => one.verdict === verdict).length;
    const slower = verdicts.filter((one) => one.verdict === 'slower');
    slower.sort((a, b) => (a.ratio ?? 1) - (b.ratio ?? 1));
    const list = slower.map(({ id, what, ours, ratio, difference }) => {
        const much = ratio ? `${(1 / ratio).toFixed(2)}×` : `${difference.toFixed(3)} ms more`;
        return `- ${id}, ${ours}, ${what}: ${much}`;
    });
    return [
        '## Overview',
        '',
        `Of ${verdicts.length} comparisons, rpixi is faster in ${count('faster')}, slower in ${count('slower')}, and ${count('same')} show no significant difference.`,
        '',
        ...(list.length > 0 ? ['Where it is slower:', '', ...list, ''] : []),
    ];
}

function refusedPictures(runs) {
    const refused = runs.filter(({ metric, result }) => metric === 'picture' && result.problem);
    if (refused.length === 0) return [];
    const list = refused.map(({ id, group, result }) => `- ${id} ${group}: ${result.problem}`);
    return ['## Not measured, because the pictures differ', '', ...list, ''];
}
