import { test } from 'node:test';
import assert from 'node:assert/strict';
import { appendFileSync, mkdirSync, writeFileSync } from 'node:fs';
import { resolve } from 'node:path';
import { pathToFileURL } from 'node:url';
import { createHash } from 'node:crypto';
import { deflateSync, gzipSync } from 'node:zlib';
import * as candidate from '../src/engine/format';
import { PaintDocument, cloneState, webLimits } from '../src/engine/document';
import {
    pngChunk,
    pngFamilies,
    pngFixture,
    pngSignature,
    projectFixture,
    type PngCase,
} from './png-filter0-fixture';

const codec: typeof candidate = process.env.PAINT_PNG_CODEC
        ? await import(pathToFileURL(resolve(process.env.PAINT_PNG_CODEC)).href)
        : candidate,
    parent: typeof candidate | undefined = process.env.PAINT_PNG_PARENT
        ? await import(pathToFileURL(resolve(process.env.PAINT_PNG_PARENT)).href)
        : undefined,
    output = process.env.PAINT_PNG_EVIDENCE,
    seed = 0x54f01702;
if (output) mkdirSync(output, { recursive: true });

test('filter0 finite identity for all 256 Uint8 values', () => {
    for (let value = 0; value < 256; value++) assert.equal((value + 0) & 255, value);
});

test('one filter0 RGBA8 row preserves all 256 byte values', () => {
    const header = Buffer.alloc(13),
        values = Uint8Array.from({ length: 256 }, (_, value) => value);
    header.writeUInt32BE(64);
    header.writeUInt32BE(1, 4);
    header[8] = 8;
    header[9] = 6;
    const bytes = Buffer.concat([
            pngSignature,
            pngChunk('IHDR', header),
            pngChunk('IDAT', deflateSync(Buffer.concat([Buffer.from([0]), values]))),
            pngChunk('IEND'),
        ]),
        expected = { width: 64, height: 1, pixels: new Uint8ClampedArray(values) };
    assert.deepEqual(codec.decodePng(bytes), expected);
    if (parent) assert.deepEqual(parent.decodePng(bytes), expected);
});

test('PNG final row filters and short streams preserve literal pixels and error priority', () => {
    const header = Buffer.alloc(13);
    header.writeUInt32BE(2);
    header.writeUInt32BE(3, 4);
    header[8] = 8;
    header[9] = 6;
    const rgba = [
            17, 83, 201, 0, 1, 7, 9, 127, 18, 83, 200, 255, 1, 9, 7, 0, 0, 255, 0, 128, 33, 44, 55, 255,
        ],
        prefix = [0, ...rgba.slice(0, 8), 0, ...rgba.slice(8, 16)],
        expected = { width: 2, height: 3, pixels: new Uint8ClampedArray(rgba) };
    for (const [filter, last] of [
        [0, rgba.slice(16)],
        [1, [0, 255, 0, 128, 33, 45, 55, 127]],
        [5, rgba.slice(16)],
    ] as const) {
        const raw = Buffer.from([...prefix, filter, ...last]);
        for (const short of [false, true]) {
            const bytes = Buffer.concat([
                pngSignature,
                pngChunk('IHDR', header),
                pngChunk('IDAT', deflateSync(short ? raw.subarray(0, -1) : raw)),
                pngChunk('IEND'),
            ]);
            for (const implementation of parent ? [codec, parent] : [codec]) {
                if (short) assert.throws(() => implementation.decodePng(bytes), /PNG 해제 길이 오류/);
                else if (filter === 5) assert.throws(() => implementation.decodePng(bytes), /PNG 필터 오류/);
                else assert.deepEqual(implementation.decodePng(bytes), expected);
            }
        }
    }
});

test('fixed-seed PNG families preserve original RGBA, geometry, full RPAINT state and ownership', () => {
    const cases: PngCase[] = [];
    let random = seed;
    for (const [type, depth] of pngFamilies)
        for (const interlace of [0, 1])
            for (const filter of [0, 1, 2, 3, 4, -1])
                cases.push({
                    width: 13,
                    height: 11,
                    type,
                    depth,
                    interlace,
                    filter,
                    seed: seed + cases.length,
                    entropy: true,
                    transparent: true,
                });
    for (let i = 0; i < 320; i++) {
        random ^= random << 13;
        random ^= random >>> 17;
        random ^= random << 5;
        const dimensions = [1, 2, 3, 7, 8, 9, 17],
            [type, depth] = pngFamilies[(random >>> 0) % pngFamilies.length];
        cases.push({
            width: dimensions[(random >>> 8) % dimensions.length],
            height: dimensions[(random >>> 16) % dimensions.length],
            type,
            depth,
            interlace: i % 2,
            filter: (i % 6) - 1,
            seed: random >>> 0,
            entropy: i % 3 !== 0,
            transparent: i % 4 !== 0,
        });
    }
    for (const [index, spec] of cases.entries()) {
        const image = pngFixture(spec),
            project = projectFixture(spec, image, (index % 3) + 1),
            context = JSON.stringify({ seed, index, spec }),
            padded = Buffer.alloc(image.bytes.length + 9, 0xa7);
        padded.set(image.bytes, 3);
        const bytes = padded.subarray(3, 3 + image.bytes.length),
            original = padded.slice();
        if (output)
            appendFileSync(
                resolve(output, 'corpus.jsonl'),
                JSON.stringify({
                    index,
                    spec,
                    pngBase64: image.bytes.toString('base64'),
                    projectBase64: project.bytes.toString('base64'),
                    expectedRGBA: Buffer.from(image.expected).toString('base64'),
                    filters: image.filters,
                }) + '\n',
            );
        try {
            const decoded = codec.decodePng(bytes),
                state = codec.decodeProject(project.bytes),
                second = codec.decodePng(bytes);
            assert.deepEqual([decoded.width, decoded.height], [spec.width, spec.height], context);
            assert.deepEqual(decoded.pixels, image.expected, context);
            assert.deepEqual(state, project.state, context);
            assert.deepEqual(codec.decodeProject(codec.encodeProject(project.state)), project.state, context);
            assert.notEqual(decoded.pixels.buffer, bytes.buffer, context);
            assert.notEqual(decoded.pixels.buffer, second.pixels.buffer, context);
            decoded.pixels.fill(0);
            assert.deepEqual(second.pixels, image.expected, context);
            assert.deepEqual(padded, original, context);
            if (parent) {
                assert.deepEqual(parent.decodePng(bytes), second, context);
                assert.deepEqual(parent.decodeProject(project.bytes), state, context);
                assert.deepEqual(
                    parent.encodeProject(project.state),
                    codec.encodeProject(project.state),
                    context,
                );
            }
            if (output)
                appendFileSync(
                    resolve(output, 'properties.jsonl'),
                    JSON.stringify({
                        index,
                        spec,
                        outcome: 'passed',
                        pngSHA256: createHash('sha256').update(bytes).digest('hex'),
                        expectedRGBA256: createHash('sha256').update(image.expected).digest('hex'),
                        parentCompared: !!parent,
                    }) + '\n',
                );
        } catch (error) {
            if (output)
                writeFileSync(
                    resolve(output, 'failure.json'),
                    JSON.stringify(
                        {
                            seed,
                            index,
                            spec,
                            pngBase64: image.bytes.toString('base64'),
                            projectBase64: project.bytes.toString('base64'),
                            error: String(error),
                            minimum: 'unminimized original counterexample',
                        },
                        null,
                        2,
                    ),
                );
            throw error;
        }
    }
    assert.equal(cases.length, 500);
});

test('invalid PNG/project outcomes and error priority match the actual parent', () => {
    const spec: PngCase = {
            width: 1,
            height: 1,
            type: 6,
            depth: 8,
            interlace: 0,
            filter: 0,
            seed,
            entropy: true,
            transparent: true,
        },
        image = pngFixture(spec),
        project = projectFixture(spec, image),
        wire = (raw: Uint8Array, header = image.header) =>
            Buffer.concat([
                pngSignature,
                pngChunk('IHDR', header),
                pngChunk('IDAT', deflateSync(raw)),
                pngChunk('IEND'),
            ]),
        invalid: [string, Buffer, 'png' | 'project'][] = [
            ['empty', Buffer.alloc(0), 'png'],
            ['signature', Buffer.from(image.bytes).fill(0, 0, 1), 'png'],
            ['truncated chunk', image.bytes.subarray(0, image.bytes.length - 1), 'png'],
            ['CRC', Buffer.from(image.bytes), 'png'],
            ['filter5', wire(Buffer.from([5, 0, 0, 0, 0])), 'png'],
            ['filter255', wire(Buffer.from([255, 0, 0, 0, 0])), 'png'],
            ['short row before filter error', wire(Buffer.from([5, 0, 0, 0])), 'png'],
            ['long row before filter error', wire(Buffer.from([5, 0, 0, 0, 0, 0])), 'png'],
            ['short row', wire(Buffer.from([0, 0, 0, 0])), 'png'],
            ['overinflate', wire(Buffer.alloc(65537)), 'png'],
            [
                'truncated zlib',
                Buffer.concat([
                    pngSignature,
                    pngChunk('IHDR', image.header),
                    pngChunk('IDAT', image.compressed.subarray(0, -1)),
                    pngChunk('IEND'),
                ]),
                'png',
            ],
            [
                'gzip',
                Buffer.concat([
                    pngSignature,
                    pngChunk('IHDR', image.header),
                    pngChunk('IDAT', gzipSync(image.raw)),
                    pngChunk('IEND'),
                ]),
                'png',
            ],
            ['empty project', Buffer.alloc(0), 'project'],
            ['short project', project.bytes.subarray(0, -1), 'project'],
            ['trailing project', Buffer.concat([project.bytes, Buffer.from([0])]), 'project'],
        ];
    invalid.find(([name]) => name === 'CRC')![1][29] ^= 1;
    for (const [label, byte, value] of [
        ['zero width', 3, 0],
        ['oversize width', 0, 255],
        ['type', 9, 5],
        ['depth', 8, 3],
        ['interlace', 12, 2],
        ['compression', 10, 1],
        ['filter method', 11, 1],
    ] as const) {
        const header = Buffer.from(image.header);
        header[byte] = value;
        invalid.push([label, wire(image.raw, header), 'png']);
    }
    const paletteImage = pngFixture({ ...spec, type: 3, depth: 1 }),
        paletteHeader = pngChunk('IHDR', paletteImage.header),
        palette = pngChunk('PLTE', Buffer.from([17, 83, 201, 252, 7, 33])),
        data = pngChunk('IDAT', paletteImage.compressed),
        end = pngChunk('IEND');
    for (const [label, chunks] of [
        ['missing palette', [paletteHeader, data, end]],
        ['duplicate palette', [paletteHeader, palette, palette, data, end]],
        ['palette after data', [paletteHeader, data, palette, end]],
        [
            'transparency before palette',
            [paletteHeader, pngChunk('tRNS', Buffer.from([0])), palette, data, end],
        ],
        [
            'transparency length',
            [paletteHeader, palette, pngChunk('tRNS', Buffer.from([0, 1, 2])), data, end],
        ],
        ['nonconsecutive data', [paletteHeader, palette, data, pngChunk('tEXt'), data, end]],
        ['critical chunk', [paletteHeader, palette, pngChunk('TeST'), data, end]],
        ['IHDR order', [pngChunk('tEXt'), paletteHeader, palette, data, end]],
    ] as [string, Buffer[]][])
        invalid.push([label, Buffer.concat([pngSignature, ...chunks]), 'png']);
    for (const [label, mutate] of [
        ['project count', (bytes: Buffer) => bytes.writeUInt32LE(17, 16)],
        ['project active', (bytes: Buffer) => bytes.writeUInt32LE(2, 20)],
        ['project name UTF8', (bytes: Buffer) => bytes.fill(255, 32, 33)],
        ['project name length', (bytes: Buffer) => bytes.writeUInt32LE(1025, 28)],
        [
            'project visibility',
            (bytes: Buffer) => {
                bytes[32 + Buffer.byteLength('\uFEFF한글 🎨')] = 2;
            },
        ],
    ] as const) {
        const bytes = Buffer.from(project.bytes);
        mutate(bytes);
        invalid.push([label, bytes, 'project']);
    }
    for (const [label, bytes, kind] of invalid) {
        const original = Buffer.from(bytes),
            outcomes = [];
        for (const implementation of parent ? [codec, parent] : [codec]) {
            try {
                (kind === 'png' ? implementation.decodePng : implementation.decodeProject)(bytes);
                assert.fail(`${label} unexpectedly accepted`);
            } catch (error) {
                if (!(error instanceof Error) || error.name === 'AssertionError') throw error;
                outcomes.push({ name: error.name, message: error.message });
            }
        }
        if (parent) assert.deepEqual(outcomes[0], outcomes[1], label);
        if (label.includes('row before filter')) assert.match(outcomes[0].message, /PNG 해제 길이 오류/);
        if (label === 'filter5' || label === 'filter255') assert.match(outcomes[0].message, /PNG 필터 오류/);
        assert.deepEqual(bytes, original, label);
        if (output)
            appendFileSync(
                resolve(output, 'invalid.jsonl'),
                JSON.stringify({ label, kind, outcomes, inputBase64: bytes.toString('base64') }) + '\n',
            );
    }
    assert.throws(() => codec.decodePng(image.bytes, { ...webLimits }), /자원 프로필/);
});

test('codec failure, candidate cancellation and stale installation preserve document and Redo', () => {
    const spec: PngCase = {
            width: 3,
            height: 2,
            type: 6,
            depth: 8,
            interlace: 0,
            filter: 0,
            seed,
            entropy: true,
            transparent: true,
        },
        image = pngFixture(spec),
        project = projectFixture(spec, image),
        document = new PaintDocument(codec.decodeProject(project.bytes));
    document.edit('change', (state) => {
        state.layers[0].pixels[0] = 193;
    });
    const changed = cloneState(document.state);
    document.markSaved(document.revision);
    document.undo();
    const before = cloneState(document.state),
        revision = document.revision,
        saved = document.savedRevision,
        history = document.history,
        cursor = document.cursor,
        next = cloneState(document.state);
    next.layers[0].name = 'candidate';
    const cancelled = document.prepareState('cancelled', next)!;
    assert(cancelled);
    assert.throws(() => codec.decodeProject(project.bytes.subarray(0, -1)));
    assert.deepEqual(document.state, before);
    assert.deepEqual([document.revision, document.savedRevision, document.cursor], [revision, saved, cursor]);
    assert.equal(document.history, history);
    assert(document.canRedo);
    document.redo();
    assert.deepEqual(document.state, changed);
    assert.throws(() => document.installPrepared(cancelled), /문서가 변경/);
    assert.deepEqual(document.state, changed);
    assert.equal(document.dirty, false);
    assert.equal(document.savedRevision, saved);
});
