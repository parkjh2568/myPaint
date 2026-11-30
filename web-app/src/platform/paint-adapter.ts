import { decodeProject } from '../engine/format';
import { desktopLimits, type State } from '../engine/document';
import { isDesktop } from './native';

export interface S1Identity {
    sourcePin: string;
    profileId: string;
    storeId: string;
    instanceId: string;
}
export interface S1Owner {
    identity: S1Identity;
    key: string;
    generation: number;
    revision: number;
    savedRevision: number;
    known: boolean;
    dirty: boolean;
    pending: boolean;
    stroke: boolean;
    busy: boolean;
    recovery: boolean;
}
export interface S1Content {
    width: number;
    height: number;
    active: number;
    background: readonly number[];
    layers: { name: string; visible: boolean; rgbaSha256: string }[];
}
export interface S1Manifest {
    version: number;
    body: string;
    bodySha256: string;
    blobSha256: string;
    bytes: number;
    content: S1Content;
}
export interface S1Prepared {
    token: string;
    blobSha256: string;
    bytes: number;
    documentId: string;
    manifest: S1Manifest | null;
}
export interface S1Status {
    identity: S1Identity;
    documentId: string;
    resourceProfile: 'desktop';
    pid: number;
    owner: S1Owner | null;
    operationUnknown: boolean;
    candidates: number;
    operations: number;
    operationBodies: string[];
    hostRegistration: false;
    acceptedClose: false;
}
interface Business {
    version: 1;
    operationId: string;
    action: 'export' | 'import';
    sourcePin: string;
    profileId: string;
    storeId: string;
    documentId: string;
    blobSha256: string;
    documentKey: string;
    generation: number;
    sourceSavedRevision: number;
    snapshotId: string | null;
    snapshotBodySha256: string | null;
}
export interface S1Outcome {
    phase: 'accepted' | 'published_unknown';
    error: string | null;
    receipt: {
        version: number;
        operationId: string;
        bodySha256: string;
        blobSha256: string;
        bytes: number;
        profileId: string;
        storeId: string;
        documentId: string;
        sourcePin: string;
    };
}
const uuid = /^[a-f\d]{8}-[a-f\d]{4}-4[a-f\d]{3}-[89ab][a-f\d]{3}-[a-f\d]{12}$/;
const sha = /^[a-f\d]{64}$/;
export async function s1Hash(bytes: Uint8Array): Promise<string> {
    const digest = await crypto.subtle.digest('SHA-256', bytes.slice().buffer);
    return [...new Uint8Array(digest)].map((byte) => byte.toString(16).padStart(2, '0')).join('');
}

export function s1Business(body: string): Business {
    if (new TextEncoder().encode(body).length > 2048) throw Error('S1_BUSINESS_LIMIT');
    const value = JSON.parse(body) as Business;
    if (
        !value ||
        Object.keys(value).sort().join(',') !==
            'action,blobSha256,documentId,documentKey,generation,operationId,profileId,snapshotBodySha256,snapshotId,sourcePin,sourceSavedRevision,storeId,version' ||
        value.version !== 1 ||
        !['export', 'import'].includes(value.action) ||
        ![value.operationId, value.documentId, value.profileId, value.storeId].every((id) => uuid.test(id)) ||
        !/^[a-f\d]{40}$/.test(value.sourcePin) ||
        !sha.test(value.blobSha256) ||
        !/^[a-z\d_-]{1,64}$/.test(value.documentKey) ||
        !Number.isSafeInteger(value.generation) ||
        value.generation < 1 ||
        !Number.isSafeInteger(value.sourceSavedRevision) ||
        value.sourceSavedRevision < 1 ||
        (value.action === 'export'
            ? value.snapshotId !== null || value.snapshotBodySha256 !== null
            : !uuid.test(value.snapshotId || '') || !sha.test(value.snapshotBodySha256 || ''))
    )
        throw Error('S1_BUSINESS_INVALID');
    return value;
}

// Inspect the small wire dimensions before the existing decoder allocates pixels.
export async function s1Read(bytes: Uint8Array): Promise<{ state: State; content: S1Content }> {
    if (!(bytes instanceof Uint8Array) || bytes.length < 28 || bytes.length > 1048576)
        throw Error('S1_PROJECT_LIMIT');
    const view = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength),
        width = view.getUint32(8, true),
        height = view.getUint32(12, true),
        count = view.getUint32(16, true);
    if (
        !width ||
        !height ||
        width > 64 ||
        height > 64 ||
        !count ||
        count > 2 ||
        width * height * count > 8192
    )
        throw Error('S1_CONTENT_LIMIT');
    const state = decodeProject(bytes, desktopLimits);
    return { state, content: await s1StateProof(state) };
}
export async function s1StateProof(state: State): Promise<S1Content> {
    if (
        state.width > 64 ||
        state.height > 64 ||
        state.layers.length > 2 ||
        state.width * state.height * state.layers.length > 8192
    )
        throw Error('S1_CONTENT_LIMIT');
    const layers: S1Content['layers'] = [];
    for (const layer of state.layers)
        layers.push({
            name: layer.name,
            visible: layer.visible,
            rgbaSha256: await s1Hash(
                new Uint8Array(layer.pixels.buffer, layer.pixels.byteOffset, layer.pixels.byteLength),
            ),
        });
    return {
        width: state.width,
        height: state.height,
        active: state.active,
        background: state.background,
        layers,
    };
}

export class PaintAdapter {
    constructor(readonly initial: S1Status) {}
    static async status(owner?: S1Owner): Promise<S1Status | undefined> {
        if (!isDesktop()) return;
        const status = await window.__TAURI__!.core.invoke<S1Status | null>('paint_s1_status', {
            owner: owner || null,
        });
        if (!status) return;
        if (
            !status.identity ||
            !/^[a-f\d]{40}$/.test(status.identity.sourcePin) ||
            ![
                status.identity.profileId,
                status.identity.storeId,
                status.identity.instanceId,
                status.documentId,
            ].every((id) => uuid.test(id)) ||
            status.resourceProfile !== 'desktop' ||
            !Number.isSafeInteger(status.pid) ||
            status.pid < 1 ||
            !Number.isInteger(status.candidates) ||
            status.candidates < 0 ||
            status.candidates > 2 ||
            !Number.isInteger(status.operations) ||
            status.operations < 0 ||
            status.operations > 16 ||
            !Array.isArray(status.operationBodies) ||
            status.operationBodies.length > 16 ||
            typeof status.operationUnknown !== 'boolean' ||
            status.hostRegistration !== false ||
            status.acceptedClose !== false
        )
            throw Error('S1_STATUS_INVALID');
        for (const body of status.operationBodies) s1Business(body);
        return status;
    }
    body(
        action: 'export' | 'import',
        prepared: S1Prepared,
        owner: Pick<S1Owner, 'key' | 'generation' | 'savedRevision'>,
    ): string {
        return JSON.stringify({
            version: 1,
            operationId: crypto.randomUUID(),
            action,
            sourcePin: this.initial.identity.sourcePin,
            profileId: this.initial.identity.profileId,
            storeId: this.initial.identity.storeId,
            documentId: this.initial.documentId,
            documentKey: owner.key,
            generation: owner.generation,
            sourceSavedRevision: owner.savedRevision,
            blobSha256: prepared.blobSha256,
            snapshotId: action === 'import' ? s1Business(prepared.manifest!.body).operationId : null,
            snapshotBodySha256: action === 'import' ? prepared.manifest!.bodySha256 : null,
        } satisfies Business);
    }
    async read(prepared: S1Prepared): Promise<{ bytes: Uint8Array; content: S1Content }> {
        if (
            !prepared ||
            !uuid.test(prepared.token) ||
            !sha.test(prepared.blobSha256) ||
            prepared.bytes < 28 ||
            prepared.bytes > 1048576 ||
            prepared.documentId !== this.initial.documentId
        )
            throw Error('S1_CANDIDATE_INVALID');
        const data = await window.__TAURI__!.core.invoke<ArrayBuffer>('paint_s1_bytes', {
            identity: this.initial.identity,
            token: prepared.token,
        });
        if (!(data instanceof ArrayBuffer) || data.byteLength !== prepared.bytes)
            throw Error('S1_BYTES_INVALID');
        const bytes = new Uint8Array(data);
        if ((await s1Hash(bytes)) !== prepared.blobSha256) throw Error('S1_HASH_MISMATCH');
        const { content } = await s1Read(bytes);
        if (prepared.manifest) {
            const manifest = prepared.manifest,
                value = s1Business(manifest.body);
            if (
                manifest.version !== 1 ||
                (await s1Hash(new TextEncoder().encode(manifest.body))) !== manifest.bodySha256 ||
                manifest.blobSha256 !== prepared.blobSha256 ||
                value.blobSha256 !== prepared.blobSha256 ||
                manifest.bytes !== bytes.length ||
                value.sourcePin !== this.initial.identity.sourcePin ||
                JSON.stringify(manifest.content) !== JSON.stringify(content)
            )
                throw Error('S1_MANIFEST_READER_MISMATCH');
        }
        return { bytes, content };
    }
    async outcome(value: S1Outcome, body: string): Promise<S1Outcome> {
        const business = s1Business(body),
            receipt = value?.receipt;
        if (
            !value ||
            !['accepted', 'published_unknown'].includes(value.phase) ||
            (value.phase === 'accepted'
                ? value.error !== null
                : typeof value.error !== 'string' || !value.error || value.error.length > 1024) ||
            !receipt ||
            receipt.version !== 1 ||
            receipt.operationId !== business.operationId ||
            receipt.bodySha256 !== (await s1Hash(new TextEncoder().encode(body))) ||
            receipt.blobSha256 !== business.blobSha256 ||
            receipt.sourcePin !== business.sourcePin ||
            receipt.profileId !== business.profileId ||
            receipt.storeId !== business.storeId ||
            receipt.documentId !== business.documentId ||
            !Number.isSafeInteger(receipt.bytes) ||
            receipt.bytes < 28 ||
            receipt.bytes > 1048576
        )
            throw Error('S1_RECEIPT_UNCONFIRMED');
        return value;
    }
    async cancel(token: string): Promise<void> {
        await window.__TAURI__!.core.invoke('paint_s1_cancel', { identity: this.initial.identity, token });
    }
}
