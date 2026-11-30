import test from 'node:test';
import assert from 'node:assert/strict';
import { createState, PaintDocument, cloneState } from '../src/engine/document';
import { encodeProject } from '../src/engine/format';
import {
    PaintAdapter,
    s1Read,
    s1Hash,
    s1Business,
    type S1Status,
    type S1Prepared,
} from '../src/platform/paint-adapter';

const id = '11111111-1111-4111-8111-111111111111';
const status: S1Status = {
    identity: { sourcePin: '1'.repeat(40), profileId: id, storeId: id, instanceId: id },
    documentId: id,
    resourceProfile: 'desktop',
    pid: 123,
    owner: null,
    operationUnknown: true,
    candidates: 0,
    operations: 0,
    operationBodies: [],
    hostRegistration: false,
    acceptedClose: false,
};

test('S1 existing reader preserves literal RGBA, hidden layer, geometry and name with no document mutation', async () => {
    const state = createState(3, 2, [0, 0, 0, 0]);
    state.layers[0].name = '합성 원본';
    state.layers[0].pixels.set([17, 33, 77, 0, 201, 22, 11, 128, 9, 8, 7, 255]);
    state.layers.push({ name: '숨은 레이어', visible: false, pixels: new Uint8ClampedArray(24) });
    const bytes = encodeProject(state),
        before = bytes.slice();
    const decoded = await s1Read(bytes);
    assert.deepEqual(decoded.state, state);
    assert.equal(await s1Hash(bytes), '2ccdc58eb8db7e787c3f327fde1efcf2bbc106d00350dba4562efe87d3f734b4');
    assert.equal(
        decoded.content.layers[0].rgbaSha256,
        '87d1741faabe43bb2a02522d5ccb11c8afaf10f842b01ef4ca926dac39c1b8f8',
    );
    assert.deepEqual(bytes, before);
    const doc = new PaintDocument(state);
    doc.replacePixels('change', 0, 0, 0, 1, 1, Uint8ClampedArray.of(1, 2, 3, 4));
    doc.undo();
    const revision = doc.revision,
        saved = doc.savedRevision,
        snapshot = cloneState(doc.state);
    await s1Read(encodeProject(doc.state));
    assert.equal(doc.revision, revision);
    assert.equal(doc.savedRevision, saved);
    assert.deepEqual(doc.state, snapshot);
    doc.redo();
    assert.deepEqual([...doc.state.layers[0].pixels.subarray(0, 4)], [1, 2, 3, 4]);
});

test('S1 intersection preflight rejects declared large allocations before decoder pixels', async () => {
    const bytes = encodeProject(createState(1, 1)),
        original = Uint8ClampedArray;
    let allocated = 0;
    globalThis.Uint8ClampedArray = new Proxy(original, {
        construct(target, args) {
            allocated++;
            return Reflect.construct(target, args);
        },
    });
    try {
        for (const [offset, value] of [
            [8, 65],
            [12, 65],
            [16, 3],
        ]) {
            const bad = bytes.slice();
            new DataView(bad.buffer).setUint32(offset, value, true);
            await assert.rejects(s1Read(bad), /S1_CONTENT_LIMIT/);
        }
        assert.equal(allocated, 0);
    } finally {
        globalThis.Uint8ClampedArray = original;
    }
});

test('future, partial, CRC and trailing bytes are refused without editing the input', async () => {
    const bytes = encodeProject(createState(2, 2));
    for (const kind of ['future', 'partial', 'crc', 'trailing']) {
        let bad = bytes.slice();
        if (kind === 'future') bad[7] = 50;
        if (kind === 'partial') bad = bad.slice(0, -1);
        if (kind === 'trailing') bad = Uint8Array.from([...bad, 0]);
        if (kind === 'crc') {
            const png = 37 + new DataView(bad.buffer).getUint32(28, true);
            bad[png + 29] ^= 1;
        }
        const before = bad.slice();
        await assert.rejects(s1Read(bad));
        assert.deepEqual(bad, before);
    }
});

test('candidate bytes and actual reader proof cannot be swapped by an IPC reply', async () => {
    const adapter = new PaintAdapter(status),
        bytes = encodeProject(createState(2, 2));
    const prepared: S1Prepared = {
        token: id,
        documentId: id,
        blobSha256: await s1Hash(bytes),
        bytes: bytes.length,
        manifest: null,
    };
    const previous = Object.getOwnPropertyDescriptor(globalThis, 'window');
    try {
        Object.defineProperty(globalThis, 'window', {
            configurable: true,
            value: { __TAURI__: { core: { invoke: async () => bytes.slice().buffer } } },
        });
        const read = await adapter.read(prepared);
        assert.equal(read.content.width, 2);
        await assert.rejects(adapter.read({ ...prepared, blobSha256: '0'.repeat(64) }), /HASH_MISMATCH/);
        const body = adapter.body('export', prepared, { key: 'doc-a', generation: 1, savedRevision: 1 }),
            business = s1Business(body);
        prepared.manifest = {
            version: 1,
            body,
            bodySha256: await s1Hash(new TextEncoder().encode(body)),
            blobSha256: prepared.blobSha256,
            bytes: bytes.length,
            content: { ...read.content, layers: [{ ...read.content.layers[0], visible: false }] },
        };
        await assert.rejects(adapter.read(prepared), /MANIFEST_READER_MISMATCH/);
        assert.equal(business.snapshotBodySha256, null);
        assert.throws(() => s1Business(body.replace('"snapshotId":null', '"snapshotId":"../other"')));
        assert.throws(() => s1Business(body.replace('"version":1', '"future":true,"version":1')));
        const receipt = {
            version: 1,
            operationId: business.operationId,
            bodySha256: await s1Hash(new TextEncoder().encode(body)),
            blobSha256: business.blobSha256,
            bytes: bytes.length,
            profileId: id,
            storeId: id,
            documentId: id,
            sourcePin: '1'.repeat(40),
        };
        assert.equal(
            (await adapter.outcome({ phase: 'published_unknown', error: 'injected EIO', receipt }, body))
                .phase,
            'published_unknown',
        );
        await assert.rejects(
            adapter.outcome(
                { phase: 'accepted', error: null, receipt: { ...receipt, bodySha256: '0'.repeat(64) } },
                body,
            ),
            /RECEIPT_UNCONFIRMED/,
        );
        Object.defineProperty(globalThis, 'window', {
            configurable: true,
            value: { __TAURI__: { core: { invoke: async () => ({ ...status, acceptedClose: true }) } } },
        });
        await assert.rejects(PaintAdapter.status(), /STATUS_INVALID/);
    } finally {
        if (previous) Object.defineProperty(globalThis, 'window', previous);
        else Reflect.deleteProperty(globalThis, 'window');
    }
});
