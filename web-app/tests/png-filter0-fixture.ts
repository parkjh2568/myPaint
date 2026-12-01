import { deflateSync } from 'node:zlib';
import type { State } from '../src/engine/document';

export const pngSignature = Buffer.from([137, 80, 78, 71, 13, 10, 26, 10]);
export const pngFamilies = [
    [0, 1],
    [0, 2],
    [0, 4],
    [0, 8],
    [0, 16],
    [2, 8],
    [2, 16],
    [3, 1],
    [3, 2],
    [3, 4],
    [3, 8],
    [4, 8],
    [4, 16],
    [6, 8],
    [6, 16],
] as const;

// Bitwise CRC and Node zlib deliberately do not call the product codec.
export function pngChunk(name: string, data: Uint8Array = Buffer.alloc(0)): Buffer {
    const bytes = Buffer.alloc(data.length + 12);
    bytes.writeUInt32BE(data.length);
    bytes.write(name, 4, 'ascii');
    bytes.set(data, 8);
    let crc = 0xffffffff;
    for (const value of bytes.subarray(4, bytes.length - 4)) {
        crc ^= value;
        for (let bit = 0; bit < 8; bit++) crc = (crc >>> 1) ^ ((crc & 1) * 0xedb88320);
    }
    bytes.writeUInt32BE((crc ^ 0xffffffff) >>> 0, bytes.length - 4);
    return bytes;
}

export interface PngCase {
    width: number;
    height: number;
    type: number;
    depth: number;
    interlace: number;
    filter: number; // -1 cycles 0..4 by row/pass.
    seed: number;
    entropy: boolean;
    transparent: boolean;
}

export function pngFixture(spec: PngCase) {
    const { width, height, type, depth, interlace, filter, entropy, transparent } = spec;
    let random = spec.seed >>> 0;
    const channels = [1, 0, 3, 1, 2, 0, 4][type],
        maximum = 2 ** depth - 1,
        palette = Buffer.from([17, 83, 201, 252, 7, 33]),
        transparency = type === 3 ? Buffer.from([0, 127]) : Buffer.alloc(type === 0 ? 2 : 6),
        samples = new Uint16Array(width * height * channels),
        expected = new Uint8ClampedArray(width * height * 4);
    for (let p = 0; p < width * height; p++) {
        for (let c = 0; c < channels; c++) {
            random ^= random << 13;
            random ^= random >>> 17;
            random ^= random << 5;
            samples[p * channels + c] =
                p === 0
                    ? 0
                    : type === 3
                      ? entropy
                          ? random & 1
                          : p % 2
                      : (entropy ? random >>> 0 : (p % 23) * 113 + c * 71) % (maximum + 1);
        }
        const values = samples.subarray(p * channels, (p + 1) * channels),
            gray = (values[0] * 255) / maximum;
        if (type === 3) expected.set(palette.subarray(values[0] * 3, values[0] * 3 + 3), p * 4);
        else
            expected.set(
                type === 0 || type === 4
                    ? [gray, gray, gray]
                    : [gray, (values[1] * 255) / maximum, (values[2] * 255) / maximum],
                p * 4,
            );
        expected[p * 4 + 3] =
            type === 3
                ? transparent
                    ? transparency[values[0]]
                    : 255
                : type === 4 || type === 6
                  ? (values[channels - 1] * 255) / maximum
                  : transparent && values.every((value) => value === 0)
                    ? 0
                    : 255;
    }
    const passes = interlace
            ? [
                  [0, 0, 8, 8],
                  [4, 0, 8, 8],
                  [0, 4, 4, 8],
                  [2, 0, 4, 4],
                  [0, 2, 2, 4],
                  [1, 0, 2, 2],
                  [0, 1, 1, 2],
              ]
            : [[0, 0, 1, 1]],
        scanlines: Buffer[] = [],
        filters: number[] = [];
    for (const [ox, oy, dx, dy] of passes) {
        const xs: number[] = [];
        for (let x = ox; x < width; x += dx) xs.push(x);
        if (!xs.length) continue;
        let preceding = Buffer.alloc(Math.ceil((xs.length * channels * depth) / 8));
        for (let y = oy; y < height; y += dy) {
            const row = Buffer.alloc(preceding.length);
            let bit = 0;
            for (const x of xs)
                for (let c = 0; c < channels; c++, bit += depth) {
                    const value = samples[(y * width + x) * channels + c];
                    if (depth === 16) row.writeUInt16BE(value, bit / 8);
                    else row[bit >>> 3] |= value << (8 - depth - (bit % 8));
                }
            const kind = filter < 0 ? filters.length % 5 : filter,
                encoded = Buffer.alloc(row.length + 1),
                stride = Math.ceil((channels * depth) / 8);
            encoded[0] = kind;
            filters.push(kind);
            // Forward differences of ORIGINAL sample bytes, never decoder reconstruction.
            // Paeth chooses the first nearest candidate by reduction (including ties).
            for (let i = 0; i < row.length; i++) {
                const left = i < stride ? 0 : row[i - stride],
                    up = preceding[i],
                    corner = i < stride ? 0 : preceding[i - stride],
                    estimate = left + up - corner,
                    nearest = [left, up, corner].reduce((best, value) =>
                        Math.abs(estimate - value) < Math.abs(estimate - best) ? value : best,
                    ),
                    prediction = [0, left, up, (left + up) >>> 1, nearest][kind];
                encoded[i + 1] = row[i] - prediction;
            }
            scanlines.push(encoded);
            preceding = row;
        }
    }
    const header = Buffer.alloc(13);
    header.writeUInt32BE(width);
    header.writeUInt32BE(height, 4);
    header[8] = depth;
    header[9] = type;
    header[12] = interlace;
    const prefix = [pngChunk('IHDR', header)];
    if (type === 3) prefix.push(pngChunk('PLTE', palette));
    if (transparent && [0, 2, 3].includes(type)) prefix.push(pngChunk('tRNS', transparency));
    const raw = Buffer.concat(scanlines),
        compressed = deflateSync(raw, { level: 1 }),
        bytes = Buffer.concat([pngSignature, ...prefix, pngChunk('IDAT', compressed), pngChunk('IEND')]);
    return { bytes, expected, header, raw, compressed, prefix, filters };
}

export function projectFixture(spec: PngCase, image: ReturnType<typeof pngFixture>, layers = 2) {
    const header = Buffer.alloc(28),
        records: Buffer[] = [],
        state: State = {
            width: spec.width,
            height: spec.height,
            active: layers - 1,
            background: [17, 83, 201, 127],
            layers: [],
        };
    header.write('RPAINT01');
    header.writeUInt32LE(spec.width, 8);
    header.writeUInt32LE(spec.height, 12);
    header.writeUInt32LE(layers, 16);
    header.writeUInt32LE(state.active, 20);
    header.writeUInt32LE(0x7f1153c9, 24);
    for (let i = 0; i < layers; i++) {
        const name = i === 0 ? '\uFEFF한글 🎨' : `숨김 ${i}`,
            encoded = Buffer.from(name),
            record = Buffer.alloc(9 + encoded.length);
        record.writeUInt32LE(encoded.length);
        encoded.copy(record, 4);
        record[4 + encoded.length] = i % 2;
        record.writeUInt32LE(image.bytes.length, 5 + encoded.length);
        records.push(record, image.bytes);
        state.layers.push({ name, visible: !!(i % 2), pixels: image.expected.slice() });
    }
    return { bytes: Buffer.concat([header, ...records]), state };
}
