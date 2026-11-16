<!--
	AgentPanel — Claude next to the editor. Each message goes with what the
	editor shows (open file, selection); Claude reads, edits (as diffs to
	accept in the editor), compiles and opens files of this project. Runs on
	the user's own Anthropic API key.
-->
<script lang="ts">
	import { onMount, tick } from 'svelte';
	import Icon from './Icon.svelte';
	import { miniMarkdown } from '$lib/miniMarkdown';
	import {
		ApiError,
		agentChat,
		agentClear,
		agentSend,
		anthropicKeyStatus,
		deleteAnthropicKey,
		setAnthropicKey,
		type AgentMessage
	} from '$lib/api';

	interface Props {
		projectId: string;
		/** Open file and selection, sent with each message. */
		context: { path: string | null; selection: { text: string; start: { line: number; col: number }; end: { line: number; col: number } } | null };
		/** Save the editor's unsaved text so Claude reads what the user sees. */
		beforeSend: () => Promise<void>;
		onJump: (path: string, line: number) => void;
		onClose: () => void;
		onSessionError: (e: unknown) => boolean;
	}

	let { projectId, context, beforeSend, onJump, onClose, onSessionError }: Props = $props();

	const MODELS: { id: string; label: string }[] = [
		{ id: 'claude-opus-5-5', label: 'Opus 5.5' },
		{ id: 'claude-sonnet-5-5', label: 'Sonnet 5.5' },
		{ id: 'claude-haiku-5-5', label: 'Haiku 5.5' }
	];
	const MODEL_KEY = 'thotex_agent_model';

	type Block = Record<string, unknown>;

	let keyState = $state<'loading' | 'missing' | 'ready'>('loading');
	let keyHint = $state<string | null>(null);
	let showKey = $state(false);
	let keyInput = $state('');
	let keyBusy = $state(false);
	let keyError = $state<string | null>(null);

	let messages = $state<AgentMessage[]>([]);
	let model = $state(storedModel());
	let input = $state('');
	let busy = $state(false);
	let error = $state<string | null>(null);
	let notice = $state<string | null>(null);
	/** The reply being written. */
	let draft = $state<{ thinking: string; text: string; tools: { id: string; name: string }[] } | null>(null);
	let runningTools = $state<string[]>([]);
	let abort: AbortController | null = null;
	let list = $state<HTMLDivElement | null>(null);
	let stick = true;

	function storedModel(): string {
		try {
			const m = localStorage.getItem(MODEL_KEY);
			if (m && MODELS.some((x) => x.id === m)) return m;
		} catch {
			/* storage unavailable */
		}
		return MODELS[0].id;
	}

	function pickModel(m: string) {
		model = m;
		try {
			localStorage.setItem(MODEL_KEY, m);
		} catch {
			/* storage unavailable */
		}
	}

	function errText(e: unknown): string {
		return e instanceof Error ? e.message : String(e);
	}

	async function loadAll() {
		try {
			const k = await anthropicKeyStatus();
			keyState = k.configured ? 'ready' : 'missing';
			keyHint = k.hint;
			const chat = await agentChat(projectId);
			messages = chat.messages;
			if (chat.model && MODELS.some((x) => x.id === chat.model)) model = chat.model;
			scrollDown(true);
		} catch (e) {
			if (!onSessionError(e)) error = errText(e);
			if (keyState === 'loading') keyState = 'missing';
		}
	}

	onMount(() => {
		void loadAll();
		return () => abort?.abort();
	});

	async function saveKey() {
		const k = keyInput.trim();
		if (!k || keyBusy) return;
		keyBusy = true;
		keyError = null;
		try {
			const r = await setAnthropicKey(k);
			keyHint = r.hint;
			keyState = 'ready';
			keyInput = '';
			showKey = false;
		} catch (e) {
			if (!onSessionError(e)) keyError = errText(e);
		} finally {
			keyBusy = false;
		}
	}

	async function removeKey() {
		if (!confirm('Remove your Anthropic API key from ThoTeX?')) return;
		try {
			await deleteAnthropicKey();
			keyState = 'missing';
			keyHint = null;
			showKey = false;
		} catch (e) {
			if (!onSessionError(e)) keyError = errText(e);
		}
	}

	async function newChat() {
		if (busy) return;
		try {
			await agentClear(projectId);
			messages = [];
			error = null;
		} catch (e) {
			if (!onSessionError(e)) error = errText(e);
		}
	}

	function scrollDown(force = false) {
		if (force) stick = true;
		if (stick) void tick().then(() => list && (list.scrollTop = list.scrollHeight));
	}

	function onScroll() {
		if (!list) return;
		stick = list.scrollHeight - list.scrollTop - list.clientHeight < 60;
	}

	function handle(ev: Record<string, unknown>) {
		switch (ev.type) {
			case 'append':
				messages.push(...((ev.messages as AgentMessage[]) ?? []));
				draft = { thinking: '', text: '', tools: [] };
				notice = null;
				break;
			case 'text':
				if (draft) draft.text += String(ev.text ?? '');
				notice = null;
				break;
			case 'thinking':
				if (draft) draft.thinking += String(ev.text ?? '');
				break;
			case 'tool_call':
				draft?.tools.push({ id: String(ev.id), name: String(ev.name) });
				break;
			case 'tool_start':
				runningTools.push(String(ev.id));
				break;
			case 'tool_result':
				runningTools = runningTools.filter((t) => t !== ev.id);
				break;
			case 'retry':
				notice = `Retrying in ${ev.seconds} s`;
				break;
			case 'error':
				error = String(ev.message ?? 'error');
				break;
		}
		scrollDown();
	}

	async function send() {
		const text = input.trim();
		if (!text || busy || keyState !== 'ready') return;
		busy = true;
		error = null;
		notice = null;
		input = '';
		draft = { thinking: '', text: '', tools: [] };
		scrollDown(true);
		const ctl = new AbortController();
		abort = ctl;
		try {
			await beforeSend().catch(() => {});
			const res = await agentSend(projectId, { text, model, context: $state.snapshot(context) as Record<string, unknown> }, ctl.signal);
			if (!res.ok) {
				const j = (await res.json().catch(() => ({}))) as { message?: string; code?: string };
				const e = new ApiError(res.status, j.message ?? `HTTP ${res.status}`, j.code);
				if (onSessionError(e)) return;
				if (j.code === 'NO_API_KEY') keyState = 'missing';
				input = text;
				error = e.message;
				return;
			}
			const reader = res.body!.pipeThrough(new TextDecoderStream()).getReader();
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
					if (!data) continue;
					try {
						handle(JSON.parse(data));
					} catch {
						/* not JSON */
					}
				}
			}
		} catch (e) {
			if (!ctl.signal.aborted) error = errText(e);
		} finally {
			busy = false;
			abort = null;
			draft = null;
			runningTools = [];
			notice = null;
		}
		if (ctl.signal.aborted) {
			// The server keeps what was finished; show exactly that.
			setTimeout(() => void agentChat(projectId).then((c) => (messages = c.messages)).catch(() => {}), 400);
		}
	}

	function stop() {
		abort?.abort();
	}

	function onKeydown(e: KeyboardEvent) {
		if (e.key === 'Enter' && !e.shiftKey && !e.isComposing) {
			e.preventDefault();
			void send();
		}
	}

	function onClick(e: MouseEvent) {
		const a = (e.target as HTMLElement).closest('a.ref') as HTMLAnchorElement | null;
		if (!a) return;
		e.preventDefault();
		onJump(a.dataset.path ?? '', Number(a.dataset.line) || 1);
	}

	// ---- view of the history ----

	function blocks(m: AgentMessage): Block[] {
		return typeof m.content === 'string' ? [{ type: 'text', text: m.content }] : m.content;
	}

	/** tool_use id → result. */
	const results = $derived.by(() => {
		const map = new Map<string, { error: boolean; text: string }>();
		for (const m of messages) {
			if (m.role !== 'user') continue;
			for (const b of blocks(m)) {
				if (b.type !== 'tool_result') continue;
				const c = b.content;
				const text = typeof c === 'string' ? c : Array.isArray(c) ? c.map((x) => (x as Block).text ?? '').join('\n') : '';
				map.set(String(b.tool_use_id), { error: b.is_error === true, text });
			}
		}
		return map;
	});

	type Item =
		| { kind: 'user'; text: string; ctx: string | null }
		| { kind: 'text'; text: string }
		| { kind: 'thinking'; text: string }
		| { kind: 'tool'; id: string; name: string; input: Block };

	function contextChip(t: string): string | null {
		const file = /^Open file: (.+)$/m.exec(t)?.[1];
		if (!file || file === 'none') return null;
		const sel = /^Selection: lines (\d+)-(\d+)$/m.exec(t);
		return sel ? `${file}:${sel[1]}${sel[2] !== sel[1] ? `–${sel[2]}` : ''}` : file;
	}

	const items = $derived.by(() => {
		const out: Item[] = [];
		for (const m of messages) {
			const bs = blocks(m);
			if (m.role === 'user') {
				const texts = bs.filter((b) => b.type === 'text').map((b) => String(b.text ?? ''));
				if (!texts.length) continue;
				const ctx = texts.find((t) => t.startsWith('<editor_context>'));
				const said = texts.filter((t) => !t.startsWith('<editor_context>')).join('\n');
				out.push({ kind: 'user', text: said, ctx: ctx ? contextChip(ctx) : null });
				continue;
			}
			for (const b of bs) {
				if (b.type === 'text' && b.text) out.push({ kind: 'text', text: String(b.text) });
				else if (b.type === 'thinking' && b.thinking) out.push({ kind: 'thinking', text: String(b.thinking) });
				else if (b.type === 'tool_use') out.push({ kind: 'tool', id: String(b.id), name: String(b.name), input: (b.input as Block) ?? {} });
			}
		}
		return out;
	});

	function toolLabel(name: string, input: Block): string {
		const path = typeof input.path === 'string' ? input.path : '';
		if (name === 'open_file') return `open_file ${path}${input.line ? `:${input.line}` : ''}`;
		if (name === 'compile') return 'compile';
		return path ? `${name} ${path}` : name;
	}

	function toolDetail(name: string, input: Block): string {
		if (name === 'edit_file') return `- ${String(input.find ?? '')}\n+ ${String(input.replace ?? '')}`;
		if (name === 'write_file') return String(input.content ?? '');
		return '';
	}

	const chip = $derived.by(() => {
		if (!context.path) return null;
		const s = context.selection;
		if (s && s.text) return `${context.path}:${s.start.line}${s.end.line !== s.start.line ? `–${s.end.line}` : ''}`;
		return context.path;
	});
</script>

<section class="agent" aria-label="Claude">
	<header class="head">
		<Icon name="sparkle" size={15} />
		<span class="title">Claude</span>
		<select class="model" aria-label="Model" value={model} onchange={(e) => pickModel(e.currentTarget.value)} disabled={busy}>
			{#each MODELS as m (m.id)}<option value={m.id}>{m.label}</option>{/each}
		</select>
		<span class="grow"></span>
		<button class="icon-btn" title="New chat" aria-label="New chat" onclick={() => void newChat()} disabled={busy || messages.length === 0}><Icon name="plus" /></button>
		<button class="icon-btn" class:active={showKey} title="API key" aria-label="API key" aria-pressed={showKey} onclick={() => (showKey = !showKey)}><Icon name="settings" /></button>
		<button class="icon-btn" title="Close" aria-label="Close Claude" onclick={onClose}><Icon name="x" /></button>
	</header>

	{#if keyState === 'missing' || showKey}
		<form
			class="key"
			onsubmit={(e) => {
				e.preventDefault();
				void saveKey();
			}}
		>
			<label for="anthropic-key">Anthropic API key</label>
			{#if keyHint}<div class="hint" data-testid="agent-key-hint"><code>{keyHint}</code> <button type="button" class="link danger" onclick={() => void removeKey()}>Remove</button></div>{/if}
			<div class="row">
				<input id="anthropic-key" class="field" type="password" autocomplete="off" placeholder="sk-ant-…" bind:value={keyInput} />
				<button class="btn primary" type="submit" disabled={keyBusy || !keyInput.trim()}>{keyBusy ? '…' : 'Save'}</button>
			</div>
			<a class="link" href="https://platform.claude.com/settings/keys" target="_blank" rel="noopener noreferrer">platform.claude.com <Icon name="external" size={12} /></a>
			{#if keyError}<p class="err" role="alert">{keyError}</p>{/if}
		</form>
	{/if}

	<!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
	<div class="list" bind:this={list} onscroll={onScroll} onclick={onClick} data-testid="agent-messages">
		{#if keyState === 'loading'}
			<div class="empty"><span class="spin-sm" aria-hidden="true"></span></div>
		{:else if items.length === 0 && !draft}
			<div class="empty"><Icon name="sparkle" size={22} /></div>
		{/if}
		{#each items as it, i (i)}
			{#if it.kind === 'user'}
				<div class="msg user">
					{#if it.ctx}<span class="ctx">{it.ctx}</span>{/if}
					<div class="bubble">{it.text}</div>
				</div>
			{:else if it.kind === 'text'}
				<div class="msg md">{@html miniMarkdown(it.text)}</div>
			{:else if it.kind === 'thinking'}
				<details class="thinking"><summary>Thinking</summary><div class="think-body">{it.text}</div></details>
			{:else}
				{@const r = results.get(it.id)}
				{@const detail = toolDetail(it.name, it.input)}
				<details class="tool" class:err={r?.error} data-testid="agent-tool">
					<summary>
						{#if !r}<span class="spin-sm" aria-label="Running"></span>{:else if r.error}<Icon name="alert-circle" size={13} />{:else}<Icon name="check" size={13} />{/if}
						<code>{toolLabel(it.name, it.input)}</code>
					</summary>
					{#if detail}<pre class="tool-in">{detail}</pre>{/if}
					{#if r}<pre class="tool-out">{r.text.length > 4000 ? `${r.text.slice(0, 4000)}…` : r.text}</pre>{/if}
				</details>
			{/if}
		{/each}
		{#if draft}
			{#if draft.thinking}<details class="thinking live"><summary>Thinking</summary><div class="think-body">{draft.thinking}</div></details>{/if}
			{#if draft.text}<div class="msg md">{@html miniMarkdown(draft.text)}</div>{/if}
			{#each draft.tools as t (t.id)}
				<div class="tool pending"><span class="spin-sm" aria-hidden="true"></span><code>{t.name}</code></div>
			{/each}
			{#if !draft.text && !draft.tools.length}<div class="typing" aria-label="Claude is working"><span></span><span></span><span></span></div>{/if}
		{/if}
		{#if notice}<p class="notice">{notice}</p>{/if}
		{#if error}<p class="err" role="alert" data-testid="agent-error">{error}</p>{/if}
	</div>

	<form
		class="compose"
		onsubmit={(e) => {
			e.preventDefault();
			void send();
		}}
	>
		{#if chip}<span class="ctx" title="Sent with your message" data-testid="agent-context">{chip}</span>{/if}
		<textarea
			class="field"
			rows="3"
			placeholder={keyState === 'ready' ? 'Ask Claude…' : ''}
			aria-label="Message to Claude"
			bind:value={input}
			onkeydown={onKeydown}
			disabled={keyState !== 'ready'}
		></textarea>
		<div class="actions">
			{#if busy}
				<button type="button" class="btn" onclick={stop} data-testid="agent-stop"><Icon name="square" size={13} /> Stop</button>
			{:else}
				<button type="submit" class="btn primary" disabled={!input.trim() || keyState !== 'ready'}><Icon name="arrow-right" size={14} /> Send</button>
			{/if}
		</div>
	</form>
</section>

<style>
	.agent {
		height: 100%;
		min-height: 0;
		display: flex;
		flex-direction: column;
		background: var(--c-surface);
	}
	.head {
		flex: none;
		display: flex;
		align-items: center;
		gap: 6px;
		height: var(--toolbar-h, 40px);
		padding: 0 var(--space-2);
		border-bottom: 1px solid var(--c-border);
	}
	.title {
		font-weight: 600;
	}
	.model {
		font: inherit;
		font-size: 12px;
		padding: 2px 4px;
		border: 1px solid var(--c-border);
		border-radius: var(--radius-sm, 6px);
		background: var(--c-bg);
		color: var(--c-fg);
	}
	.grow {
		flex: 1;
	}
	.icon-btn.active {
		color: var(--c-primary-text);
	}
	.key {
		flex: none;
		display: grid;
		gap: 6px;
		padding: var(--space-3);
		border-bottom: 1px solid var(--c-border);
		font-size: 13px;
	}
	.key label {
		font-weight: 600;
	}
	.key .row {
		display: flex;
		gap: 6px;
	}
	.key .row .field {
		flex: 1;
		min-width: 0;
	}
	.hint {
		display: flex;
		align-items: center;
		gap: 8px;
	}
	.link {
		display: inline-flex;
		align-items: center;
		gap: 4px;
		color: var(--c-primary-text);
		font-size: 12px;
		background: none;
		border: 0;
		padding: 0;
		cursor: pointer;
		justify-self: start;
	}
	.link.danger {
		color: var(--c-error);
	}
	.list {
		flex: 1;
		min-height: 0;
		overflow-y: auto;
		padding: var(--space-3);
		display: flex;
		flex-direction: column;
		gap: 10px;
		font-size: 13.5px;
		line-height: 1.55;
	}
	.empty {
		margin: auto;
		color: var(--c-muted);
	}
	.msg.user {
		align-self: flex-end;
		max-width: 92%;
		display: flex;
		flex-direction: column;
		align-items: flex-end;
		gap: 3px;
	}
	.bubble {
		padding: 6px 10px;
		border-radius: 10px;
		background: var(--c-primary-soft);
		white-space: pre-wrap;
		overflow-wrap: anywhere;
	}
	.ctx {
		font: 11px var(--font-mono);
		color: var(--c-muted);
		overflow-wrap: anywhere;
	}
	.md {
		overflow-wrap: anywhere;
	}
	.md :global(p),
	.md :global(ul),
	.md :global(ol) {
		margin: 0 0 6px;
	}
	.md :global(ul),
	.md :global(ol) {
		padding-left: 20px;
	}
	.md :global(h4) {
		margin: 8px 0 4px;
		font-size: 13.5px;
	}
	.md :global(code) {
		font: 12px var(--font-mono);
		padding: 0 3px;
		border-radius: 4px;
		background: var(--c-raised);
	}
	.md :global(pre) {
		margin: 0 0 6px;
		padding: 8px;
		border-radius: 6px;
		background: var(--c-raised);
		overflow-x: auto;
	}
	.md :global(pre code) {
		padding: 0;
		background: none;
		white-space: pre;
	}
	.md :global(a.ref) {
		color: var(--c-primary-text);
		text-decoration: underline dotted;
	}
	.thinking summary,
	.tool summary {
		cursor: pointer;
		list-style: none;
		display: flex;
		align-items: center;
		gap: 6px;
		color: var(--c-muted);
		font-size: 12px;
	}
	.thinking summary::-webkit-details-marker,
	.tool summary::-webkit-details-marker {
		display: none;
	}
	.think-body {
		margin-top: 4px;
		padding-left: 10px;
		border-left: 2px solid var(--c-border);
		color: var(--c-muted);
		font-size: 12.5px;
		white-space: pre-wrap;
	}
	.tool {
		border: 1px solid var(--c-border);
		border-radius: 6px;
		padding: 4px 8px;
		background: var(--c-bg);
	}
	.tool.pending {
		display: flex;
		align-items: center;
		gap: 6px;
		color: var(--c-muted);
		font-size: 12px;
	}
	.tool code {
		font: 12px var(--font-mono);
		color: var(--c-fg);
		overflow-wrap: anywhere;
	}
	.tool.err summary {
		color: var(--c-error);
	}
	.tool pre {
		margin: 6px 0 2px;
		max-height: 220px;
		overflow: auto;
		font: 11.5px var(--font-mono);
		white-space: pre-wrap;
		overflow-wrap: anywhere;
	}
	.tool-in {
		color: var(--c-fg);
	}
	.tool-out {
		color: var(--c-muted);
	}
	.typing {
		display: flex;
		gap: 4px;
		padding: 4px 0;
	}
	.typing span {
		width: 6px;
		height: 6px;
		border-radius: 50%;
		background: var(--c-muted);
		animation: blink 1.2s infinite ease-in-out;
	}
	.typing span:nth-child(2) {
		animation-delay: 0.2s;
	}
	.typing span:nth-child(3) {
		animation-delay: 0.4s;
	}
	@keyframes blink {
		0%,
		80%,
		100% {
			opacity: 0.25;
		}
		40% {
			opacity: 1;
		}
	}
	.notice {
		margin: 0;
		color: var(--c-muted);
		font-size: 12px;
	}
	.err {
		margin: 0;
		color: var(--c-error);
		font-size: 12.5px;
	}
	.compose {
		flex: none;
		display: grid;
		gap: 6px;
		padding: var(--space-2) var(--space-3) var(--space-3);
		border-top: 1px solid var(--c-border);
	}
	.compose textarea {
		width: 100%;
		resize: vertical;
		min-height: 64px;
		max-height: 40vh;
		font: inherit;
		font-size: 13.5px;
	}
	.actions {
		display: flex;
		justify-content: flex-end;
	}
	.spin-sm {
		width: 12px;
		height: 12px;
		border: 2px solid var(--c-border);
		border-top-color: var(--c-primary-solid);
		border-radius: 50%;
		animation: spin 0.8s linear infinite;
		display: inline-block;
	}
	@keyframes spin {
		to {
			transform: rotate(360deg);
		}
	}
	@media (prefers-reduced-motion: reduce) {
		.typing span,
		.spin-sm {
			animation: none;
		}
	}
</style>
