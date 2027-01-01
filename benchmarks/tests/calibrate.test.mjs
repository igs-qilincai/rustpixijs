import assert from 'node:assert/strict';
import { test } from 'node:test';

import { calibrate, calibrateTwice, problemOf, withHistory, withOthers } from '../driver/calibrate.mjs';
import { isNative } from '../driver/groups.mjs';
import { SMOKE } from '../driver/session.mjs';

const TIME = '2026-01-01T20:00:00Z';
const LATER = Date.parse('2026-01-01T22:00:00Z');
const check = (metric, group, isRight) => ({ metric, group, isRight, name: 'twice as many', value: isRight ? 2 : 2.6, expected: 2 });
const OPTIONS = { chrome: 'Chrome/1', headless: false };
/** What is there now. */
const BUILD = { fingerprint: 'new', chrome: 'Chrome/1' };
const CALIBRATION = {
    fingerprint: 'new',
    options: OPTIONS,
    isTrial: false,
    time: TIME,
    checks: [check('time', 'P-GL', true), check('time', 'P-GL', false), check('time', 'P-GPU', true), check('gpu', 'P-GPU', false)],
};

test('only what was right in a calibration of this build is measured', () => {
    assert.equal(problemOf(CALIBRATION, BUILD, 'time', 'P-GPU', LATER), undefined);
    assert.match(problemOf(CALIBRATION, BUILD, 'time', 'P-GL', LATER), /failed: twice as many, 2\.60 instead of 2/);
    assert.match(problemOf(CALIBRATION, BUILD, 'gpu', 'P-GPU', LATER), /failed/);
    assert.match(problemOf(CALIBRATION, BUILD, 'time', 'R-GL', LATER), /not calibrated/);
    for (const other of [{ ...BUILD, fingerprint: 'newer' }, { ...BUILD, chrome: 'Chrome/2' }]) {
        assert.match(problemOf(CALIBRATION, other, 'time', 'P-GPU', LATER), /not calibrated with this browser/);
    }
    assert.match(problemOf(undefined, BUILD, 'time', 'P-GPU', LATER), /not calibrated/);
});

/**
 * Calibrates with groups that take so many milliseconds for these jobs. The GPU needs one hundredth for each thing that is
 * drawn.
 *
 * @param waits - the share of the time of the GPU that gets into the time of the main thread
 * @param page - what the process of the page uses for a main thread that takes so long
 */
async function checksWith({ groups = ['P-GL', 'R-N'], waits = 0, page = (ms) => ms + 0.5 } = {}) {
    const bench = {
        async run(group, { metric, scene, count, delayMs = 0, extraArrayMb = 0, extraWasmMb = 0 }) {
            if (metric === 'memory') return { processes: { renderer: (100 + extraArrayMb + extraWasmMb) * 1024 ** 2 } };
            const [gpuMs, cpuMs] = scene === 'fill' ? [count / 100, 0.1] : [0.1, count / 1e4 + delayMs];
            const counted = [[1000 * (cpuMs + waits * gpuMs), 200]];
            const used = isNative(group) ? undefined : { page: page(cpuMs), gpu: 1 };
            return { frameMs: Math.max(gpuMs, cpuMs), cpuUs: counted, gpuUs: [[gpuMs * 1000, 200]], used };
        },
    };
    const recorder = { measure: async (_, start) => ({ result: await start() }) };
    return calibrate({ recorder, bench, groups, options: { ...SMOKE, chrome: 'Chrome/1' }, fingerprint: 'new', log: () => {} });
}

const wrongIn = ({ checks }) => checks.filter(({ isRight }) => !isRight).map(({ metric, group }) => `${metric} ${group}`);

test('a calibration finds what it has to, and nothing is asked of the desktop that it does not have', async () => {
    const calibration = await checksWith();
    assert.deepEqual(wrongIn(calibration), []);
    const namesOf = (group) => calibration.checks.filter((one) => one.group === group).map(({ metric }) => metric);
    assert.deepEqual(namesOf('P-GL'), ['time', 'time', 'time', 'time', 'processes', 'memory', 'memory']);
    assert.deepEqual(namesOf('R-N'), ['time', 'time', 'time', 'time', 'gpu']);
    assert.ok(Math.abs(calibration.medians['P-GL']['sprites, later'].page - 3.5) < 1e-6);
});

test('waiting for the GPU must not get into the time of the main thread', async () => {
    assert.deepEqual(wrongIn(await checksWith({ waits: 0.04 })), []);
    const calibration = await checksWith({ groups: ['P-GL'], waits: 0.06 });
    assert.deepEqual(wrongIn(calibration), ['time P-GL']);
    const build = { fingerprint: 'new', chrome: 'Chrome/1' };
    assert.match(problemOf(calibration, build, 'time', 'P-GL'), /x % is time of the main thread, 6\.00 instead of at most 5$/);
});

test('if the processes are wrong, the time still counts', async () => {
    const calibration = await checksWith({ groups: ['P-GL'], page: () => 1 });
    assert.deepEqual(wrongIn(calibration), ['processes P-GL']);
    const build = { fingerprint: 'new', chrome: 'Chrome/1' };
    assert.equal(problemOf(calibration, build, 'time', 'P-GL'), undefined);
    assert.match(problemOf(calibration, build, 'processes', 'P-GL'), /0\.00 instead of 2$/);
});

test('a calibration does not last until the next day', () => {
    assert.match(problemOf(CALIBRATION, BUILD, 'time', 'P-GPU', Date.parse('2026-01-02T09:00:00Z')), /too old/);
});

test('what was only tried out does not count', () => {
    assert.match(problemOf({ ...CALIBRATION, isTrial: true }, BUILD, 'time', 'P-GPU', LATER), /only tried out/);
});

test('groups with which something was wrong are calibrated once more, and not more often', async () => {
    const run = async (results) => {
        const asked = [];
        const left = await calibrateTwice(['P-GL', 'R-GL', 'R-N'], async (groups) => {
            asked.push(groups);
            return results[asked.length - 1].map((group) => ({ group, problem: 'wrong' }));
        });
        return { asked, left: left.map(({ group }) => group) };
    };
    const all = ['P-GL', 'R-GL', 'R-N'];
    assert.deepEqual(await run([[]]), { asked: [all], left: [] });
    assert.deepEqual(await run([['R-GL', 'R-GL'], []]), { asked: [all, ['R-GL']], left: [] });
    assert.deepEqual(await run([['R-GL', 'R-N'], ['R-N']]), { asked: [all, ['R-GL', 'R-N']], left: ['R-N'] });
});

test('what an earlier calibration of this build has found is not forgotten', () => {
    const first = withHistory(CALIBRATION, undefined, ['P-GL', 'P-GPU'], [{ group: 'P-GL', metric: 'time', problem: '2.60 instead of 2\nat line 1' }]);
    const second = withHistory({ ...CALIBRATION, time: 'later' }, first, ['P-GL'], []);
    assert.deepEqual(second.history, [
        { time: TIME, groups: ['P-GL', 'P-GPU'], problems: [{ group: 'P-GL', metric: 'time', problem: '2.60 instead of 2' }] },
        { time: 'later', groups: ['P-GL'], problems: [] },
    ]);
    const browser = { options: { ...OPTIONS, chrome: 'Chrome/2' } };
    for (const change of [{ fingerprint: 'old' }, { isTrial: true }, { history: undefined }, browser]) {
        const other = { ...first, ...change };
        assert.equal(withHistory(CALIBRATION, other, ['P-GL'], []).history.length, 1);
    }
});

test('some groups can be calibrated again, and the others are as old as before', () => {
    const of = (group, value, time) => ({
        fingerprint: 'new',
        options: OPTIONS,
        isTrial: false,
        time,
        checks: [{ ...check('time', group, true), value }],
        floor: { [group]: { frame: value } },
        idle: { ms: 8, factors: { [group]: value } },
        medians: { [group]: {} },
    });
    const both = withOthers(of('P-GPU', 2.1, TIME), of('P-GL', 2, TIME), LATER);
    const again = withOthers(of('P-GPU', 1.9, 'later'), both, LATER);
    assert.deepEqual(again.checks.map(({ group, value }) => [group, value]), [['P-GL', 2], ['P-GPU', 1.9]]);
    assert.deepEqual(again.floor, { 'P-GL': { frame: 2 }, 'P-GPU': { frame: 1.9 } });
    assert.deepEqual(again.idle.factors, { 'P-GL': 2, 'P-GPU': 1.9 });
    assert.equal(again.time, TIME);
    const browser = { ...both, options: { ...OPTIONS, chrome: 'Chrome/2' } };
    for (const other of [{ ...both, fingerprint: 'old' }, { ...both, isTrial: true }, browser, undefined]) {
        assert.equal(withOthers(of('P-GPU', 1.9, 'later'), other, LATER).checks.length, 1);
    }
    // Otherwise the new part would be too old at once, and repeated before every demo.
    const nextDay = withOthers(of('P-GPU', 1.9, 'next day'), both, Date.parse('2026-01-02T09:00:00Z'));
    assert.deepEqual([nextDay.time, nextDay.checks.length], ['next day', 1]);
});

test('a calibration that something disturbed does not replace what was found before', () => {
    const of = (time, metrics) => ({
        fingerprint: 'new',
        options: OPTIONS,
        isTrial: false,
        time,
        checks: Object.entries(metrics).map(([metric, value]) => ({ ...check(metric, 'P-GPU', value !== 2.6), value })),
        floor: metrics.time ? { 'P-GPU': { frame: metrics.time } } : {},
        idle: { ms: 8, factors: metrics.gpu ? { 'P-GPU': metrics.gpu } : {} },
        medians: { 'P-GPU': { sprites: { ...metrics } } },
    });
    const first = of(TIME, { gpu: 2, memory: 64 });
    const valuesOf = ({ checks }) => Object.fromEntries(checks.map(({ metric, value }) => [metric, value]));
    // The times of the GPU are missing.
    const second = withOthers(of('later', { time: 2.1, memory: 65 }), first, LATER);
    assert.deepEqual(valuesOf(second), { gpu: 2, time: 2.1, memory: 65 });
    assert.deepEqual([second.floor, second.idle.factors], [{ 'P-GPU': { frame: 2.1 } }, { 'P-GPU': 2 }]);
    assert.deepEqual(second.medians, { 'P-GPU': { sprites: { gpu: 2, time: 2.1, memory: 65 } } });
    assert.equal(second.time, TIME);
    for (const metric of ['time', 'gpu', 'memory']) assert.equal(problemOf(second, BUILD, metric, 'P-GPU', LATER), undefined, metric);
    // What was measured counts, also if it is worse than before.
    const third = withOthers(of('later', { gpu: 2.6 }), second, LATER);
    assert.match(problemOf(third, BUILD, 'gpu', 'P-GPU', LATER), /failed/);
    assert.equal(third.checks.filter(({ metric }) => metric === 'gpu').length, 1);
    // All of it is new if nothing is left of what was before.
    assert.equal(withOthers(of('later', { time: 2, gpu: 2, memory: 64 }), second, LATER).time, 'later');
});
