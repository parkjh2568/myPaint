import assert from 'node:assert/strict';
import { appendFileSync, existsSync, mkdirSync, readFileSync, writeFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { pathToFileURL } from 'node:url';
import { createHash } from 'node:crypto';
import { cpus, release } from 'node:os';
import { performance } from 'node:perf_hooks';
import { pngFixture, projectFixture, type PngCase } from '../tests/png-filter0-fixture';
import type * as Codec from '../src/engine/format';

const stage = resolve(process.argv[2] || '.cache/png-filter0-ctx_c0b7fc0922db'),
    output = resolve(stage, process.env.PAINT_PNG_BENCH_NAME || 'benchmark'),
    parentPath = resolve(stage, 'parent/format.ts'),
    candidatePath = resolve('src/engine/format.ts');
if (existsSync(output)) throw Error(`Use a fresh benchmark output directory: ${output}`);
mkdirSync(resolve(output, 'corpus'), { recursive: true });
const measuredPairs = Number(process.env.PAINT_PNG_BENCH_PAIRS || 9);
assert(Number.isSafeInteger(measuredPairs) && measuredPairs >= 9 && measuredPairs <= 40);
const imports = [];
const modules: { name: string; codec: typeof Codec; path: string }[] = [];
for (const [name, path] of [
    ['parent', parentPath],
    ['candidate', candidatePath],
]) {
    const started = performance.now(),
        codec = await import(pathToFileURL(path).href);
    imports.push({ name, milliseconds: performance.now() - started, path });
    modules.push({ name, codec, path });
}
const cases: { id: string; spec: PngCase; actualEncoder: boolean }[] = [];
for (const size of [128, 512, 1024])
    for (const entropy of [false, true])
        for (const [mode, filter, interlace, actualEncoder] of [
            ['filter0', 0, 0, false],
            ['encoder-filter0', 0, 0, true],
            ['filter1', 1, 0, false],
            ['filter2', 2, 0, false],
            ['filter3', 3, 0, false],
            ['filter4', 4, 0, false],
            ['mixed', -1, 0, false],
            ['adam7-mixed', -1, 1, false],
            ['adam7-filter0', 0, 1, false],
        ] as const) {
            if (size === 1024 && !['filter0', 'mixed'].includes(mode)) continue;
            const id = `${size}-${entropy ? 'entropy' : 'compressible'}-${mode}`;
            if (
                process.env.PAINT_PNG_BENCH_CASES &&
                !process.env.PAINT_PNG_BENCH_CASES.split(',').includes(id)
            )
                continue;
            cases.push({
                id,
                spec: {
                    width: size,
                    height: size,
                    type: 6,
                    depth: 8,
                    interlace,
                    filter,
                    seed: 0x54f01702,
                    entropy,
                    transparent: true,
                },
                actualEncoder,
            });
        }
const digest = (bytes: Uint8Array | Uint8ClampedArray) => createHash('sha256').update(bytes).digest('hex');
const manifest = {
    schema: 1,
    parent: 'a7a5efe8dd7db1eab3ee1468b15daf468eeb798e',
    node: process.version,
    platform: process.platform,
    arch: process.arch,
    osRelease: release(),
    cpuModel: cpus()[0]?.model,
    logicalCPUs: cpus().length,
    imports,
    source: modules.map((module) => ({
        name: module.name,
        path: module.path,
        sha256: digest(readFileSync(module.path)),
    })),
    conditions: {
        seed: 0x54f01702,
        serialPaired: true,
        pairOrder: 'AB/BA alternates each pair',
        firstPairs: 1,
        warmupPairs: 3,
        measuredPairsPerBatchN: measuredPairs,
        batchN: { 128: [1, 5], 512: [1, 3], 1024: [1, 2] },
        included: 'actual synchronous decode, allocation, automatic GC within timed batch',
        excluded: 'imports, setup, fixture encoding/deflate, explicit GC, output checks, hashing, file IO',
        transfer: 'same in-process Uint8Array/Buffer object, no worker/serialization/transport',
        cpu: 'process.cpuUsage user+system microseconds delta / batchN / 1000; all process threads, no child CPU',
        rss: 'process.memoryUsage().rss bytes immediately before/after each batch; shared harness+both modules, no peak/bound',
        gc: 'global.gc before each batch outside timing; automatic GC inside timing included',
        externalMachineLoad: 'uncontrolled',
        deploymentOrOSColdCache: false,
    },
    cases: [] as object[],
};
writeFileSync(resolve(output, 'manifest.json'), JSON.stringify(manifest, null, 2) + '\n');
const rows: {
    id: string;
    workflow: string;
    phase: string;
    n: number;
    pair: number;
    side: string;
    msPerOp: number;
    cpuMsPerOp: number;
    rssBeforeBytes: number;
    rssAfterBytes: number;
}[] = [];
for (const item of cases) {
    const image = pngFixture(item.spec),
        project = projectFixture(item.spec, image),
        png = item.actualEncoder
            ? modules[1].codec.encodePng(item.spec.width, item.spec.height, image.expected)
            : image.bytes,
        wire = item.actualEncoder ? modules[1].codec.encodeProject(project.state) : project.bytes;
    const corpus = {
        ...item,
        pngBytes: png.length,
        projectBytes: wire.length,
        decodedBytesPerPNG: image.expected.byteLength,
        projectLayers: project.state.layers.length,
        pngSHA256: digest(png),
        projectSHA256: digest(wire),
        rgbaSHA256: digest(image.expected),
        pngPath: `corpus/${item.id}.png`,
        projectConstruction: item.actualEncoder
            ? 'actual encodeProject(state)'
            : 'projectFixture(spec, image)',
    };
    manifest.cases.push(corpus);
    writeFileSync(resolve(output, corpus.pngPath), png);
    const padded = Buffer.alloc(png.length + 9, 0xa7);
    padded.set(png, 3);
    const input = padded.subarray(3, 3 + png.length);
    for (const module of modules) {
        assert.deepEqual(module.codec.decodePng(input), {
            width: item.spec.width,
            height: item.spec.height,
            pixels: image.expected,
        });
        assert.deepEqual(module.codec.decodeProject(wire), project.state);
    }
    for (const workflow of ['decodePng', 'decodeProject'] as const) {
        const ns = item.spec.width === 128 ? [1, 5] : item.spec.width === 512 ? [1, 3] : [1, 2];
        for (const phase of ['first', 'warmup', 'measured'])
            for (const n of phase === 'measured' ? ns : [1])
                for (
                    let pair = 0;
                    pair < (phase === 'first' ? 1 : phase === 'warmup' ? 3 : measuredPairs);
                    pair++
                ) {
                    for (const module of pair % 2 ? [...modules].reverse() : modules) {
                        global.gc?.();
                        const rssBeforeBytes = process.memoryUsage().rss,
                            cpuBefore = process.cpuUsage(),
                            started = performance.now();
                        let result;
                        for (let iteration = 0; iteration < n; iteration++)
                            result =
                                workflow === 'decodePng'
                                    ? module.codec.decodePng(input)
                                    : module.codec.decodeProject(wire);
                        const elapsed = performance.now() - started,
                            cpu = process.cpuUsage(cpuBefore),
                            rssAfterBytes = process.memoryUsage().rss;
                        const row = {
                            id: item.id,
                            workflow,
                            phase,
                            n,
                            pair,
                            side: module.name,
                            msPerOp: elapsed / n,
                            cpuMsPerOp: (cpu.user + cpu.system) / n / 1000,
                            rssBeforeBytes,
                            rssAfterBytes,
                        };
                        rows.push(row);
                        appendFileSync(resolve(output, 'raw.jsonl'), JSON.stringify(row) + '\n');
                        assert.deepEqual(
                            result,
                            workflow === 'decodePng'
                                ? { width: item.spec.width, height: item.spec.height, pixels: image.expected }
                                : project.state,
                        );
                    }
                }
    }
    assert.equal(digest(input), corpus.pngSHA256);
    assert.equal(digest(wire), corpus.projectSHA256);
    writeFileSync(resolve(output, 'manifest.json'), JSON.stringify(manifest, null, 2) + '\n');
    console.log(item.id);
}
const statistics = (values: number[]) => {
    const mean = values.reduce((a, b) => a + b, 0) / values.length,
        variance = values.reduce((sum, value) => sum + (value - mean) ** 2, 0) / (values.length - 1),
        sorted = [...values].sort((a, b) => a - b);
    return {
        count: values.length,
        mean,
        sampleSD: Math.sqrt(variance),
        sampleVariance: variance,
        min: sorted[0],
        median: sorted[Math.floor(sorted.length / 2)],
        max: sorted.at(-1),
    };
};
const summaries = [];
for (const item of cases)
    for (const workflow of ['decodePng', 'decodeProject'])
        for (const n of item.spec.width === 128 ? [1, 5] : item.spec.width === 512 ? [1, 3] : [1, 2]) {
            const selected = rows.filter(
                    (row) =>
                        row.id === item.id &&
                        row.workflow === workflow &&
                        row.phase === 'measured' &&
                        row.n === n,
                ),
                before = selected.filter((row) => row.side === 'parent'),
                after = selected.filter((row) => row.side === 'candidate');
            const a = statistics(before.map((row) => row.msPerOp)),
                b = statistics(after.map((row) => row.msPerOp));
            summaries.push({
                id: item.id,
                workflow,
                n,
                parent: a,
                candidate: b,
                ratioOfMeans: a.mean / b.mean,
                pairedDeltaMs: statistics(after.map((row, i) => row.msPerOp - before[i].msPerOp)),
                parentCPU: statistics(before.map((row) => row.cpuMsPerOp)),
                candidateCPU: statistics(after.map((row) => row.cpuMsPerOp)),
                rssSnapshotMaxBytes: Math.max(
                    ...selected.map((row) => Math.max(row.rssBeforeBytes, row.rssAfterBytes)),
                ),
            });
        }
writeFileSync(resolve(output, 'summary.json'), JSON.stringify(summaries, null, 2) + '\n');
console.log(JSON.stringify({ cases: cases.length, rawRows: rows.length, summaries: summaries.length }));
