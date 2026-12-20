import { cleanup, fireEvent, render, screen, within } from '@testing-library/svelte';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import ChatRoute from '#lib/components/chat/ChatRoute.svelte';
import { ChatController, type ChatLockManager } from '#lib/chat/controller.svelte.js';
import {
	CHAT_HISTORY_CHOICE_KEY,
	chatHistoryChoiceStorageKey,
	CHAT_HISTORY_LIMITS,
	deriveConversationTitle,
	loadHistory,
	loadHistoryChoice,
	saveHistory,
	saveHistoryChoice,
	trimMessages,
	type StoredConversation
} from '#lib/chat/history.js';
import { splitMessageSegments } from '#lib/chat/render.js';

const CONVERSATION = 'chat_0123456789abcdef0123456789abcdef';
const SERVER_KEY = 'vaelstan:sample-workspace:chat-history:server:v1';
const LOCAL_KEY = 'vaelstan:sample-workspace:chat-history:local:v1';

function sseEvent(kind: 'delta' | 'done' | 'error', seq: number, extra: object = {}): string {
	return `event: ${kind}\ndata: ${JSON.stringify({ conversation: CONVERSATION, turn_id: 't1', seq, kind, ...extra })}\n\n`;
}

function fakeResponse(chunks: string[]): Response {
	const stream = new ReadableStream<Uint8Array>({
		start(controller) {
			for (const chunk of chunks) controller.enqueue(new TextEncoder().encode(chunk));
			controller.close();
		}
	});
	return {
		ok: true,
		status: 200,
		headers: new Headers({ 'x-chat-conversation': CONVERSATION }),
		body: stream
	} as unknown as Response;
}

function errorResponse(status: number, code: string, message: string): Response {
	return {
		ok: false,
		status,
		headers: new Headers(),
		body: null,
		json: async () => ({ error: { code, message } })
	} as unknown as Response;
}

function conversation(
	id: string,
	updatedAt: number,
	messageCount = 2,
	text = 'hello'
): StoredConversation {
	return {
		id,
		title: `Chat ${id}`,
		mode: 'server',
		createdAt: updatedAt - 10,
		updatedAt,
		messages: Array.from({ length: messageCount }, (_, index) => ({
			id: `${id}-m${index}`,
			role: index % 2 === 0 ? 'user' : 'assistant',
			text: index % 2 === 0 ? text : 'reply',
			status: 'done' as const,
			createdAt: updatedAt - 10 + index
		}))
	};
}

beforeEach(() => {
	localStorage.clear();
});

afterEach(() => {
	cleanup();
	localStorage.clear();
	vi.restoreAllMocks();
	vi.unstubAllGlobals();
});

describe('chat history store', () => {
	it('round-trips per mode under separate keys and never stores provider ids', () => {
		const serverChat = conversation('c-server', 2000);
		const localChat = { ...conversation('c-local', 3000), mode: 'local' as const };
		expect(saveHistory('server', [serverChat])).toBeNull();
		expect(saveHistory('local', [localChat])).toBeNull();

		expect(loadHistory('server').conversations.map((c) => c.id)).toEqual(['c-server']);
		expect(loadHistory('local').conversations.map((c) => c.id)).toEqual(['c-local']);
		const raw = localStorage.getItem(SERVER_KEY) ?? '';
		expect(JSON.parse(raw).version).toBe(2);
		expect(JSON.parse(raw).generation).toBe(0);
		expect(raw).not.toContain(CONVERSATION);
		expect(raw).not.toContain('turn_id');
	});

	it('records the per-mode choice before anything is saved', () => {
		expect(loadHistoryChoice('server')).toBeNull();
		expect(saveHistoryChoice('server', 'ephemeral')).toBeNull();
		expect(loadHistoryChoice('server')).toBe('ephemeral');
		expect(loadHistoryChoice('local')).toBeNull();
	});

	it('surfaces corrupt and unknown-version storage instead of throwing', () => {
		localStorage.setItem(SERVER_KEY, '{not json');
		const corrupt = loadHistory('server');
		expect(corrupt.conversations).toEqual([]);
		expect(corrupt.error).toBeTruthy();

		localStorage.setItem(
			SERVER_KEY,
			JSON.stringify({ version: 99, mode: 'server', conversations: [] })
		);
		expect(loadHistory('server').error).toBeTruthy();
	});

	it('sanitizes on load: streaming becomes interrupted, junk is dropped, text is capped', () => {
		localStorage.setItem(
			SERVER_KEY,
			JSON.stringify({
				version: 1,
				mode: 'server',
				conversations: [
					{
						id: 'c1',
						title: 'Kept',
						createdAt: 10,
						updatedAt: 20,
						messages: [
							{ id: 'm1', role: 'user', text: 'x'.repeat(9000), status: 'done', createdAt: 10 },
							{ id: 'm2', role: 'assistant', text: 'partial', status: 'streaming', createdAt: 11 },
							{ id: 'm3', role: 'system', text: 'junk', status: 'done', createdAt: 12 },
							{ id: 'm4', role: 'assistant', text: 42, status: 'done', createdAt: 13 },
							{
								id: 'm5',
								role: 'assistant',
								text: 'boom',
								status: 'error',
								errorText: 'no',
								createdAt: 14
							},
							'not a message'
						]
					},
					{ id: 'c2', title: 'Empty after sanitize', createdAt: 1, updatedAt: 2, messages: [] },
					'not a conversation'
				]
			})
		);
		const loaded = loadHistory('server');
		expect(loaded.error).toBeNull();
		expect(loaded.conversations).toHaveLength(1);
		const messages = loaded.conversations[0]?.messages ?? [];
		expect(messages.map((m) => m.id)).toEqual(['m1', 'm2', 'm5']);
		expect(messages[0]?.text).toHaveLength(CHAT_HISTORY_LIMITS.maxMessageChars);
		expect(messages[1]?.status).toBe('interrupted');
		expect(messages[2]?.errorText).toBe('no');
		// A stored mode field cannot smuggle a conversation across modes.
		expect(loaded.conversations[0]?.mode).toBe('server');
	});

	it('enforces conversation, message, and byte bounds on save', () => {
		const many = Array.from({ length: 25 }, (_, i) => conversation(`c${i}`, 1000 + i));
		expect(saveHistory('server', many)).toBeNull();
		const loaded = loadHistory('server');
		expect(loaded.conversations).toHaveLength(CHAT_HISTORY_LIMITS.maxConversations);
		expect(loaded.conversations[0]?.id).toBe('c24'); // newest kept

		const long = Array.from({ length: 60 }, (_, i) =>
			conversation(`big${i}`, 5000 + i, 2, 'y'.repeat(8000))
		);
		expect(saveHistory('server', long)).toBeNull();
		const raw = localStorage.getItem(SERVER_KEY) ?? '';
		expect(new TextEncoder().encode(raw).length).toBeLessThanOrEqual(
			CHAT_HISTORY_LIMITS.maxStoredBytes
		);
		expect(loadHistory('server').conversations.length).toBeGreaterThan(0);
	});

	it('returns a safe error when storage denies writes, and keeps working in memory', () => {
		const denied = {
			getItem: () => null,
			setItem: () => {
				throw new Error('quota');
			},
			removeItem: () => undefined
		};
		expect(saveHistory('server', [conversation('c1', 100)], denied)).toBeTruthy();
		expect(saveHistoryChoice('server', 'save', denied)).toBeTruthy();
		expect(loadHistory('server', denied).conversations).toEqual([]);
	});

	it('trims oldest pairs first and derives titles', () => {
		const messages = Array.from({ length: 6 }, (_, i) => ({
			id: `m${i}`,
			role: i % 2 === 0 ? 'user' : 'assistant',
			text: 't',
			status: 'done' as const,
			createdAt: i
		}));
		expect(trimMessages(messages, 4).map((m) => m.id)).toEqual(['m2', 'm3', 'm4', 'm5']);
		expect(deriveConversationTitle('  hello\n  there  ')).toBe('hello there');
		expect(deriveConversationTitle('')).toBe('New chat');
		expect(deriveConversationTitle('a'.repeat(80))).toHaveLength(60);
	});

	it('splits fenced code with its language and keeps everything else literal', () => {
		expect(splitMessageSegments('before\n```ts\nconst x = 1;\n```\nafter')).toEqual([
			{ type: 'text', text: 'before\n' },
			{ type: 'code', text: 'const x = 1;', lang: 'ts' },
			{ type: 'text', text: '\nafter' }
		]);
		const hostile = '<img src=x onerror=alert(1)>\n```<script>\ncode\n```';
		const segments = splitMessageSegments(hostile);
		expect(segments[0]).toEqual({ type: 'text', text: '<img src=x onerror=alert(1)>\n' });
		expect(segments[1]).toMatchObject({ type: 'code', lang: 'text' });
	});
});

describe('ChatController local demo engine', () => {
	it('answers from the bundled files with no fetch at all', async () => {
		const fetchFn = vi.fn(async () => {
			throw new Error('must not fetch');
		});
		const chat = new ChatController({
			engine: 'local',
			fetchFn: fetchFn as unknown as typeof fetch,
			localIntervalMs: 1,
			localWordsPerTick: 50
		});
		expect(await chat.send('How does literal search work in this notebook?')).toBe(true);
		expect(chat.messages.map((m) => [m.role, m.status])).toEqual([
			['user', 'done'],
			['assistant', 'done']
		]);
		expect(chat.messages[1]?.text).toContain('Search is literal');
		expect(chat.messages[1]?.text).toContain('README.md:');
		expect(fetchFn).not.toHaveBeenCalled();
	});

	it('stop keeps the partial local answer and retry finishes it by user action', async () => {
		const chat = new ChatController({
			engine: 'local',
			localIntervalMs: 20,
			localWordsPerTick: 1
		});
		const sending = chat.send('How does literal search work in this notebook?');
		await vi.waitFor(() => expect(chat.busy).toBe(true));
		await vi.waitFor(() => expect(chat.messages[1]?.text.length ?? 0).toBeGreaterThan(0));
		chat.stop();
		await sending;
		expect(chat.messages[1]).toMatchObject({ status: 'cancelled' });
		expect(chat.messages[1]?.text.length).toBeGreaterThan(0);
		expect(chat.canRetry).toBe(true);

		expect(chat.retryLast()).toBe(true);
		await vi.waitFor(() => expect(chat.busy).toBe(false));
		expect(chat.messages.filter((m) => m.role === 'user')).toHaveLength(1);
		expect(chat.messages[1]).toMatchObject({ status: 'done' });
		expect(chat.messages[1]?.text).toContain('Search is literal');
	});

	it('surfaces a local builder failure generically and retries to success', async () => {
		let attempts = 0;
		const chat = new ChatController({
			engine: 'local',
			localIntervalMs: 1,
			localWordsPerTick: 50,
			buildLocalAnswerFn: (prompt) => {
				attempts += 1;
				if (attempts === 1) throw new Error(`internal detail about ${prompt}`);
				return {
					body: 'Recovered answer.',
					sources: [],
					code: null,
					followUps: [],
					kind: 'help' as const
				};
			}
		});
		await chat.send('secret prompt words');
		expect(chat.messages[1]).toMatchObject({ status: 'error' });
		expect(chat.messages[1]?.errorText).not.toContain('secret prompt words');
		expect(chat.retryLast()).toBe(true);
		await vi.waitFor(() => expect(chat.busy).toBe(false));
		expect(chat.messages[1]).toMatchObject({ status: 'done', text: 'Recovered answer.' });
		expect(attempts).toBe(2);
	});
});

describe('ChatController server retry (user action only)', () => {
	it('retries a pre-stream rejection without duplicating the user message or replaying ids', async () => {
		const bodies: Record<string, string>[] = [];
		let calls = 0;
		const fetchFn = vi.fn(async (_url: unknown, init?: RequestInit) => {
			calls += 1;
			bodies.push(JSON.parse(String(init?.body)) as Record<string, string>);
			if (calls === 1) return errorResponse(409, 'busy', 'A reply is already in progress.');
			return fakeResponse([sseEvent('delta', 1, { text: 'recovered' }), sseEvent('done', 2)]);
		});
		const chat = new ChatController({ fetchFn: fetchFn as unknown as typeof fetch });
		await chat.send('retry me');
		expect(chat.messages.map((m) => m.role)).toEqual(['user']);
		expect(chat.errorMessage).toBe('A reply is already in progress.');
		expect(chat.canRetry).toBe(true);
		expect(fetchFn).toHaveBeenCalledTimes(1); // no automatic retry

		expect(chat.retryLast()).toBe(true);
		await vi.waitFor(() => expect(chat.busy).toBe(false));
		expect(fetchFn).toHaveBeenCalledTimes(2);
		expect(chat.messages.map((m) => [m.role, m.text])).toEqual([
			['user', 'retry me'],
			['assistant', 'recovered']
		]);
		expect(bodies[0]?.conversation).toBeUndefined();
		expect(bodies[1]?.conversation).toBeUndefined();
		expect(bodies[1]?.turn_id).not.toBe(bodies[0]?.turn_id);
	});

	it('retries an in-stream failure into the same assistant placeholder', async () => {
		let calls = 0;
		const fetchFn = vi.fn(async () => {
			calls += 1;
			if (calls === 1) {
				return fakeResponse([
					sseEvent('delta', 1, { text: 'partial' }),
					sseEvent('error', 2, { code: 'timeout', message: 'The request timed out.' })
				]);
			}
			return fakeResponse([sseEvent('delta', 1, { text: 'full reply' }), sseEvent('done', 2)]);
		});
		const chat = new ChatController({ fetchFn: fetchFn as unknown as typeof fetch });
		await chat.send('question');
		expect(chat.messages[1]).toMatchObject({ status: 'error', text: 'partial' });
		expect(chat.retryLast()).toBe(true);
		await vi.waitFor(() => expect(chat.busy).toBe(false));
		expect(calls).toBe(2);
		expect(chat.messages.map((m) => m.role)).toEqual(['user', 'assistant']);
		expect(chat.messages[1]).toMatchObject({ status: 'done', text: 'full reply' });
	});
});

describe('ChatController persistence', () => {
	it('writes nothing before the choice, then saves without provider or turn ids', async () => {
		const bodies: Record<string, string>[] = [];
		const fetchFn = async (_url: unknown, init?: RequestInit) => {
			bodies.push(JSON.parse(String(init?.body)) as Record<string, string>);
			return fakeResponse([sseEvent('delta', 1, { text: 'hello there' }), sseEvent('done', 2)]);
		};
		const chat = new ChatController({ fetchFn: fetchFn as unknown as typeof fetch });
		chat.configure('server');
		expect(chat.historyChoice).toBeNull();
		await chat.send('first question');
		expect(localStorage.getItem(SERVER_KEY)).toBeNull();

		expect(await chat.setHistoryChoice('save')).toBe(true);
		const raw = localStorage.getItem(SERVER_KEY) ?? '';
		expect(raw).toContain('first question');
		expect(raw).toContain('hello there');
		expect(raw).not.toContain(CONVERSATION);
		expect(raw).not.toContain(bodies[0]?.turn_id ?? 'missing-turn-id');
	});

	it('ephemeral choice keeps everything in memory across sends', async () => {
		const chat = new ChatController({ engine: 'local', localIntervalMs: 1, localWordsPerTick: 50 });
		chat.configure('static');
		await chat.setHistoryChoice('ephemeral');
		await chat.send('hello');
		expect(chat.messages).toHaveLength(2);
		// The choice is recorded in an empty envelope; no message text is stored.
		const envelope = JSON.parse(localStorage.getItem(LOCAL_KEY) ?? '{}') as {
			choice?: unknown;
			conversations?: unknown[];
		};
		expect(envelope.choice).toBe('ephemeral');
		expect(envelope.conversations).toEqual([]);
		expect(localStorage.getItem(LOCAL_KEY) ?? '').not.toContain('hello');
		const reloaded = new ChatController({ engine: 'local' });
		reloaded.configure('static');
		expect(reloaded.historyChoice).toBe('ephemeral');
		expect(reloaded.messages).toEqual([]);
	});

	it('loads a saved server transcript as restored and starts new on send', async () => {
		const bodies: Record<string, string>[] = [];
		const fetchFn = vi.fn(async (_url: unknown, init?: RequestInit) => {
			bodies.push(JSON.parse(String(init?.body)) as Record<string, string>);
			return fakeResponse([sseEvent('delta', 1, { text: 'reply' }), sseEvent('done', 2)]);
		});
		const first = new ChatController({ fetchFn: fetchFn as unknown as typeof fetch });
		first.configure('server');
		await first.setHistoryChoice('save');
		await first.send('original question');
		const originalId = first.activeId;

		const reloaded = new ChatController({ fetchFn: fetchFn as unknown as typeof fetch });
		reloaded.configure('server');
		expect(reloaded.activeId).toBe(originalId);
		expect(reloaded.isRestoredTranscript).toBe(true);
		expect(reloaded.messages.map((m) => m.text)).toEqual(['original question', 'reply']);

		await reloaded.send('follow up text');
		// A new local conversation; the saved transcript is untouched, and
		// the new server turn carries no stored conversation id.
		expect(reloaded.activeId).not.toBe(originalId);
		expect(reloaded.conversations).toHaveLength(2);
		expect(bodies[1]?.conversation).toBeUndefined();
		expect(bodies[1]?.text).toBe('follow up text');
		const kept = reloaded.conversations.find((c) => c.id === originalId);
		expect(kept?.messages.map((m) => m.text)).toEqual(['original question', 'reply']);
	});

	it('marks a mid-stream reload as interrupted and retries in place (local)', async () => {
		const chat = new ChatController({
			engine: 'local',
			localIntervalMs: 30,
			localWordsPerTick: 1
		});
		chat.configure('static');
		await chat.setHistoryChoice('save');
		const sending = chat.send('How does literal search work in this notebook?');
		await vi.waitFor(() => expect(chat.busy).toBe(true));
		// Let the throttled during-stream write land, then "reload".
		await new Promise((resolve) => setTimeout(resolve, 350));
		const raw = localStorage.getItem(LOCAL_KEY) ?? '';
		expect(raw).toContain('interrupted');

		const reloaded = new ChatController({
			engine: 'local',
			localIntervalMs: 1,
			localWordsPerTick: 50
		});
		reloaded.configure('static');
		expect(reloaded.messages[1]?.status).toBe('interrupted');
		expect(reloaded.messages[1]?.text.length ?? 0).toBeGreaterThan(0);

		chat.stop();
		await sending;

		// The reloaded interrupted reply offers a user-action retry that
		// completes the same conversation.
		expect(reloaded.canRetry).toBe(true);
		expect(reloaded.retryLast()).toBe(true);
		await vi.waitFor(() => expect(reloaded.busy).toBe(false));
		expect(reloaded.messages[1]).toMatchObject({ status: 'done' });
		expect(reloaded.messages[1]?.text).toContain('Search is literal');
		expect(reloaded.messages.filter((m) => m.role === 'user')).toHaveLength(1);
	});

	it('keeps conversations separate per mode and clears only the current mode', async () => {
		const local = new ChatController({
			engine: 'local',
			localIntervalMs: 1,
			localWordsPerTick: 50
		});
		local.configure('static');
		await local.setHistoryChoice('save');
		await local.send('local question');

		const server = new ChatController({ engine: 'server' });
		server.configure('server');
		await server.setHistoryChoice('save');
		server.conversations[0]!.messages.push({
			id: 'm-seed',
			role: 'user',
			text: 'seed',
			status: 'done',
			createdAt: 1
		});
		await server.setHistoryChoice('save'); // persists the seeded in-memory list

		expect(loadHistory('local').conversations).toHaveLength(1);
		expect(loadHistory('server').conversations).toHaveLength(1);

		expect(await server.clearConversations()).toBe(true);
		expect(loadHistory('server').conversations).toEqual([]);
		expect(loadHistory('local').conversations).toHaveLength(1);
		expect(server.messages).toEqual([]);
	});

	it('renames, deletes, and preserves per-conversation drafts', async () => {
		const chat = new ChatController({ engine: 'local', localIntervalMs: 1, localWordsPerTick: 50 });
		chat.configure('static');
		await chat.setHistoryChoice('save');
		await chat.send('first topic');
		const firstId = chat.activeId ?? '';
		chat.setDraft('draft for first');

		expect(await chat.renameConversation(firstId, '  Renamed chat  ')).toBe(true);
		expect(chat.activeConversation?.title).toBe('Renamed chat');
		expect(await chat.renameConversation(firstId, '   ')).toBe(false);

		expect(chat.newConversation()).toBe(true);
		expect(chat.draft).toBe('');
		chat.setDraft('draft for second');
		expect(chat.selectConversation(firstId)).toBe(true);
		expect(chat.draft).toBe('draft for first');

		expect(await chat.deleteConversation(firstId)).toBe(true);
		expect(chat.conversations.some((c) => c.id === firstId)).toBe(false);
		expect(chat.selectConversation(firstId)).toBe(false);
		expect(loadHistory('local').conversations.some((c) => c.title === 'Renamed chat')).toBe(false);
	});

	it('surfaces a denied-storage save without losing the conversation', async () => {
		const denied = {
			getItem: () => null,
			setItem: () => {
				throw new Error('denied');
			},
			removeItem: () => undefined
		};
		const chat = new ChatController({
			engine: 'local',
			storage: denied,
			localIntervalMs: 1,
			localWordsPerTick: 50
		});
		chat.configure('static');
		expect(await chat.setHistoryChoice('save')).toBe(false);
		expect(chat.storageError).toBeTruthy();
		await chat.send('kept in memory');
		expect(chat.messages.map((m) => m.text)).toContain('kept in memory');
		expect(chat.storageError).toBeTruthy();
	});
});

describe('chat pane history flows', () => {
	function renderStatic(chat: ChatController) {
		return render(ChatRoute, { props: { chat, mode: 'static' as const } });
	}

	it('shows the save notice before storage, then persists after the choice', async () => {
		const chat = new ChatController({ engine: 'local', localIntervalMs: 1, localWordsPerTick: 50 });
		renderStatic(chat);
		expect(screen.getByText(/Nothing is stored until you choose/)).toBeTruthy();
		const composer = screen.getByLabelText('Chat message') as HTMLTextAreaElement;
		await fireEvent.input(composer, { target: { value: 'hello' } });
		await fireEvent.keyDown(composer, { key: 'Enter' });
		await vi.waitFor(() => expect(chat.busy).toBe(false));
		expect(localStorage.getItem(LOCAL_KEY)).toBeNull();

		await fireEvent.click(screen.getByRole('button', { name: 'Save in this browser' }));
		await vi.waitFor(() => expect(localStorage.getItem(LOCAL_KEY)).toContain('hello'));
		expect(await screen.findByText(/History is saved in this browser only/)).toBeTruthy();
	});

	it('keeps the session private when the user declines saving', async () => {
		const chat = new ChatController({ engine: 'local', localIntervalMs: 1, localWordsPerTick: 50 });
		renderStatic(chat);
		await fireEvent.click(screen.getByRole('button', { name: 'Keep private — don’t save' }));
		expect(
			await screen.findByText(/Private session: new conversations live in memory only/)
		).toBeTruthy();

		const composer = screen.getByLabelText('Chat message') as HTMLTextAreaElement;
		await fireEvent.input(composer, { target: { value: 'hello' } });
		await fireEvent.keyDown(composer, { key: 'Enter' });
		await vi.waitFor(() => expect(chat.busy).toBe(false));
		expect(chat.messages).toHaveLength(2);
		expect(
			(JSON.parse(localStorage.getItem(LOCAL_KEY) ?? '{}') as { conversations?: unknown[] })
				.conversations
		).toEqual([]);
		expect(localStorage.getItem(LOCAL_KEY) ?? '').not.toContain('hello');
	});

	it('renames and deletes from the sidebar with confirmation, then clears all', async () => {
		const chat = new ChatController({ engine: 'local', localIntervalMs: 1, localWordsPerTick: 50 });
		chat.configure('static');
		await chat.setHistoryChoice('save');
		await chat.send('sidebar topic');
		renderStatic(chat);

		await fireEvent.click(
			screen.getByRole('button', { name: 'Rename conversation sidebar topic' })
		);
		const nameInput = screen.getByLabelText('Conversation name') as HTMLInputElement;
		await fireEvent.input(nameInput, { target: { value: 'Better name' } });
		await fireEvent.click(screen.getByRole('button', { name: 'Save name' }));
		expect(chat.activeConversation?.title).toBe('Better name');

		await fireEvent.click(
			await screen.findByRole('button', { name: 'Delete conversation Better name' })
		);
		const dialog = await screen.findByRole('alertdialog');
		await fireEvent.click(within(dialog).getByRole('button', { name: 'Delete conversation' }));
		await vi.waitFor(() => expect(chat.messages).toEqual([]));
		await vi.waitFor(() => expect(loadHistory('local').conversations).toEqual([]));

		// Seed again, then clear-all through its own confirmation.
		await chat.send('second topic');
		await fireEvent.click(screen.getByRole('button', { name: 'Clear all conversations' }));
		const clearDialog = await screen.findByRole('alertdialog');
		await fireEvent.click(
			within(clearDialog).getByRole('button', { name: 'Clear all conversations' })
		);
		await vi.waitFor(() => expect(chat.messages).toEqual([]));
		// Cleared on disk: empty envelope at an advanced generation.
		await vi.waitFor(() => expect(loadHistory('local').conversations).toEqual([]));
		expect(loadHistory('local').generation).toBeGreaterThan(0);
	});

	it('preserves the composer draft across unmount and remount (route change)', async () => {
		const chat = new ChatController({ engine: 'local' });
		const first = renderStatic(chat);
		const composer = screen.getByLabelText('Chat message') as HTMLTextAreaElement;
		await fireEvent.input(composer, { target: { value: 'unfinished thought' } });
		first.unmount();
		cleanup();

		renderStatic(chat);
		expect((screen.getByLabelText('Chat message') as HTMLTextAreaElement).value).toBe(
			'unfinished thought'
		);
	});

	it('opens conversations in a sheet on narrow layouts', async () => {
		const chat = new ChatController({ engine: 'local' });
		renderStatic(chat);
		await fireEvent.click(screen.getByRole('button', { name: 'Open conversations' }));
		const sheet = document.querySelector('[data-slot="sheet-content"]');
		expect(sheet).toBeTruthy();
		expect(within(sheet as HTMLElement).getByText('New chat')).toBeTruthy();
	});

	it('server banner offers Try again after a pre-stream rejection', async () => {
		let calls = 0;
		const fetchFn = vi.fn(async () => {
			calls += 1;
			if (calls === 1) return errorResponse(409, 'busy', 'A reply is already in progress.');
			return fakeResponse([sseEvent('delta', 1, { text: 'after retry' }), sseEvent('done', 2)]);
		});
		vi.stubGlobal('fetch', fetchFn);
		const chat = new ChatController({ fetchFn: fetchFn as unknown as typeof fetch });
		render(ChatRoute, { props: { chat, mode: 'server' as const } });
		const composer = screen.getByLabelText('Chat message') as HTMLTextAreaElement;
		await vi.waitFor(() => expect(document.activeElement).toBe(composer));
		await fireEvent.input(composer, { target: { value: 'retry please' } });
		await fireEvent.keyDown(composer, { key: 'Enter' });
		const retry = await screen.findByRole('button', { name: 'Try again' });
		await fireEvent.click(retry);
		expect(await screen.findByText('after retry')).toBeTruthy();
		expect(calls).toBe(2);
		expect(chat.messages.filter((m) => m.role === 'user')).toHaveLength(1);
	});

	it('Escape does not close chat and dialog focus returns to the opener', async () => {
		const chat = new ChatController({ engine: 'local', localIntervalMs: 1, localWordsPerTick: 50 });
		chat.configure('static');
		await chat.setHistoryChoice('save');
		await chat.send('escape topic');
		renderStatic(chat);
		const composer = screen.getByLabelText('Chat message') as HTMLTextAreaElement;
		await fireEvent.keyDown(composer, { key: 'Escape' });
		expect(screen.getByLabelText('Chat message')).toBeTruthy();

		const deleteButton = screen.getByRole('button', {
			name: 'Delete conversation escape topic'
		}) as HTMLButtonElement;
		deleteButton.focus();
		await fireEvent.click(deleteButton);
		const dialog = await screen.findByRole('alertdialog');
		await fireEvent.click(within(dialog).getByRole('button', { name: 'Keep conversation' }));
		await vi.waitFor(() => expect(screen.queryByRole('alertdialog')).toBeNull());
		await vi.waitFor(() => expect(document.activeElement).toBe(deleteButton), { timeout: 4000 });
	});
});

describe('chat history load bounds and truncation marks', () => {
	it('rejects oversized raw envelopes and mismatched modes before trusting them', () => {
		localStorage.setItem(SERVER_KEY, JSON.stringify('x'.repeat(600_000)));
		expect(loadHistory('server').conversations).toEqual([]);
		expect(loadHistory('server').error).toBeTruthy();

		localStorage.setItem(
			SERVER_KEY,
			JSON.stringify({ version: 1, mode: 'local', conversations: [conversation('c1', 100)] })
		);
		const mismatched = loadHistory('server');
		expect(mismatched.conversations).toEqual([]);
		expect(mismatched.error).toBeTruthy();
	});

	it('bounds traversal of hostile collections', () => {
		const many = Array.from({ length: 500 }, (_, i) => conversation(`c${i}`, 1000 + i));
		localStorage.setItem(
			SERVER_KEY,
			JSON.stringify({ version: 1, mode: 'server', conversations: many, deletedIds: [] })
		);
		const loaded = loadHistory('server');
		expect(loaded.error).toBeNull();
		expect(loaded.conversations.length).toBeLessThanOrEqual(CHAT_HISTORY_LIMITS.maxConversations);
	});

	it('reads legacy v1 tombstone envelopes and round-trips v2 generation', () => {
		localStorage.setItem(
			SERVER_KEY,
			JSON.stringify({
				version: 1,
				mode: 'server',
				conversations: [conversation('gone', 100), conversation('kept', 200)],
				deletedIds: ['gone']
			})
		);
		const legacy = loadHistory('server');
		expect(legacy.conversations.map((c) => c.id)).toEqual(['kept']);
		expect(legacy.generation).toBe(0);

		expect(saveHistory('server', [conversation('kept', 200)], undefined, 7)).toBeNull();
		const loaded = loadHistory('server');
		expect(loaded.generation).toBe(7);
		expect(JSON.parse(localStorage.getItem(SERVER_KEY) ?? '{}').version).toBe(2);
	});

	it('truncates by code point and marks the message, preserving a boundary emoji', () => {
		const text = `${'a'.repeat(7999)}😀${'b'.repeat(10)}`;
		const conv: StoredConversation = {
			...conversation('c-unicode', 1000),
			messages: [
				{ id: 'm1', role: 'user', text, status: 'done', createdAt: 1 },
				{ id: 'm2', role: 'assistant', text: 'ok', status: 'done', createdAt: 2 }
			]
		};
		expect(saveHistory('server', [conv])).toBeNull();
		const loaded = loadHistory('server').conversations[0];
		const first = loaded?.messages[0];
		expect(Array.from(first?.text ?? '')).toHaveLength(CHAT_HISTORY_LIMITS.maxMessageChars);
		expect(first?.text.endsWith('😀')).toBe(true);
		expect(first?.truncated).toBe(true);
	});
});

describe('chat history provenance: private never backfills, saved retained explicitly', () => {
	function fastLocal(): ChatController {
		return new ChatController({
			engine: 'local',
			localIntervalMs: 1,
			localWordsPerTick: 50
		});
	}

	it('re-enabling save preserves saved records and does not backfill private ones', async () => {
		const chat = fastLocal();
		chat.configure('static');
		await chat.setHistoryChoice('save');
		await chat.send('alpha saved topic');
		const savedId = chat.activeId;

		await chat.setHistoryChoice('ephemeral');
		await chat.send('beta private topic'); // forks away from the saved record
		expect(chat.activeId).not.toBe(savedId);
		expect(chat.activeConversation?.origin).toBe('private');
		let raw = localStorage.getItem(LOCAL_KEY) ?? '';
		expect(raw).toContain('alpha saved topic');
		expect(raw).not.toContain('beta private topic');

		await chat.setHistoryChoice('save'); // re-enable: merge, no backfill
		raw = localStorage.getItem(LOCAL_KEY) ?? '';
		expect(raw).toContain('alpha saved topic');
		expect(raw).not.toContain('beta private topic');
		expect(chat.diskSavedCount).toBe(1);

		// Explicit per-conversation consent promotes only that record.
		const privateId = chat.activeId ?? '';
		expect(await chat.promoteConversation(privateId)).toBe(true);
		raw = localStorage.getItem(LOCAL_KEY) ?? '';
		expect(raw).toContain('beta private topic');
		expect(chat.diskSavedCount).toBe(2);
		chat.dispose();
	});

	it('hidden saved records survive private reloads and can be deleted while private', async () => {
		const seed = fastLocal();
		seed.configure('static');
		await seed.setHistoryChoice('save');
		await seed.send('hidden alpha topic');
		await seed.setHistoryChoice('ephemeral');
		seed.dispose();

		const chat = fastLocal();
		chat.configure('static');
		expect(chat.historyChoice).toBe('ephemeral');
		expect(chat.messages).toEqual([]);
		expect(chat.diskSavedCount).toBe(1);
		expect(localStorage.getItem(LOCAL_KEY)).toContain('hidden alpha topic');

		expect(await chat.deleteSavedHistory()).toBe(true);
		expect(chat.diskSavedCount).toBe(0);
		expect(loadHistory('local').conversations).toEqual([]);
		expect(loadHistory('local').generation).toBeGreaterThan(0);

		await chat.setHistoryChoice('save');
		await chat.send('gamma after deletion');
		expect(localStorage.getItem(LOCAL_KEY)).not.toContain('hidden alpha topic');
		chat.dispose();
	});

	it('deleting a loaded saved conversation while private removes its disk copy', async () => {
		const chat = fastLocal();
		chat.configure('static');
		await chat.setHistoryChoice('save');
		await chat.send('delete me from disk');
		const id = chat.activeId ?? '';
		await chat.setHistoryChoice('ephemeral');
		expect(await chat.deleteConversation(id)).toBe(true);
		expect(loadHistory('local').conversations).toEqual([]);
		expect(loadHistory('local').generation).toBeGreaterThan(0);
		chat.dispose();
	});

	it('first-ever save promotes only after that explicit choice', async () => {
		const chat = fastLocal();
		chat.configure('static');
		await chat.send('before choice topic');
		expect(localStorage.getItem(LOCAL_KEY)).toBeNull();
		await chat.setHistoryChoice('save');
		expect(localStorage.getItem(LOCAL_KEY)).toContain('before choice topic');
		chat.dispose();
	});

	it('surfaces failed writes without losing the conversation, then recovers', async () => {
		const backing = new Map<string, string>();
		let fail = false;
		const storage = {
			getItem: (k: string) => backing.get(k) ?? null,
			setItem: (k: string, v: string) => {
				if (fail) throw new Error('denied');
				backing.set(k, v);
			},
			removeItem: (k: string) => void backing.delete(k)
		};
		const chat = new ChatController({
			engine: 'local',
			storage,
			localIntervalMs: 1,
			localWordsPerTick: 50
		});
		chat.configure('static');
		await chat.setHistoryChoice('save');
		fail = true;
		await chat.send('kept despite failure');
		expect(chat.storageError).toBeTruthy();
		expect(chat.messages.map((m) => m.text)).toContain('kept despite failure');
		fail = false;
		await chat.send('second persists now');
		expect(chat.storageError).toBeNull();
		const persisted = loadHistory('local', storage).conversations[0];
		expect(persisted?.messages.map((m) => m.text)).toContain('kept despite failure');
		expect(persisted?.messages.map((m) => m.text)).toContain('second persists now');
		chat.dispose();
	});
});

describe('cross-tab reconciliation during streaming', () => {
	function dispatchStorage(key: string): void {
		const event = new Event('storage');
		Object.assign(event, { key });
		window.dispatchEvent(event);
	}

	async function streamingSetup(): Promise<{
		tab1: ChatController;
		tab2: ChatController;
		sending: Promise<boolean>;
	}> {
		const tab1 = new ChatController({ engine: 'local', localIntervalMs: 20, localWordsPerTick: 1 });
		tab1.configure('static');
		await tab1.setHistoryChoice('save');
		const sending = tab1.send('How does literal search work in this notebook?');
		await vi.waitFor(() => expect(tab1.busy).toBe(true));
		await vi.waitFor(() => expect(tab1.messages[1]?.text.length ?? 0).toBeGreaterThan(0));
		const tab2 = new ChatController({ engine: 'local', localIntervalMs: 1, localWordsPerTick: 50 });
		tab2.configure('static');
		return { tab1, tab2, sending };
	}

	it('delete in another tab stops and discards the active stream without resurrection', async () => {
		const { tab1, tab2, sending } = await streamingSetup();
		const victimId = tab1.activeId ?? '';
		expect(tab2.conversations.some((c) => c.id === victimId)).toBe(true);
		expect(await tab2.deleteConversation(victimId)).toBe(true);
		await sending;
		await vi.waitFor(() => expect(tab1.busy).toBe(false));
		expect(tab1.storageConflict).toContain('deleted in another tab');
		expect(tab1.conversations.some((c) => c.id === victimId)).toBe(false);
		expect(loadHistory('local').conversations).toEqual([]);
		expect(localStorage.getItem(LOCAL_KEY) ?? '').not.toContain('literal search work');
		tab1.dispose();
		tab2.dispose();
	});

	it('clear in another tab during streaming is honoured the same way', async () => {
		const { tab1, tab2, sending } = await streamingSetup();
		expect(await tab2.clearConversations()).toBe(true);
		await sending;
		await vi.waitFor(() => expect(tab1.busy).toBe(false));
		expect(tab1.storageConflict).toContain('deleted in another tab');
		expect(loadHistory('local').conversations).toEqual([]);
		expect(localStorage.getItem(LOCAL_KEY) ?? '').not.toContain('literal search work');
		tab1.dispose();
		tab2.dispose();
	});

	it('deleting a different conversation mid-stream does not disturb or resurrect', async () => {
		const tab1 = new ChatController({ engine: 'local', localIntervalMs: 15, localWordsPerTick: 1 });
		tab1.configure('static');
		await tab1.setHistoryChoice('save');
		await tab1.send('first topic here');
		const firstId = tab1.activeId ?? '';
		tab1.newConversation();
		const sending = tab1.send('How does literal search work in this notebook?');
		await vi.waitFor(() => expect(tab1.messages[1]?.text.length ?? 0).toBeGreaterThan(0));

		const tab2 = new ChatController({ engine: 'local', localIntervalMs: 1, localWordsPerTick: 50 });
		tab2.configure('static');
		expect(await tab2.deleteConversation(firstId)).toBe(true);

		await sending;
		await vi.waitFor(() => expect(tab1.busy).toBe(false));
		expect(tab1.messages[1]).toMatchObject({ status: 'done' });
		const stored = loadHistory('local');
		expect(stored.conversations.map((c) => c.id)).not.toContain(firstId);
		expect(stored.conversations).toHaveLength(1);
		expect(tab1.storageConflict).toBeNull();
		tab1.dispose();
		tab2.dispose();
	});

	it('syncs the save/private choice across tabs and stops writes immediately', async () => {
		const tab1 = new ChatController({ engine: 'local', localIntervalMs: 1, localWordsPerTick: 50 });
		tab1.configure('static');
		await tab1.setHistoryChoice('save');
		await tab1.send('alpha synced topic');

		const tab2 = new ChatController({ engine: 'local', localIntervalMs: 1, localWordsPerTick: 50 });
		tab2.configure('static');
		await tab2.setHistoryChoice('ephemeral');
		dispatchStorage(chatHistoryChoiceStorageKey('local'));
		expect(tab1.historyChoice).toBe('ephemeral');

		await tab1.send('gamma must stay private');
		expect(localStorage.getItem(LOCAL_KEY) ?? '').not.toContain('gamma must stay private');

		await tab2.setHistoryChoice('save');
		dispatchStorage(chatHistoryChoiceStorageKey('local'));
		expect(tab1.historyChoice).toBe('save');
		// Re-enable in tab1 does not backfill its private conversation.
		expect(localStorage.getItem(LOCAL_KEY) ?? '').not.toContain('gamma must stay private');
		tab1.dispose();
		tab2.dispose();
	});

	it('applies another tab deletion via the controller listener with no pane mounted', async () => {
		const tab1 = new ChatController({ engine: 'local', localIntervalMs: 1, localWordsPerTick: 50 });
		tab1.configure('static');
		await tab1.setHistoryChoice('save');
		await tab1.send('away topic alpha');
		const id = tab1.activeId ?? '';

		const tab2 = new ChatController({ engine: 'local', localIntervalMs: 1, localWordsPerTick: 50 });
		tab2.configure('static');
		await tab2.deleteConversation(id);
		dispatchStorage(LOCAL_KEY);
		expect(tab1.conversations.some((c) => c.id === id)).toBe(false);
		expect(tab1.diskSavedCount).toBe(0);
		tab1.dispose();
		tab2.dispose();
	});
});

describe('retry state is scoped per conversation', () => {
	it('A/B selection retries each conversation with its own prompt exactly once', async () => {
		const bodies: Record<string, string>[] = [];
		const seen = new Map<string, number>();
		const fetchFn = vi.fn(async (_url: unknown, init?: RequestInit) => {
			const body = JSON.parse(String(init?.body)) as Record<string, string>;
			bodies.push(body);
			const text = body.text ?? '';
			const attempt = (seen.get(text) ?? 0) + 1;
			seen.set(text, attempt);
			if (text === 'prompt A' && attempt === 1) {
				return errorResponse(409, 'busy', 'A reply is already in progress.');
			}
			if (text === 'prompt B' && attempt === 1) {
				return fakeResponse([
					sseEvent('delta', 1, { text: 'partial B' }),
					sseEvent('error', 2, { code: 'timeout', message: 'The request timed out.' })
				]);
			}
			return fakeResponse([
				sseEvent('delta', 1, { text: `recovered ${text}` }),
				sseEvent('done', 2)
			]);
		});
		const chat = new ChatController({ fetchFn: fetchFn as unknown as typeof fetch });
		chat.configure('server');

		await chat.send('prompt A');
		const aId = chat.activeId ?? '';
		expect(chat.errorMessage).toContain('already in progress');

		chat.newConversation();
		await chat.send('prompt B');
		const bId = chat.activeId ?? '';
		expect(chat.messages[1]).toMatchObject({ status: 'error', text: 'partial B' });
		expect(chat.retryAssistantId).toBe(chat.messages[1]?.id);

		// Back in A: A's banner and A's retry (pre-stream, no placeholder).
		expect(chat.selectConversation(aId)).toBe(true);
		expect(chat.errorMessage).toContain('already in progress');
		expect(chat.retryAssistantId).toBeNull();
		expect(chat.retryLast()).toBe(true);
		await vi.waitFor(() => expect(chat.busy).toBe(false));
		expect(chat.messages.map((m) => [m.role, m.text])).toEqual([
			['user', 'prompt A'],
			['assistant', 'recovered prompt A']
		]);
		const bConv = chat.conversations.find((c) => c.id === bId);
		expect(bConv?.messages[1]).toMatchObject({ status: 'error', text: 'partial B' });

		// Back in B: B's own retry sends B's prompt, not A's.
		expect(chat.selectConversation(bId)).toBe(true);
		expect(chat.errorMessage).toBeNull();
		expect(chat.retryLast()).toBe(true);
		await vi.waitFor(() => expect(chat.busy).toBe(false));
		expect(chat.messages.map((m) => [m.role, m.text])).toEqual([
			['user', 'prompt B'],
			['assistant', 'recovered prompt B']
		]);
		expect(bodies.map((b) => b.text)).toEqual(['prompt A', 'prompt B', 'prompt A', 'prompt B']);
		expect(fetchFn).toHaveBeenCalledTimes(4);
		chat.dispose();
	});

	it('seeds retry for a restored interrupted conversation when selected, not only at load', async () => {
		const bConv: StoredConversation = {
			id: 'c-b-interrupted',
			title: 'B interrupted',
			mode: 'local',
			createdAt: 1000,
			updatedAt: 2000,
			messages: [
				{
					id: 'b-u1',
					role: 'user',
					text: 'How does literal search work in this notebook?',
					status: 'done',
					createdAt: 1000
				},
				{
					id: 'b-a1',
					role: 'assistant',
					text: 'Search is literal: partial',
					status: 'interrupted',
					createdAt: 1100
				}
			]
		};
		const aConv: StoredConversation = {
			...conversation('c-a-done', 3000),
			mode: 'local',
			title: 'A done',
			messages: [
				{ id: 'a-u1', role: 'user', text: 'done topic', status: 'done', createdAt: 2900 },
				{ id: 'a-a1', role: 'assistant', text: 'all done', status: 'done', createdAt: 2950 }
			]
		};
		expect(saveHistory('local', [bConv, aConv])).toBeNull();
		expect(saveHistoryChoice('local', 'save')).toBeNull();

		const chat = new ChatController({
			engine: 'local',
			localIntervalMs: 1,
			localWordsPerTick: 50
		});
		chat.configure('static');
		expect(chat.activeId).toBe('c-a-done'); // most recently updated first
		expect(chat.canRetry).toBe(false);

		expect(chat.selectConversation('c-b-interrupted')).toBe(true);
		expect(chat.canRetry).toBe(true);
		expect(chat.retryAssistantId).toBe('b-a1');
		expect(chat.retryLast()).toBe(true);
		await vi.waitFor(() => expect(chat.busy).toBe(false));
		expect(chat.messages[1]).toMatchObject({ status: 'done' });
		expect(chat.messages[1]?.text).toContain('Search is literal');
		expect(chat.messages.filter((m) => m.role === 'user')).toHaveLength(1);
		const aAfter = chat.conversations.find((c) => c.id === 'c-a-done');
		expect(aAfter?.messages[1]?.text).toBe('all done');
		chat.dispose();
	});

	it('marks a truncated server reply on reload while keeping the live text whole', async () => {
		const long = 'x'.repeat(9000);
		const fetchFn = async () =>
			fakeResponse([sseEvent('delta', 1, { text: long }), sseEvent('done', 2)]);
		const chat = new ChatController({ fetchFn: fetchFn as unknown as typeof fetch });
		chat.configure('server');
		await chat.setHistoryChoice('save');
		await chat.send('long reply please');
		expect(chat.messages[1]?.text).toHaveLength(9000);

		const reloaded = new ChatController({ fetchFn: fetchFn as unknown as typeof fetch });
		reloaded.configure('server');
		expect(Array.from(reloaded.messages[1]?.text ?? '')).toHaveLength(
			CHAT_HISTORY_LIMITS.maxMessageChars
		);
		expect(reloaded.messages[1]?.truncated).toBe(true);
		chat.dispose();
		reloaded.dispose();
	});
});

describe('locked generation coordination', () => {
	function fastLocal(extra: ConstructorParameters<typeof ChatController>[0] = {}): ChatController {
		return new ChatController({
			engine: 'local',
			localIntervalMs: 1,
			localWordsPerTick: 50,
			...extra
		});
	}

	it('stale writer cannot resurrect after more than 200 deletions', async () => {
		const victim = {
			...conversation('victim-x', 1000, 2, 'victim secret alpha'),
			mode: 'local' as const
		};
		expect(saveHistory('local', [victim], undefined, 0)).toBeNull();
		expect(saveHistoryChoice('local', 'save')).toBeNull();

		const stale = fastLocal();
		stale.configure('static');
		expect(stale.messages[0]?.text).toContain('victim secret alpha');

		const deleter = fastLocal();
		deleter.configure('static');
		for (let i = 0; i < 210; i += 1) {
			const gen = loadHistory('local').generation;
			const cycle = { ...conversation(`cycle-${i}`, 2000 + i), mode: 'local' as const };
			expect(saveHistory('local', [cycle], undefined, gen)).toBeNull();
			expect(await deleter.deleteSavedHistory()).toBe(true);
		}
		expect(loadHistory('local').generation).toBeGreaterThanOrEqual(210);
		expect(loadHistory('local').conversations).toEqual([]);

		await stale.send('stale resurrect attempt');
		expect(stale.storageConflict).toContain('deleted in another tab');
		expect(localStorage.getItem(LOCAL_KEY) ?? '').not.toContain('victim secret alpha');
		expect(loadHistory('local').conversations).toEqual([]);
		stale.dispose();
		deleter.dispose();
	});

	it('concurrent privacy change in another tab stops writes and never backfills', async () => {
		const tab1 = fastLocal();
		tab1.configure('static');
		await tab1.setHistoryChoice('save');
		await tab1.send('alpha original topic');

		const tab2 = fastLocal();
		tab2.configure('static');
		await tab2.setHistoryChoice('ephemeral');

		// tab1 has not synced: it still believes saving is on.
		expect(tab1.historyChoice).toBe('save');
		await tab1.send('beta concurrent private text');
		expect(tab1.historyChoice).toBe('ephemeral');
		expect(tab1.storageConflict).toContain('kept private in this tab');
		let raw = localStorage.getItem(LOCAL_KEY) ?? '';
		expect(raw).toContain('alpha original topic');
		expect(raw).not.toContain('beta concurrent private text');

		await tab1.setHistoryChoice('save');
		raw = localStorage.getItem(LOCAL_KEY) ?? '';
		expect(raw).not.toContain('beta concurrent private text');
		expect(loadHistory('local').conversations).toHaveLength(1);
		tab1.dispose();
		tab2.dispose();
	});

	it('fails closed to memory-only when coordination is unavailable', async () => {
		const seeded = { ...conversation('seeded-alpha', 1000), mode: 'local' as const };
		expect(saveHistory('local', [seeded], undefined, 3)).toBeNull();
		expect(saveHistoryChoice('local', 'save')).toBeNull();
		const before = localStorage.getItem(LOCAL_KEY);

		const chat = fastLocal({ locks: null });
		chat.configure('static');
		expect(chat.historyChoice).toBe('ephemeral');
		expect(chat.storageError).toContain('only in memory');
		expect(chat.diskSavedCount).toBe(1);
		expect(chat.messages).toEqual([]);

		await chat.send('nowhere to save this');
		expect(chat.messages).toHaveLength(2);
		expect(localStorage.getItem(LOCAL_KEY)).toBe(before);
		expect(await chat.setHistoryChoice('save')).toBe(false);
		expect(chat.historyChoice).toBe('ephemeral');
		expect(await chat.deleteSavedHistory()).toBe(false);
		expect(localStorage.getItem(LOCAL_KEY)).toBe(before);
		chat.dispose();
	});

	it('fails closed on a corrupt envelope and recovers only via explicit delete', async () => {
		localStorage.setItem(LOCAL_KEY, '{corrupt!!');
		expect(saveHistoryChoice('local', 'save')).toBeNull();
		const chat = fastLocal();
		chat.configure('static');
		expect(chat.storageError).toBeTruthy();

		await chat.send('after corrupt text');
		expect(chat.storageError).toContain('could not be verified');
		expect(localStorage.getItem(LOCAL_KEY)).toBe('{corrupt!!');

		expect(await chat.deleteSavedHistory()).toBe(true);
		const recovered = loadHistory('local');
		expect(recovered.error).toBeNull();
		expect(recovered.conversations).toEqual([]);
		expect(recovered.generation).toBeGreaterThanOrEqual(1);

		await chat.send('recovered topic');
		expect(localStorage.getItem(LOCAL_KEY)).toContain('recovered topic');
		chat.dispose();
	});

	it('advances generation on delete/clear/privacy changes, not on normal saves', async () => {
		const chat = fastLocal();
		chat.configure('static');
		await chat.setHistoryChoice('save');
		await chat.send('gen topic alpha');
		expect(loadHistory('local').generation).toBe(0);

		const id = chat.activeId ?? '';
		expect(await chat.renameConversation(id, 'Renamed gen')).toBe(true);
		expect(loadHistory('local').generation).toBe(0);

		expect(await chat.deleteConversation(id)).toBe(true);
		expect(loadHistory('local').generation).toBe(1);

		await chat.send('gen topic beta');
		expect(loadHistory('local').generation).toBe(1);

		await chat.setHistoryChoice('ephemeral');
		expect(loadHistory('local').generation).toBe(2);
		await chat.setHistoryChoice('save');
		expect(loadHistory('local').generation).toBe(3);

		expect(await chat.clearConversations()).toBe(true);
		expect(loadHistory('local').generation).toBe(4);
		expect(loadHistory('local').conversations).toEqual([]);
		chat.dispose();
	});

	it('migrates a legacy v1 envelope in place on the next write', async () => {
		const kept = { ...conversation('legacy-kept', 1000), mode: 'local' as const };
		const dead = { ...conversation('legacy-dead', 900), mode: 'local' as const };
		localStorage.setItem(
			LOCAL_KEY,
			JSON.stringify({
				version: 1,
				mode: 'local',
				conversations: [kept, dead],
				deletedIds: ['legacy-dead']
			})
		);
		expect(saveHistoryChoice('local', 'save')).toBeNull();

		const chat = fastLocal();
		chat.configure('static');
		expect(chat.conversations.map((c) => c.id)).toEqual(['legacy-kept']);
		await chat.send('post migration topic');
		const raw = JSON.parse(localStorage.getItem(LOCAL_KEY) ?? '{}') as {
			version: number;
			conversations: { id: string }[];
		};
		expect(raw.version).toBe(2);
		expect(raw.conversations.map((c) => c.id)).toContain('legacy-kept');
		expect(raw.conversations.map((c) => c.id)).not.toContain('legacy-dead');
		chat.dispose();
	});

	it('serializes a delayed stale writer behind a locked deletion (gated locks)', async () => {
		class GatedLocks implements ChatLockManager {
			calls = 0;
			#tail: Promise<unknown> = Promise.resolve();
			#gate: Promise<void>;
			#release: () => void = () => undefined;
			constructor() {
				this.#gate = new Promise<void>((resolve) => {
					this.#release = resolve;
				});
			}
			release(): void {
				this.#release();
			}
			request<T>(
				name: string,
				_options: { mode: 'exclusive' },
				callback: (lock: { name: string }) => Promise<T> | T
			): Promise<T> {
				this.calls += 1;
				const run = async (): Promise<T> => {
					await this.#gate;
					return callback({ name });
				};
				const result = this.#tail.then(run, run);
				this.#tail = result.then(
					() => undefined,
					() => undefined
				);
				return result;
			}
		}
		const locks = new GatedLocks();
		const seeded = { ...conversation('gated-alpha', 1000), mode: 'local' as const };
		expect(saveHistory('local', [seeded], undefined, 0)).toBeNull();
		expect(saveHistoryChoice('local', 'save')).toBeNull();

		const tab1 = fastLocal({ locks });
		tab1.configure('static');
		const tab2 = fastLocal({ locks });
		tab2.configure('static');
		const victimId = tab1.activeId ?? '';

		const deletion = tab2.deleteConversation(victimId);
		const staleSend = tab1.send('stale delayed writer text');
		await vi.waitFor(() => expect(locks.calls).toBeGreaterThanOrEqual(2));
		locks.release();
		expect(await deletion).toBe(true);
		await staleSend;

		expect(loadHistory('local').conversations).toEqual([]);
		expect(localStorage.getItem(LOCAL_KEY) ?? '').not.toContain('stale delayed writer');
		expect(tab1.storageConflict).toContain('deleted in another tab');
		tab1.dispose();
		tab2.dispose();
	});
});

describe('privacy revision quarantine and deletion failure propagation', () => {
	function makeLocal(extra: ConstructorParameters<typeof ChatController>[0] = {}): ChatController {
		return new ChatController({
			engine: 'local',
			localIntervalMs: 1,
			localWordsPerTick: 50,
			...extra
		});
	}

	function dispatchStorage(key: string): void {
		const event = new Event('storage');
		Object.assign(event, { key });
		window.dispatchEvent(event);
	}

	/** Locks whose execution can be held at a gate, then released. */
	class SelectiveLocks implements ChatLockManager {
		calls = 0;
		#tail: Promise<unknown> = Promise.resolve();
		#gate: Promise<void> | null = null;
		#release: (() => void) | null = null;
		hold(): void {
			this.#gate = new Promise<void>((resolve) => {
				this.#release = resolve;
			});
		}
		release(): void {
			const release = this.#release;
			this.#gate = null;
			this.#release = null;
			release?.();
		}
		request<T>(
			name: string,
			_options: { mode: 'exclusive' },
			callback: (lock: { name: string }) => Promise<T> | T
		): Promise<T> {
			this.calls += 1;
			const run = async (): Promise<T> => {
				if (this.#gate) await this.#gate;
				return callback({ name });
			};
			const result = this.#tail.then(run, run);
			this.#tail = result.then(
				() => undefined,
				() => undefined
			);
			return result;
		}
	}

	it('event-first privacy flip mid-stream quarantines and survives a roundtrip backfill attempt', async () => {
		const tab1 = makeLocal({ localIntervalMs: 30, localWordsPerTick: 1 });
		tab1.configure('static');
		await tab1.setHistoryChoice('save');
		await tab1.send('alpha original topic');
		const alphaId = tab1.activeId ?? '';

		const streaming = tab1.send('How does literal search work in this notebook?');
		await vi.waitFor(() => expect(tab1.busy).toBe(true));
		await vi.waitFor(() => expect(tab1.messages[1]?.text.length ?? 0).toBeGreaterThan(0));

		const tab2 = makeLocal();
		tab2.configure('static');
		await tab2.setHistoryChoice('ephemeral');
		dispatchStorage(chatHistoryChoiceStorageKey('local'));
		expect(tab1.historyChoice).toBe('ephemeral');
		expect(tab1.activeConversation?.origin).toBe('private');
		expect(tab1.storageConflict).toContain('kept private in this tab');

		await tab2.setHistoryChoice('save');
		dispatchStorage(chatHistoryChoiceStorageKey('local'));
		await streaming;

		let raw = localStorage.getItem(LOCAL_KEY) ?? '';
		expect(raw).toContain('alpha original topic');
		// The beta placeholder was persisted at send start, before the flip
		// (legitimate under save then); deltas streamed after the flip —
		// including the closing sentence — must never be backfilled.
		expect(raw).not.toContain('under Sources');
		expect(tab1.conversations.find((c) => c.id === alphaId)?.origin).toBe('private');

		await tab1.send('gamma after roundtrip');
		raw = localStorage.getItem(LOCAL_KEY) ?? '';
		expect(raw).not.toContain('gamma after roundtrip');

		expect(await tab1.promoteConversation(tab1.activeId ?? '')).toBe(true);
		raw = localStorage.getItem(LOCAL_KEY) ?? '';
		expect(raw).toContain('under Sources');
		expect(raw).toContain('gamma after roundtrip');
		tab1.dispose();
		tab2.dispose();
	});

	it('delayed writer cannot backfill across a private-to-save roundtrip (privacy revision)', async () => {
		const selective = new SelectiveLocks();
		const tab1 = makeLocal({ locks: selective, localIntervalMs: 20, localWordsPerTick: 1 });
		tab1.configure('static');
		await tab1.setHistoryChoice('save');
		await tab1.send('alpha original topic');

		selective.hold();
		const streaming = tab1.send('beta delayed roundtrip text');
		await vi.waitFor(() => expect(tab1.messages[1]?.text.length ?? 0).toBeGreaterThan(0));

		const tab2 = makeLocal();
		tab2.configure('static');
		await tab2.setHistoryChoice('ephemeral');
		await tab2.setHistoryChoice('save');
		selective.release();
		await streaming;

		const raw = localStorage.getItem(LOCAL_KEY) ?? '';
		expect(raw).toContain('alpha original topic');
		expect(raw).not.toContain('beta delayed roundtrip text');
		expect(tab1.activeConversation?.origin).toBe('private');
		expect(tab1.storageConflict).toContain('kept private in this tab');

		expect(await tab1.promoteConversation(tab1.activeId ?? '')).toBe(true);
		expect(localStorage.getItem(LOCAL_KEY) ?? '').toContain('beta delayed roundtrip text');
		tab1.dispose();
		tab2.dispose();
	});

	it('delete-all resolves the saved set inside the lock, catching a just-in-time writer', async () => {
		const tab1 = makeLocal();
		tab1.configure('static');
		await tab1.setHistoryChoice('save');
		await tab1.send('alpha before delete all');

		const selective = new SelectiveLocks();
		const tab2 = makeLocal({ locks: selective });
		tab2.configure('static');
		selective.hold();
		const deletion = tab2.deleteSavedHistory();
		await vi.waitFor(() => expect(selective.calls).toBeGreaterThanOrEqual(1));

		await tab1.send('writer just before delete all');
		expect(localStorage.getItem(LOCAL_KEY) ?? '').toContain('writer just before delete all');

		selective.release();
		expect(await deletion).toBe(true);
		expect(loadHistory('local').conversations).toEqual([]);
		const raw = localStorage.getItem(LOCAL_KEY) ?? '';
		expect(raw).not.toContain('writer just before delete all');
		expect(raw).not.toContain('alpha before delete all');
		tab1.dispose();
		tab2.dispose();
	});

	it('denied locks: single delete and clear fail, retain records, and say so', async () => {
		class FlakyLocks implements ChatLockManager {
			deny = false;
			#tail: Promise<unknown> = Promise.resolve();
			request<T>(
				name: string,
				_options: { mode: 'exclusive' },
				callback: (lock: { name: string }) => Promise<T> | T
			): Promise<T> {
				if (this.deny) return Promise.reject(new Error('denied'));
				const run = () => callback({ name });
				const result = this.#tail.then(run, run) as Promise<T>;
				this.#tail = result.then(
					() => undefined,
					() => undefined
				);
				return result;
			}
		}
		const flaky = new FlakyLocks();
		const chat = makeLocal({ locks: flaky });
		chat.configure('static');
		await chat.setHistoryChoice('save');
		await chat.send('keep me despite denial');
		const id = chat.activeId ?? '';

		flaky.deny = true;
		expect(await chat.deleteConversation(id)).toBe(false);
		expect(chat.conversations.some((c) => c.id === id)).toBe(true);
		expect(chat.storageConflict).toContain('did not occur');
		// No contradictory generic warning alongside the scoped copy.
		expect(chat.storageError).toBeNull();
		expect(localStorage.getItem(LOCAL_KEY) ?? '').toContain('keep me despite denial');

		chat.storageConflict = null;
		expect(await chat.clearConversations()).toBe(false);
		expect(chat.conversations.some((c) => c.messages.length > 0)).toBe(true);
		expect(chat.storageConflict).toContain('did not occur');
		expect(chat.storageError).toBeNull();
		expect(loadHistory('local').conversations).toHaveLength(1);
		chat.dispose();
	});

	it('failed storage writes: single delete and clear fail and retain records', async () => {
		const backing = new Map<string, string>();
		let fail = false;
		const storage = {
			getItem: (k: string) => backing.get(k) ?? null,
			setItem: (k: string, v: string) => {
				if (fail) throw new Error('quota');
				backing.set(k, v);
			},
			removeItem: (k: string) => void backing.delete(k)
		};
		const chat = makeLocal({ storage });
		chat.configure('static');
		await chat.setHistoryChoice('save');
		await chat.send('retain this record');
		const id = chat.activeId ?? '';

		fail = true;
		expect(await chat.deleteConversation(id)).toBe(false);
		expect(chat.conversations.some((c) => c.id === id)).toBe(true);
		expect(chat.storageConflict).toContain('did not occur');
		// No contradictory generic warning alongside the scoped copy.
		expect(chat.storageError).toBeNull();

		expect(await chat.clearConversations()).toBe(false);
		expect(chat.conversations.some((c) => c.id === id)).toBe(true);
		expect(chat.storageConflict).toContain('did not occur');

		fail = false;
		expect(await chat.deleteConversation(id)).toBe(true);
		expect(loadHistory('local', storage).conversations).toEqual([]);
		chat.dispose();
	});

	it('per-mode choice keys stay independent under concurrent flips and migrate legacy values', async () => {
		const serverChat = new ChatController({});
		serverChat.configure('server');
		const localChat = makeLocal();
		localChat.configure('static');
		await Promise.all([
			serverChat.setHistoryChoice('ephemeral'),
			localChat.setHistoryChoice('save')
		]);
		expect(loadHistoryChoice('server')).toBe('ephemeral');
		expect(loadHistoryChoice('local')).toBe('save');
		// Choices live in the authoritative per-mode envelopes; the
		// legacy choice keys are never written by transitions.
		const serverEnvelope = JSON.parse(localStorage.getItem(SERVER_KEY) ?? '{}') as {
			choice?: unknown;
		};
		const localEnvelope = JSON.parse(localStorage.getItem(LOCAL_KEY) ?? '{}') as {
			choice?: unknown;
		};
		expect(serverEnvelope.choice).toBe('ephemeral');
		expect(localEnvelope.choice).toBe('save');
		expect(localStorage.getItem(chatHistoryChoiceStorageKey('server'))).toBeNull();
		expect(localStorage.getItem(chatHistoryChoiceStorageKey('local'))).toBeNull();
		expect(localStorage.getItem(CHAT_HISTORY_CHOICE_KEY)).toBeNull();
		serverChat.dispose();
		localChat.dispose();

		localStorage.clear();
		localStorage.setItem(
			CHAT_HISTORY_CHOICE_KEY,
			JSON.stringify({ server: 'ephemeral', local: 'save' })
		);
		expect(loadHistoryChoice('server')).toBe('ephemeral');
		expect(loadHistoryChoice('local')).toBe('save');
		const migrated = new ChatController({});
		migrated.configure('server');
		expect(migrated.historyChoice).toBe('ephemeral');
		await migrated.setHistoryChoice('save');
		// Migration commits into the envelope atomically; legacy key untouched.
		expect(
			(JSON.parse(localStorage.getItem(SERVER_KEY) ?? '{}') as { choice?: unknown }).choice
		).toBe('save');
		expect(loadHistoryChoice('server')).toBe('save');
		migrated.dispose();
	});

	it('failed envelope writes never commit a privacy transition; delayed writer cannot backfill after recovery', async () => {
		const backing = new Map<string, string>();
		let failEnvelope = false;
		const storage = {
			getItem: (k: string) => backing.get(k) ?? null,
			setItem: (k: string, v: string) => {
				if (failEnvelope && k === LOCAL_KEY) throw new Error('quota');
				backing.set(k, v);
			},
			removeItem: (k: string) => void backing.delete(k)
		};
		const selective = new SelectiveLocks();
		const tab1 = makeLocal({
			storage,
			locks: selective,
			localIntervalMs: 20,
			localWordsPerTick: 1
		});
		tab1.configure('static');
		await tab1.setHistoryChoice('save');
		await tab1.send('alpha original topic');
		const rawBefore = backing.get(LOCAL_KEY) ?? '';
		expect(JSON.parse(rawBefore).choice).toBe('save');

		// Delayed writer: tab1's persists are held at the gate while it streams.
		selective.hold();
		const streaming = tab1.send('beta delayed writer text');
		await vi.waitFor(() => expect(tab1.messages[1]?.text.length ?? 0).toBeGreaterThan(0));

		const tab2 = makeLocal({ storage });
		tab2.configure('static');
		failEnvelope = true;
		// Both transition legs fail on the envelope write: nothing commits,
		// honestly reported, and no choice key claims otherwise.
		expect(await tab2.setHistoryChoice('ephemeral')).toBe(false);
		expect(tab2.storageError).toBeTruthy();
		expect(backing.get(LOCAL_KEY)).toBe(rawBefore);
		expect(backing.get(chatHistoryChoiceStorageKey('local')) ?? null).toBeNull();
		expect(await tab2.setHistoryChoice('save')).toBe(false);
		expect(tab2.historyChoice).toBe('ephemeral'); // fail-closed local, not committed
		expect(backing.get(LOCAL_KEY)).toBe(rawBefore);
		// Re-syncing against the still-uncommitted stored value must not
		// revert the locally applied fail-closed ephemeral choice.
		tab2.syncFromStorage();
		expect(tab2.historyChoice).toBe('ephemeral');
		await tab2.send('local only while storage fails');
		expect(backing.get(LOCAL_KEY)).toBe(rawBefore);

		// Writes recover: both legs now commit atomically (revision advances twice).
		failEnvelope = false;
		expect(await tab2.setHistoryChoice('ephemeral')).toBe(true);
		expect(await tab2.setHistoryChoice('save')).toBe(true);
		const recovered = loadHistory('local', storage);
		expect(recovered.choice).toBe('save');
		expect(recovered.privacyRevision).toBeGreaterThanOrEqual(2);

		selective.release();
		await streaming;
		const raw = backing.get(LOCAL_KEY) ?? '';
		expect(raw).toContain('alpha original topic');
		expect(raw).not.toContain('beta delayed writer text');
		expect(tab1.activeConversation?.origin).toBe('private');
		expect(tab1.storageConflict).toContain('kept private in this tab');

		expect(await tab1.promoteConversation(tab1.activeId ?? '')).toBe(true);
		expect(backing.get(LOCAL_KEY) ?? '').toContain('beta delayed writer text');
		tab1.dispose();
		tab2.dispose();
	});

	it('failed deletion in the conversations sheet closes it and focuses the alert', async () => {
		const backing = new Map<string, string>();
		let fail = false;
		const storage = {
			getItem: (k: string) => backing.get(k) ?? null,
			setItem: (k: string, v: string) => {
				if (fail && k === LOCAL_KEY) throw new Error('quota');
				backing.set(k, v);
			},
			removeItem: (k: string) => void backing.delete(k)
		};
		const chat = makeLocal({ storage });
		chat.configure('static');
		await chat.setHistoryChoice('save');
		await chat.send('sheet failure topic');
		render(ChatRoute, { props: { chat, mode: 'static' as const } });

		fail = true;
		await fireEvent.click(screen.getByRole('button', { name: 'Open conversations' }));
		const sheet = document.querySelector('[data-slot="sheet-content"]');
		expect(sheet).toBeTruthy();
		await fireEvent.click(
			within(sheet as HTMLElement).getByRole('button', {
				name: 'Delete conversation sheet failure topic'
			})
		);
		const dialog = await screen.findByRole('alertdialog');
		await fireEvent.click(within(dialog).getByRole('button', { name: 'Delete conversation' }));

		await vi.waitFor(() => expect(screen.getByText(/Deletion did not occur/)).toBeTruthy());
		await vi.waitFor(() =>
			expect(document.querySelector('[data-slot="sheet-content"]')).toBeNull()
		);
		await vi.waitFor(() =>
			expect(document.activeElement?.textContent).toContain('Deletion did not occur')
		);
		// No contradictory generic memory-only warning alongside the scoped copy.
		expect(screen.queryByText(/could not be saved in this browser/)).toBeNull();
		expect(chat.storageError).toBeNull();
		// The record was retained and is discoverable again in the sheet.
		expect(chat.conversations.some((c) => c.title === 'sheet failure topic')).toBe(true);
		await fireEvent.click(screen.getByRole('button', { name: 'Open conversations' }));
		const reopened = document.querySelector('[data-slot="sheet-content"]');
		expect(reopened).toBeTruthy();
		expect(
			within(reopened as HTMLElement).getByRole('button', {
				name: 'Open conversation: sheet failure topic'
			})
		).toBeTruthy();
		chat.dispose();
	});
});
