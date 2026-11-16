/**
 * IDE bridge client: this editor tab is the "IDE" of Claude Code (or any
 * MCP client) running on the user's computer. The tab keeps an event stream
 * open, reports its state (project, file, selection, open files, compile
 * errors) and handles commands: open a file, review an edit.
 */
import { ApiError, ideDecide, ideEvents, ideReport, ideStatus } from './api';

export interface IdeReview {
	id: string;
	path: string;
	old: string;
	new: string;
	summary: string;
}

export interface IdeHandlers {
	onOpenFile: (path: string, line?: number) => void;
	onReview: (r: IdeReview) => void;
	onReviewClosed: (id: string) => void;
	/** Claude Code changed project files. */
	onFilesChanged: (paths: string[]) => void;
	/** A compile started by Claude finished. */
	onBuildDone?: (buildId: string) => void;
}

const REVIEW_KEY = 'thotex_claude_review_edits';

function rememberedReview(): boolean {
	try {
		return localStorage.getItem(REVIEW_KEY) !== 'off';
	} catch {
		return true;
	}
}

export const ide = $state({
	/** Event stream open. */
	live: false,
	/** An MCP client (e.g. Claude Code) called recently. */
	connected: false,
	client: null as string | null,
	/** Show Claude's edits as a diff to accept or reject. */
	reviewEdits: rememberedReview()
});

export function setReviewEdits(on: boolean): void {
	ide.reviewEdits = on;
	try {
		localStorage.setItem(REVIEW_KEY, on ? 'on' : 'off');
	} catch {
		/* storage unavailable */
	}
}

const tab = typeof crypto !== 'undefined' && 'randomUUID' in crypto ? crypto.randomUUID() : `tab-${Math.random().toString(36).slice(2, 14)}`;

/**
 * Start the bridge for one editor page. `state` returns the current editor
 * state; call the returned `push` whenever it changes. Returns a stop function.
 */
export function startIde(state: () => Record<string, unknown> | null, handlers: IdeHandlers): { push: (focused?: boolean) => void; stop: () => void } {
	let stopped = false;
	let abort: AbortController | null = null;
	let timer: ReturnType<typeof setTimeout> | undefined;
	let pendingFocus = false;

	async function send() {
		const s = state();
		if (!s || !ide.live) return;
		const focused = pendingFocus;
		pendingFocus = false;
		try {
			await ideReport(tab, { ...s, review_edits: ide.reviewEdits }, focused);
		} catch (e) {
			// 404: the stream dropped; the reconnect sends the state again.
			if (!(e instanceof ApiError)) throw e;
		}
	}

	function push(focused = false) {
		pendingFocus ||= focused;
		clearTimeout(timer);
		timer = setTimeout(() => void send(), 250);
	}

	function handle(data: string) {
		let ev: Record<string, unknown>;
		try {
			ev = JSON.parse(data);
		} catch {
			return;
		}
		switch (ev.type) {
			case 'hello':
				ide.live = true;
				pendingFocus = !document.hidden;
				void send();
				break;
			case 'open_file':
				handlers.onOpenFile(String(ev.path), typeof ev.line === 'number' ? ev.line : undefined);
				break;
			case 'review':
				handlers.onReview(ev as unknown as IdeReview);
				break;
			case 'review_closed':
				handlers.onReviewClosed(String(ev.id));
				break;
			case 'files_changed':
				handlers.onFilesChanged(Array.isArray(ev.paths) ? ev.paths.map(String) : []);
				break;
			case 'build_done':
				handlers.onBuildDone?.(String(ev.build_id));
				break;
		}
	}

	async function loop() {
		let delay = 2000;
		while (!stopped) {
			abort = new AbortController();
			try {
				const res = await ideEvents(tab, abort.signal);
				if (res.status === 401) return;
				if (!res.ok || !res.body) throw new Error(`HTTP ${res.status}`);
				delay = 2000;
				const reader = res.body.pipeThrough(new TextDecoderStream()).getReader();
				let buf = '';
				for (;;) {
					const { value, done } = await reader.read();
					if (done) break;
					buf += value;
					let i: number;
					while ((i = buf.indexOf('\n\n')) >= 0) {
						const chunk = buf.slice(0, i);
						buf = buf.slice(i + 2);
						const data = chunk
							.split('\n')
							.filter((l) => l.startsWith('data:'))
							.map((l) => l.slice(5).trimStart())
							.join('\n');
						if (data) handle(data);
					}
				}
			} catch {
				/* network or abort: retry below */
			}
			ide.live = false;
			if (stopped) return;
			await new Promise((r) => setTimeout(r, delay));
			delay = Math.min(delay * 2, 30000);
		}
	}

	async function poll() {
		try {
			const s = await ideStatus();
			ide.connected = s.connected;
			ide.client = s.client;
		} catch {
			/* next poll */
		}
	}

	const onFocus = () => push(true);
	window.addEventListener('focus', onFocus);
	void loop();
	void poll();
	const statusTimer = setInterval(() => void poll(), 20000);

	return {
		push,
		stop() {
			stopped = true;
			abort?.abort();
			clearTimeout(timer);
			clearInterval(statusTimer);
			window.removeEventListener('focus', onFocus);
			ide.live = false;
		}
	};
}

export async function decide(id: string, accept: boolean, feedback?: string): Promise<void> {
	await ideDecide(id, accept, feedback);
}
