<!-- ChatPanel — project chat. Messages arrive by polling (see the editor page). -->
<script lang="ts">
	import { tick } from 'svelte';
	import Icon from './Icon.svelte';
	import Art from '$lib/components/Art.svelte';
	import type { ChatMessage } from '$lib/types';

	interface Props {
		messages: ChatMessage[];
		myUserId: string | null;
		loading: boolean;
		onSend: (body: string) => Promise<boolean>;
		onClose: () => void;
	}

	let { messages, myUserId, loading, onSend, onClose }: Props = $props();

	let draft = $state('');
	let sending = $state(false);
	let list = $state<HTMLDivElement | null>(null);
	let stick = true;

	// Keep the view pinned to the newest message unless the reader scrolled up.
	$effect(() => {
		void messages.length;
		if (stick) void tick().then(() => list && (list.scrollTop = list.scrollHeight));
	});

	function onScroll() {
		if (!list) return;
		stick = list.scrollHeight - list.scrollTop - list.clientHeight < 40;
	}

	/** Messages waiting to be sent, in order; typing continues meanwhile. */
	let queue: string[] = [];

	async function send() {
		const body = draft.trim();
		if (!body) return;
		draft = '';
		stick = true;
		queue.push(body);
		if (sending) return;
		sending = true;
		while (queue.length > 0) {
			const next = queue[0];
			if (!(await onSend(next))) {
				// Put unsent text back without clobbering what is being typed.
				draft = [...queue, draft].filter((x) => x.trim()).join('\n');
				queue = [];
				break;
			}
			queue.shift();
		}
		sending = false;
	}

	function who(m: ChatMessage): string {
		return m.user_name || m.user_email || 'Someone';
	}

	function time(iso: string): string {
		return new Date(iso).toLocaleTimeString(undefined, { hour: '2-digit', minute: '2-digit' });
	}

	function sameAuthorAsPrev(i: number): boolean {
		if (i === 0) return false;
		const a = messages[i - 1];
		const b = messages[i];
		return a.user_id === b.user_id && new Date(b.created_at).getTime() - new Date(a.created_at).getTime() < 5 * 60_000;
	}
</script>

<div class="panel">
	<div class="head">
		<span class="title">Chat</span>
		<button class="icon-btn" aria-label="Close chat" onclick={onClose}><Icon name="x" /></button>
	</div>
	<div class="list" bind:this={list} onscroll={onScroll} aria-live="polite">
		{#if loading && messages.length === 0}
			<p class="hint">Loading…</p>
		{:else if messages.length === 0}
			<div class="empty">
				<Art name="empty-chat" size={112} />
				<p>No messages yet. Say hello to your collaborators.</p>
			</div>
		{:else}
			{#each messages as m, i (m.id)}
				{@const mine = !!myUserId && m.user_id === myUserId}
				<div class="msg" class:mine class:cont={sameAuthorAsPrev(i)}>
					{#if !sameAuthorAsPrev(i)}
						<div class="meta"><span class="who">{mine ? 'You' : who(m)}</span><span class="time">{time(m.created_at)}</span></div>
					{/if}
					<div class="bubble">{m.body}</div>
				</div>
			{/each}
		{/if}
	</div>
	<form
		class="compose"
		onsubmit={(e) => {
			e.preventDefault();
			void send();
		}}
	>
		<textarea
			class="field"
			rows="2"
			bind:value={draft}
			placeholder="Send a message…"
			aria-label="Message"
			onkeydown={(e) => {
				if (e.key === 'Enter' && !e.shiftKey) {
					e.preventDefault();
					void send();
				}
			}}
		></textarea>
		<button class="btn primary" type="submit" disabled={!draft.trim()} aria-label="Send">Send</button>
	</form>
</div>

<style>
	.panel {
		display: flex;
		flex-direction: column;
		height: 100%;
		min-height: 0;
	}
	.head {
		display: flex;
		align-items: center;
		height: var(--toolbar-h);
		padding: 0 var(--space-2) 0 var(--space-3);
		border-bottom: 1px solid var(--c-border);
	}
	.title {
		flex: 1;
		font-family: var(--font-display);
		font-weight: 600;
		font-size: 15px;
	}
	.list {
		flex: 1;
		overflow-y: auto;
		padding: var(--space-3);
		display: flex;
		flex-direction: column;
	}
	.hint {
		font-size: 12.5px;
		color: var(--c-muted);
	}
	.empty {
		margin: auto;
		display: flex;
		flex-direction: column;
		align-items: center;
		gap: var(--space-2);
		text-align: center;
		color: var(--c-muted);
		font-size: 12.5px;
	}
	.empty p {
		margin: 0;
		max-width: 26ch;
	}
	.msg {
		display: flex;
		flex-direction: column;
		align-items: flex-start;
		margin-top: var(--space-3);
		max-width: 92%;
	}
	.msg.cont {
		margin-top: 3px;
	}
	.msg.mine {
		align-self: flex-end;
		align-items: flex-end;
	}
	.meta {
		display: flex;
		gap: var(--space-2);
		align-items: baseline;
		margin-bottom: 3px;
	}
	.who {
		font-size: 12px;
		font-weight: 600;
	}
	.time {
		font-size: 10.5px;
		color: var(--c-muted);
	}
	.bubble {
		padding: 6px 10px;
		border-radius: 12px 12px 12px 4px;
		background: var(--c-surface);
		border: 1px solid var(--c-border);
		font-size: 13px;
		white-space: pre-wrap;
		word-break: break-word;
	}
	.mine .bubble {
		border-radius: 12px 12px 4px 12px;
		background: var(--c-primary-soft);
		border-color: transparent;
	}
	.compose {
		display: flex;
		gap: var(--space-2);
		align-items: flex-end;
		padding: var(--space-2) var(--space-3) var(--space-3);
		border-top: 1px solid var(--c-border);
	}
	.compose .field {
		height: auto;
		padding: var(--space-2);
		resize: none;
		font-size: 13px;
		line-height: 1.4;
	}
	.compose .btn {
		height: 34px;
	}
</style>
