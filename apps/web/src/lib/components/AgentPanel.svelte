<!--
	AgentPanel — Claude next to the editor (or as a tab on a phone), run by the
	user's own Claude Code on their computer through thotex-agent. Each
	message goes with what the editor shows (open file, selection); Claude
	reads, edits (as diffs to accept in the editor), compiles and opens files
	of this project.
-->
<script lang="ts">
	import { onMount, tick } from 'svelte';
	import Icon from './Icon.svelte';
	import { miniMarkdown } from '$lib/miniMarkdown';
	import { agentChat, agentClear, agentEvents, agentSend, agentServerUrl, agentStop, createGitToken, type AgentItem, type AgentRunner } from '$lib/api';

	interface Props {
		projectId: string;
		/** Open file and selection, sent with each message. */
		context: { path: string | null; selection: { text: string; start: { line: number; col: number }; end: { line: number; col: number } } | null };
		/** Save the editor's unsaved text so Claude reads what the user sees. */
		beforeSend: () => Promise<void>;
		onJump: (path: string, line: number) => void;
		/** Widen the selection to the paragraph around the cursor. */
		onSelectParagraph: () => void;
		onClose?: () => void;
		onSessionError: (e: unknown) => boolean;
	}

	let { projectId, context, beforeSend, onJump, onSelectParagraph, onClose, onSessionError }: Props = $props();

	const MODELS: { id: string | null; label: string }[] = [
		{ id: null, label: 'Default' },
		{ id: 'opus', label: 'Opus' },
		{ id: 'sonnet', label: 'Sonnet' },
		{ id: 'haiku', label: 'Haiku' }
	];
	const MODEL_KEY = 'thotex_agent_model';

	let loaded = $state(false);
	let items = $state<AgentItem[]>([]);
	/** The turn in progress (starts with the user's message). */
	let turn = $state<AgentItem[] | null>(null);
	let runner = $state<AgentRunner>({ connected: false, name: null });
	let model = $state<string | null>(storedModel());
	let input = $state('');
	let sending = $state(false);
	let error = $state<string | null>(null);
	let list = $state<HTMLDivElement | null>(null);
	let stick = true;

	let setup = $state(false);
	let setupOs = $state<'win' | 'unix'>(typeof navigator !== 'undefined' && /Win/.test(navigator.platform) ? 'win' : 'unix');
	let token = $state<string | null>(null);
	let tokenBusy = $state(false);
	let copied = $state(false);

	const running = $derived(turn !== null);

	function storedModel(): string | null {
		try {
			const m = localStorage.getItem(MODEL_KEY);
			if (m && MODELS.some((x) => x.id === m)) return m;
		} catch {
			/* storage unavailable */
		}
		return null;
	}

	function pickModel(v: string) {
		model = v || null;
		try {
			if (model) localStorage.setItem(MODEL_KEY, model);
			else localStorage.removeItem(MODEL_KEY);
		} catch {
			/* storage unavailable */
		}
	}

	function errText(e: unknown): string {
		return e instanceof Error ? e.message : String(e);
	}

	function scrollDown(force = false) {
		if (force) stick = true;
		if (stick) void tick().then(() => list && (list.scrollTop = list.scrollHeight));
	}

	function onScroll() {
		if (!list) return;
		stick = list.scrollHeight - list.scrollTop - list.clientHeight < 60;
	}

	/** Same as the server's `apply`. */
	function apply(t: AgentItem[], ev: Record<string, unknown>) {
		const kind = ev.type as string;
		if (kind === 'text' || kind === 'thinking') {
			const d = String(ev.text ?? '');
			if (!d) return;
			const last = t[t.length - 1];
			if (last && last.kind === kind) last.text = (last.text ?? '') + d;
			else t.push({ kind, text: d });
		} else if (kind === 'break') {
			if (t[t.length - 1]?.kind === 'text') t.push({ kind: 'sep' });
		} else if (kind === 'tool') {
			const name = String(ev.name ?? 'tool');
			t.push({ kind: 'tool', id: String(ev.id), name: name.replace(/^mcp__thotex__/, ''), input: (ev.input as Record<string, unknown>) ?? {} });
		} else if (kind === 'tool_result') {
			const tool = [...t].reverse().find((x) => x.kind === 'tool' && x.id === ev.id);
			if (tool) tool.result = { error: ev.error === true, text: String(ev.text ?? '') };
		}
	}

	function handle(ev: Record<string, unknown>) {
		switch (ev.type) {
			case 'hello':
				runner = ev.runner as AgentRunner;
				turn = ev.running ? ((ev.items as AgentItem[]) ?? []) : null;
				break;
			case 'runner':
				runner = ev.runner as AgentRunner;
				if (runner.connected) setup = false;
				break;
			case 'turn':
				turn = (ev.items as AgentItem[]) ?? [];
				break;
			case 'done':
				items.push(...((ev.items as AgentItem[]) ?? []));
				turn = null;
				break;
			default:
				if (turn) apply(turn, ev);
		}
		scrollDown();
	}

	/** Follow the project's runs; reconnects (a phone waking up picks up the turn). */
	async function follow(signal: AbortSignal) {
		let wait = 1000;
		while (!signal.aborted) {
			try {
				const res = await agentEvents(projectId, signal);
				if (res.status === 401) {
					onSessionError(Object.assign(new Error('session expired'), { status: 401 }));
					return;
				}
				if (!res.ok || !res.body) throw new Error(`HTTP ${res.status}`);
				wait = 1000;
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
						if (!data) continue;
						try {
							handle(JSON.parse(data));
						} catch {
							/* not JSON */
						}
					}
				}
			} catch {
				/* reconnect below */
			}
			if (signal.aborted) return;
			// What finished while we were away.
			await agentChat(projectId)
				.then((c) => {
					items = c.items;
					runner = c.runner;
				})
				.catch(() => {});
			await new Promise((r) => setTimeout(r, wait));
			wait = Math.min(wait * 2, 15000);
		}
	}

	onMount(() => {
		const ctl = new AbortController();
		void agentChat(projectId)
			.then((c) => {
				items = c.items;
				runner = c.runner;
				loaded = true;
				scrollDown(true);
			})
			.catch((e) => {
				loaded = true;
				if (!onSessionError(e)) error = errText(e);
			});
		void follow(ctl.signal);
		return () => ctl.abort();
	});

	async function send() {
		const text = input.trim();
		if (!text || sending || running || !runner.connected) return;
		sending = true;
		error = null;
		try {
			await beforeSend().catch(() => {});
			await agentSend(projectId, { text, model, context: $state.snapshot(context) as Record<string, unknown> });
			input = '';
			scrollDown(true);
		} catch (e) {
			if (!onSessionError(e)) error = errText(e);
		} finally {
			sending = false;
		}
	}

	async function stop() {
		try {
			await agentStop(projectId);
		} catch (e) {
			if (!onSessionError(e)) error = errText(e);
		}
	}

	async function newChat() {
		if (running) return;
		if (!confirm('Start a new chat? Claude forgets this conversation.')) return;
		try {
			await agentClear(projectId);
			items = [];
			error = null;
		} catch (e) {
			if (!onSessionError(e)) error = errText(e);
		}
	}

	async function makeToken() {
		tokenBusy = true;
		try {
			token = (await createGitToken(`Claude Code (${new Date().toISOString().slice(0, 10)})`)).token;
		} catch (e) {
			if (!onSessionError(e)) error = errText(e);
		} finally {
			tokenBusy = false;
		}
	}

	const command = $derived.by(() => {
		const base = agentServerUrl();
		const script = `${base}/api/v1/agent/thotex-agent.mjs`;
		const run = `node thotex-agent.mjs --url ${base} --token ${token ?? '<token>'}`;
		return setupOs === 'win' ? `irm ${script} -OutFile thotex-agent.mjs; ${run}` : `curl -fsSO ${script} && ${run}`;
	});

	async function copyCommand() {
		try {
			await navigator.clipboard.writeText(command);
			copied = true;
			setTimeout(() => (copied = false), 1500);
		} catch {
			/* clipboard blocked */
		}
	}

	function onKeydown(e: KeyboardEvent) {
		// On a phone Enter is a new line; the Send button sends.
		if (e.key === 'Enter' && !e.shiftKey && !e.isComposing && !matchMedia('(pointer: coarse)').matches) {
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

	function toolLabel(it: AgentItem): string {
		const input = it.input ?? {};
		const path = typeof input.path === 'string' ? input.path : '';
		if (it.name === 'open_file') return `open_file ${path}${input.line ? `:${input.line}` : ''}`;
		return path ? `${it.name} ${path}` : (it.name ?? 'tool');
	}

	function toolDetail(it: AgentItem): string {
		const input = it.input ?? {};
		if (it.name === 'edit_file') return `- ${String(input.find ?? '')}\n+ ${String(input.replace ?? '')}`;
		if (it.name === 'write_file') return String(input.content ?? '');
		return '';
	}

	const shown = $derived([...items, ...(turn ?? [])].filter((i) => i.kind !== 'sep'));
	const waiting = $derived.by(() => {
		if (!turn) return false;
		const last = turn[turn.length - 1];
		return !last || last.kind === 'user' || (last.kind === 'tool' && !!last.result);
	});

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
		<button class="runner" class:on={runner.connected} onclick={() => (setup = !setup)} title={runner.connected ? `Claude Code on ${runner.name}` : 'Connect Claude Code'} data-testid="agent-runner">
			<span class="dot" aria-hidden="true"></span>{runner.connected ? runner.name : 'Offline'}
		</button>
		<span class="grow"></span>
		<select class="model" aria-label="Model" value={model ?? ''} onchange={(e) => pickModel(e.currentTarget.value)} disabled={running}>
			{#each MODELS as m (m.label)}<option value={m.id ?? ''}>{m.label}</option>{/each}
		</select>
		<button class="icon-btn" title="New chat" aria-label="New chat" onclick={() => void newChat()} disabled={running || items.length === 0}><Icon name="plus" /></button>
		{#if onClose}<button class="icon-btn close" title="Close" aria-label="Close Claude" onclick={onClose}><Icon name="x" /></button>{/if}
	</header>

	{#if loaded && (setup || !runner.connected)}
		<div class="setup" data-testid="agent-setup">
			{#if runner.connected}
				<p><span class="dot on" aria-hidden="true"></span> Claude Code · <b>{runner.name}</b></p>
			{:else}
				<div class="seg" role="tablist" aria-label="Computer">
					<button role="tab" aria-selected={setupOs === 'win'} class:on={setupOs === 'win'} onclick={() => (setupOs = 'win')}>Windows</button>
					<button role="tab" aria-selected={setupOs === 'unix'} class:on={setupOs === 'unix'} onclick={() => (setupOs = 'unix')}>macOS / Linux</button>
				</div>
				{#if token}
					<div class="cmd"><code data-testid="agent-command">{command}</code><button class="icon-btn" title="Copy" aria-label="Copy command" onclick={() => void copyCommand()}><Icon name={copied ? 'check' : 'copy'} /></button></div>
				{:else}
					<button class="btn primary" onclick={() => void makeToken()} disabled={tokenBusy}>{tokenBusy ? '…' : 'Create token and command'}</button>
				{/if}
			{/if}
		</div>
	{/if}

	<!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
	<div class="list" bind:this={list} onscroll={onScroll} onclick={onClick} data-testid="agent-messages">
		{#if !loaded}
			<div class="empty"><span class="spin-sm" aria-hidden="true"></span></div>
		{:else if shown.length === 0}
			<div class="empty"><Icon name="sparkle" size={22} /></div>
		{/if}
		{#each shown as it, i (i)}
			{#if it.kind === 'user'}
				<div class="msg user">
					{#if it.ctx}<span class="ctx">{it.ctx}</span>{/if}
					<div class="bubble">{it.text}</div>
				</div>
			{:else if it.kind === 'text'}
				<div class="msg md">{@html miniMarkdown(it.text ?? '')}</div>
			{:else if it.kind === 'thinking'}
				<details class="thinking"><summary>Thinking</summary><div class="think-body">{it.text}</div></details>
			{:else if it.kind === 'tool'}
				{@const detail = toolDetail(it)}
				<details class="tool" class:err={it.result?.error} data-testid="agent-tool">
					<summary>
						{#if !it.result}<span class="spin-sm" aria-label="Running"></span>{:else if it.result.error}<Icon name="alert-circle" size={13} />{:else}<Icon name="check" size={13} />{/if}
						<code>{toolLabel(it)}</code>
					</summary>
					{#if detail}<pre class="tool-in">{detail}</pre>{/if}
					{#if it.result}<pre class="tool-out">{it.result.text}</pre>{/if}
				</details>
			{:else if it.kind === 'error'}
				<p class="err small">{it.text}</p>
			{/if}
		{/each}
		{#if waiting}<div class="typing" aria-label="Claude is working"><span></span><span></span><span></span></div>{/if}
		{#if error}<p class="err" role="alert" data-testid="agent-error">{error}</p>{/if}
	</div>

	<form
		class="compose"
		onsubmit={(e) => {
			e.preventDefault();
			void send();
		}}
	>
		<div class="ctx-row">
			{#if chip}<span class="ctx" title="Sent with your message" data-testid="agent-context">{chip}</span>{/if}
			<span class="grow"></span>
			<button type="button" class="chipbtn" title="Select the paragraph at the cursor" aria-label="Select paragraph" onclick={onSelectParagraph} disabled={!context.path}>¶</button>
		</div>
		<textarea class="field" rows="3" placeholder={runner.connected ? 'Ask Claude…' : ''} aria-label="Message to Claude" bind:value={input} onkeydown={onKeydown} disabled={!runner.connected}></textarea>
		<div class="actions">
			{#if running}
				<button type="button" class="btn" onclick={() => void stop()} data-testid="agent-stop"><Icon name="square" size={13} /> Stop</button>
			{:else}
				<button type="submit" class="btn primary" disabled={!input.trim() || !runner.connected || sending}><Icon name="arrow-right" size={14} /> Send</button>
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
	.runner {
		display: inline-flex;
		align-items: center;
		gap: 5px;
		max-width: 40%;
		padding: 2px 8px;
		border: 1px solid var(--c-border);
		border-radius: 999px;
		background: none;
		color: var(--c-muted);
		font: inherit;
		font-size: 11.5px;
		white-space: nowrap;
		overflow: hidden;
		text-overflow: ellipsis;
		cursor: pointer;
	}
	.dot {
		flex: none;
		width: 7px;
		height: 7px;
		border-radius: 50%;
		background: var(--c-muted);
		display: inline-block;
	}
	.runner.on .dot,
	.dot.on {
		background: var(--c-success);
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
	.setup {
		flex: none;
		display: grid;
		gap: 8px;
		padding: var(--space-3);
		border-bottom: 1px solid var(--c-border);
		font-size: 13px;
	}
	.setup p {
		margin: 0;
		display: flex;
		align-items: center;
		gap: 6px;
	}
	.seg {
		display: flex;
		gap: 4px;
	}
	.seg button {
		flex: 1;
		padding: 4px 6px;
		border: 1px solid var(--c-border);
		border-radius: var(--radius-sm, 6px);
		background: none;
		color: var(--c-muted);
		font: inherit;
		font-size: 12px;
		cursor: pointer;
	}
	.seg button.on {
		background: var(--c-primary-soft);
		color: var(--c-primary-text);
		border-color: transparent;
	}
	.cmd {
		display: flex;
		align-items: flex-start;
		gap: 4px;
		padding: 6px 4px 6px 8px;
		border-radius: 6px;
		background: var(--c-raised);
	}
	.cmd code {
		flex: 1;
		min-width: 0;
		font: 11.5px var(--font-mono);
		overflow-wrap: anywhere;
		user-select: all;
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
	.ctx-row {
		display: flex;
		align-items: center;
		gap: 6px;
		min-height: 22px;
	}
	.chipbtn {
		flex: none;
		min-width: 30px;
		height: 26px;
		border: 1px solid var(--c-border);
		border-radius: 6px;
		background: none;
		color: var(--c-fg);
		font-size: 14px;
		cursor: pointer;
	}
	.chipbtn:disabled {
		opacity: 0.4;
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
	@media (max-width: 900px) {
		.close {
			display: none;
		}
		.compose textarea {
			font-size: 16px;
		}
	}
	@media (prefers-reduced-motion: reduce) {
		.typing span,
		.spin-sm {
			animation: none;
		}
	}
</style>
