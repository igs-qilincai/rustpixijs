import assert from 'node:assert/strict';
import { test } from 'node:test';

import {
    gpuUseBetween,
    isBusy,
    isGpuBusy,
    lookAt,
    parseGpuTimes,
    parseSize,
    parseTop,
    problemsOf,
    startProblemsOf,
    useSince,
    usual,
} from '../driver/conditions.mjs';

test('lines of top are understood', () => {
    const line = '1234*  1200 35.6 Some Program Name';
    assert.deepEqual(parseTop(line), { group: '1200', use: 35.6, command: 'Some Program Name' });
    assert.equal(parseTop('PID    PGRP %CPU COMMAND'), undefined);
    assert.equal(parseTop('Load Avg: 1.2, 1.3, 1.4'), undefined);
});

test('much use, or any compiler, disturbs', () => {
    const quiet = { use: 60, command: 'editor' };
    assert.equal(isBusy([quiet, quiet]), false);
    assert.equal(isBusy([quiet, quiet, quiet, quiet, quiet]), true);
    assert.equal(isBusy([{ use: 6, command: 'rustc' }]), true);
    assert.equal(isBusy([{ use: 1, command: 'rustc' }]), false);
});

/** What `ioreg` prints, with a connection for each of `[id, pid, name, times]`. */
function registry(connections) {
    const nodes = connections.map(([id, pid, name, times]) => {
        const parts = times.map((time) => `{"API"="Metal","lastSubmittedTime"=77,"accumulatedGPUTime"=${time}}`);
        return `  +-o AGXDeviceUserClient  <class AGXDeviceUserClient, id ${id}, active, retain 5>
  |   {
  |     "AppUsage" = (${parts.join(',')})
  |     "IOUserClientCreator" = "pid ${pid}, ${name}"
  |   }`;
    });
    return `+-o AGXAccelerator  <class AGXAccelerator, id 0x1, active>\n  | {\n  | }\n${nodes.join('\n')}\n`;
}

test('what each program uses of the GPU is what it has used since the last look', () => {
    const groups = new Map([['10', '10'], ['20', '20']]);
    const before = parseGpuTimes(registry([['0xa', 10, 'Some, Browser', [5e9, 1e9]], ['0xb', 20, 'editor', []]]));
    assert.deepEqual(before.get('0xa'), { pid: '10', command: 'Some, Browser', time: 6e9 });
    const list = [['0xa', 10, 'Some, Browser', [5.2e9, 1e9]], ['0xb', 20, 'editor', []], ['0xc', 20, 'editor', [1e8]], ['0xd', 30, 'new', [3e8]]];
    const after = parseGpuTimes(registry(list));
    const uses = gpuUseBetween(before, after, 1000, groups).map(({ group, command, use }) => [group, command, Math.round(use)]);
    assert.deepEqual(uses, [['10', 'Some, Browser', 20], ['20', 'editor', 0], ['20', 'editor', 10]]);
    // Nobody knew whose the last one is, so all of it counts the next time.
    const later = parseGpuTimes(registry(list));
    groups.set('30', '30');
    assert.equal(Math.round(gpuUseBetween(after, later, 1000, groups).find(({ group }) => group === '30').use), 30);
    // Another machine may not tell.
    assert.equal(parseGpuTimes('+-o SomeAccelerator  <class SomeAccelerator, id 0x1>'), undefined);
});

test('some use of the GPU is normal, and more disturbs', () => {
    const little = { use: 2, command: 'window server' };
    assert.equal(isGpuBusy([little, little]), false);
    assert.equal(isGpuBusy([little, little, little]), true);
});

test('the window server does not count while we have a window, and is noted', () => {
    const others = (windows, film, cpu = 0) => [{ command: 'WindowServer', use: windows }, { command: 'film', use: film }, { command: 'editor', use: cpu }];
    const looks = [lookAt('gpu', 1, others(90, 90)), lookAt('gpu', 2, others(20, 1)), lookAt('gpu', 3, others(40, 4))];
    assert.deepEqual(looks.map(({ isBusy }) => isBusy), [true, false, false]);
    assert.deepEqual(useSince(looks, 2), { mean: 2.5, most: 4, isBusy: false, windows: { mean: 30, most: 40 } });
    assert.equal(useSince(looks, 1).isBusy, true);
    // Waiting names what it waits for, and before we have a window, all of it counts.
    assert.deepEqual(looks[0].programs.map(({ command }) => command), ['film', 'editor']);
    assert.equal(looks[1].others.length, 3);
    // What it uses of the processor is no different from that of others.
    const cpu = lookAt('cpu', 1, others(200, 60));
    assert.deepEqual(useSince([cpu], 1), { mean: 260, most: 260, isBusy: true, windows: undefined });
    for (const nothing of [undefined, [], [cpu]]) assert.equal(useSince(nothing, 2), undefined);
});

test('a formal run only starts if little is used, and names the largest programs', () => {
    const lookWith = (...uses) => ({ programs: uses.map(([command, use]) => ({ command, use })) });
    const quiet = { cpu: usual([lookWith(['a', 90], ['b', 10]), lookWith(['a', 110])]), gpu: usual([lookWith()]) };
    assert.deepEqual(quiet.cpu, { total: 105, programs: [{ command: 'a', use: 100 }, { command: 'b', use: 5 }] });
    assert.deepEqual(startProblemsOf(quiet), []);
    assert.deepEqual(startProblemsOf({ ...quiet, gpu: undefined }), []);
    const busy = startProblemsOf({ cpu: usual([lookWith(['small', 20], ['large', 90], ['large', 70])]), gpu: usual([lookWith(['film', 3], ['idle', 0])]) });
    assert.equal(busy.length, 2);
    assert.match(busy[0], /use 180 % of a core \(large 160 %, small 20 %\)/);
    assert.match(busy[1], /use 3 % of the GPU \(film 3 %\)/);
    assert.equal(startProblemsOf({ ...quiet, cpu: usual([lookWith(['rustc', 20])]) }).length, 1);
});

test('sizes are understood', () => {
    assert.equal(parseSize('880K  '), 880 * 1024);
    assert.equal(parseSize('12M+'), 12 * 1024 ** 2);
    assert.equal(parseSize('1.5G-'), 1.5 * 1024 ** 3);
    assert.equal(parseSize('MEM'), undefined);
});

test('what disturbs a measurement is found', () => {
    const good = { isOnPower: true, isLowPower: false, thermal: 'nominal', isLocked: false };
    assert.deepEqual(problemsOf(good), []);
    assert.deepEqual(problemsOf({}), []);
    for (const change of [{ isOnPower: false }, { isLowPower: true }, { thermal: 'serious' }, { isLocked: true }]) {
        assert.equal(problemsOf({ ...good, ...change }).length, 1, JSON.stringify(change));
    }
    assert.deepEqual(problemsOf({ ...good, isLocked: true }, { headless: true }), []);
});
