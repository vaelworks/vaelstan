/**
 * IndexedDB persistence for the single saved personal background.
 *
 * One database, one store, one record: saving replaces the previous
 * background outright, so there is never a gallery of user images in
 * this browser. Only the re-encoded, metadata-free blob is stored —
 * never the original file, its name, or any metadata stripped during
 * re-encoding. Every operation fails closed as a typed result and
 * never throws; an unavailable database (private mode, blocked
 * storage) is reported distinctly so the controller can keep the
 * tab-only experience working without alarming the user on load.
 */
import {
	clampBackgroundOpacityPercent,
	type BackgroundImageFormat,
	type SavedBackground
} from './personal-background.js';

/** The one record this module stores. */
const RECORD_KEY = 'current';

/** Storage adapter the controller depends on (injectable in tests). */
export interface BackgroundStorage {
	/** Load the saved record, if any. */
	load(): Promise<BackgroundLoadResult>;
	/** Replace the saved record with `record`. */
	save(record: SavedBackground): Promise<BackgroundWriteResult>;
	/** Delete the saved record, if any. */
	deleteSaved(): Promise<BackgroundWriteResult>;
}

/** Load outcome; `unavailable` means no usable database in this browser. */
export type BackgroundLoadResult =
	{ ok: true; record: SavedBackground | null } | { ok: false; unavailable: boolean };

/** Save/delete outcome. */
export type BackgroundWriteResult = { ok: true } | { ok: false; unavailable: boolean };

const DATABASE_NAME = 'vaelstan-personal-background';
const DATABASE_VERSION = 1;
const STORE_NAME = 'backgrounds';

/** Stored record shape; validated again on the way back out. */
interface StoredBackgroundRecord {
	blob: Blob;
	opacityPercent: number;
	format: BackgroundImageFormat;
	width: number;
	height: number;
}

function isStoredRecord(value: unknown): value is StoredBackgroundRecord {
	if (value === null || typeof value !== 'object') return false;
	const record = value as Record<string, unknown>;
	return (
		record.blob instanceof Blob &&
		(record.format === 'png' || record.format === 'jpeg' || record.format === 'webp') &&
		typeof record.width === 'number' &&
		typeof record.height === 'number'
	);
}

/** Promisify one IDB request; resolves null instead of rejecting. */
function requestValue<T>(request: IDBRequest<T>): Promise<T | null> {
	return new Promise((resolve) => {
		request.onsuccess = () => resolve(request.result);
		request.onerror = () => resolve(null);
	});
}

/** Await one IDB transaction; resolves false on error or abort. */
function transactionDone(transaction: IDBTransaction): Promise<boolean> {
	return new Promise((resolve) => {
		transaction.oncomplete = () => resolve(true);
		transaction.onerror = () => resolve(false);
		transaction.onabort = () => resolve(false);
	});
}

/**
 * Open the background database, creating the single-record store on
 * first use. Resolves null when IndexedDB is unavailable or blocked.
 */
function openDatabase(): Promise<IDBDatabase | null> {
	if (typeof indexedDB === 'undefined') return Promise.resolve(null);
	return new Promise((resolve) => {
		let request: IDBOpenDBRequest;
		try {
			request = indexedDB.open(DATABASE_NAME, DATABASE_VERSION);
		} catch {
			resolve(null);
			return;
		}
		request.onupgradeneeded = () => {
			const db = request.result;
			if (!db.objectStoreNames.contains(STORE_NAME)) {
				db.createObjectStore(STORE_NAME);
			}
		};
		request.onsuccess = () => resolve(request.result);
		request.onerror = () => resolve(null);
		request.onblocked = () => resolve(null);
	});
}

/** The IndexedDB-backed storage adapter used in the browser. */
export const indexedDbBackgroundStorage: BackgroundStorage = {
	async load(): Promise<BackgroundLoadResult> {
		const db = await openDatabase();
		if (db === null) return { ok: false, unavailable: true };
		try {
			const tx = db.transaction(STORE_NAME, 'readonly');
			const raw = await requestValue(tx.objectStore(STORE_NAME).get(RECORD_KEY));
			const done = await transactionDone(tx);
			if (!done) return { ok: false, unavailable: false };
			if (raw === undefined || raw === null) return { ok: true, record: null };
			if (!isStoredRecord(raw)) return { ok: false, unavailable: false };
			return {
				ok: true,
				record: {
					blob: raw.blob,
					opacityPercent: clampBackgroundOpacityPercent(raw.opacityPercent),
					format: raw.format,
					width: raw.width,
					height: raw.height
				}
			};
		} catch {
			return { ok: false, unavailable: false };
		} finally {
			db.close();
		}
	},

	async save(record: SavedBackground): Promise<BackgroundWriteResult> {
		const db = await openDatabase();
		if (db === null) return { ok: false, unavailable: true };
		try {
			const stored: StoredBackgroundRecord = {
				blob: record.blob,
				opacityPercent: clampBackgroundOpacityPercent(record.opacityPercent),
				format: record.format,
				width: record.width,
				height: record.height
			};
			const tx = db.transaction(STORE_NAME, 'readwrite');
			tx.objectStore(STORE_NAME).put(stored, RECORD_KEY);
			const done = await transactionDone(tx);
			return done ? { ok: true } : { ok: false, unavailable: false };
		} catch {
			return { ok: false, unavailable: false };
		} finally {
			db.close();
		}
	},

	async deleteSaved(): Promise<BackgroundWriteResult> {
		const db = await openDatabase();
		if (db === null) return { ok: false, unavailable: true };
		try {
			const tx = db.transaction(STORE_NAME, 'readwrite');
			tx.objectStore(STORE_NAME).delete(RECORD_KEY);
			const done = await transactionDone(tx);
			return done ? { ok: true } : { ok: false, unavailable: false };
		} catch {
			return { ok: false, unavailable: false };
		} finally {
			db.close();
		}
	}
};
