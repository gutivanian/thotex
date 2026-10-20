<!-- ReviewPanel — comment threads on the open file: add, reply, resolve, delete. -->
<script lang="ts" module>
	import type { Comment } from '$lib/types';

	export interface Thread {
		root: Comment;
		replies: Comment[];
		/** Whether the quoted text still exists in the file. */
		located: boolean;
	}
</script>

<script lang="ts">
	import Icon from './Icon.svelte';

	interface Props {
		threads: Thread[];
		activePath: string | null;
		canWrite: boolean;
		myUserId: string | null;
		isOwner: boolean;
		/** Pending new comment on the current selection. */
		draft: { quote: string } | null;
		activeThreadId: string | null;
		onCreate: (body: string) => Promise<boolean>;
		onCancelDraft: () => void;
		onStartDraft: () => void;
		onReply: (threadId: string, body: string) => Promise<boolean>;
		onResolve: (threadId: string, resolved: boolean) => void;
		onDelete: (commentId: string) => void;
		onFocusThread: (threadId: string) => void;
		onClose: () => void;
	}

	let {
		threads,
		activePath,
		canWrite,
		myUserId,
		isOwner,
		draft,
		activeThreadId,
		onCreate,
		onCancelDraft,
		onStartDraft,
		onReply,
		onResolve,
		onDelete,
		onFocusThread,
		onClose
	}: Props = $props();

	let filter = $state<'open' | 'resolved'>('open');
	let draftBody = $state('');
	let replies = $state<Record<string, string>>({});
	let busy = $state(false);

	const shown = $derived(threads.filter((t) => (filter === 'open' ? !t.root.resolved : t.root.resolved)));
	const openCount = $derived(threads.filter((t) => !t.root.resolved).length);
	const resolvedCount = $derived(threads.length - openCount);

	$effect(() => {
		if (draft) draftBody = '';
	});

	function who(c: Comment): string {
		return c.user_name || c.user_email || 'Someone';
	}

	function when(iso: string): string {
		const d = new Date(iso);
		const diff = (Date.now() - d.getTime()) / 1000;
		if (diff < 60) return 'just now';
		if (diff < 3600) return `${Math.floor(diff / 60)} min ago`;
		if (diff < 86400) return `${Math.floor(diff / 3600)} h ago`;
		return d.toLocaleDateString(undefined, { day: 'numeric', month: 'short' });
	}

	function canDelete(c: Comment): boolean {
		return isOwner || (!!myUserId && c.user_id === myUserId);
	}

	async function submitDraft() {
		if (!draftBody.trim() || busy) return;
		busy = true;
		if (await onCreate(draftBody.trim())) draftBody = '';
		busy = false;
	}

	async function submitReply(t: Thread) {
		const body = (replies[t.root.id] ?? '').trim();
		if (!body || busy) return;
		busy = true;
		if (await onReply(t.root.id, body)) replies[t.root.id] = '';
		busy = false;
	}

	function keySubmit(e: KeyboardEvent, fn: () => void) {
		if (e.key === 'Enter' && (e.ctrlKey || e.metaKey)) {
			e.preventDefault();
			fn();
		}
	}
</script>

<div class="panel">
	<div class="head">
		<span class="title">Review</span>
		<button class="icon-btn" aria-label="Close review" onclick={onClose}><Icon name="x" /></button>
	</div>
	<div class="controls">
		<div class="seg" role="radiogroup" aria-label="Comment filter">
			<button role="radio" aria-checked={filter === 'open'} class:active={filter === 'open'} onclick={() => (filter = 'open')}>Open <span class="n">{openCount}</span></button>
			<button role="radio" aria-checked={filter === 'resolved'} class:active={filter === 'resolved'} onclick={() => (filter = 'resolved')}>Resolved <span class="n">{resolvedCount}</span></button>
		</div>
		{#if canWrite && !draft}
			<button class="btn ghost add" onclick={onStartDraft} disabled={!activePath} title="Select text in the editor, then add a comment">
				<Icon name="plus" size={14} /> Comment
			</button>
		{/if}
	</div>

	<div class="list">
		{#if draft}
			<div class="thread new">
				<blockquote>{draft.quote}</blockquote>
				<textarea
					class="field area"
					bind:value={draftBody}
					placeholder="Add a comment…"
					aria-label="New comment"
					rows="3"
					onkeydown={(e) => keySubmit(e, () => void submitDraft())}
				></textarea>
				<div class="row">
					<button class="btn ghost" onclick={onCancelDraft}>Cancel</button>
					<button class="btn primary" disabled={!draftBody.trim() || busy} onclick={() => void submitDraft()}>Comment</button>
				</div>
			</div>
		{/if}

		{#if !activePath}
			<p class="hint">Open a file to review it.</p>
		{:else if shown.length === 0 && !draft}
			<div class="empty">
				<Icon name="quote" size={22} />
				<p>
					{#if filter === 'open'}
						No open comments on this file.{#if canWrite}{' '}Select some text and press <strong>Comment</strong>.{/if}
					{:else}
						No resolved comments.
					{/if}
				</p>
			</div>
		{:else}
			{#each shown as t (t.root.id)}
				<!-- Mouse convenience only; the quote is the keyboard control. -->
				<!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
				<div
					class="thread"
					class:active={t.root.id === activeThreadId}
					onclick={() => onFocusThread(t.root.id)}
				>
					<blockquote
						class:gone={!t.located}
						role="button"
						tabindex="0"
						aria-label={`Show “${t.root.quote.slice(0, 60)}” in the editor`}
						onkeydown={(e) => {
							if (e.key === 'Enter' || e.key === ' ') {
								e.preventDefault();
								onFocusThread(t.root.id);
							}
						}}
					>{t.root.quote}{#if !t.located}<span class="gone-tag">text changed</span>{/if}</blockquote>
					{#each [t.root, ...t.replies] as c (c.id)}
						<div class="comment">
							<div class="c-head">
								<span class="avatar" aria-hidden="true">{who(c).slice(0, 1).toUpperCase()}</span>
								<span class="c-who">{who(c)}</span>
								<span class="c-when">{when(c.created_at)}</span>
								{#if canDelete(c)}
									<button class="icon-btn tiny" title="Delete" aria-label="Delete comment" onclick={(e) => { e.stopPropagation(); onDelete(c.id); }}><Icon name="trash" size={12} /></button>
								{/if}
							</div>
							<p class="c-body">{c.body}</p>
						</div>
					{/each}
					{#if canWrite}
						<div class="t-actions" role="presentation" onclick={(e) => e.stopPropagation()} onkeydown={(e) => e.stopPropagation()}>
							{#if !t.root.resolved}
								<textarea
									class="field area small"
									rows="1"
									placeholder="Reply…"
									aria-label="Reply"
									bind:value={replies[t.root.id]}
									onkeydown={(e) => keySubmit(e, () => void submitReply(t))}
								></textarea>
								<div class="row">
									{#if (replies[t.root.id] ?? '').trim()}
										<button class="btn primary" disabled={busy} onclick={() => void submitReply(t)}>Reply</button>
									{/if}
									<button class="btn ghost" onclick={() => onResolve(t.root.id, true)}><Icon name="check" size={13} /> Resolve</button>
								</div>
							{:else}
								<div class="row">
									<button class="btn ghost" onclick={() => onResolve(t.root.id, false)}>Reopen</button>
								</div>
							{/if}
						</div>
					{/if}
				</div>
			{/each}
		{/if}
	</div>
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
	.controls {
		display: flex;
		flex-wrap: wrap;
		align-items: center;
		justify-content: space-between;
		gap: var(--space-2);
		padding: var(--space-2) var(--space-3);
		border-bottom: 1px solid var(--c-border);
	}
	.seg {
		display: inline-flex;
		padding: 2px;
		gap: 2px;
		border-radius: var(--radius-md);
		background: var(--c-surface);
		border: 1px solid var(--c-border);
	}
	.seg button {
		white-space: nowrap;
		height: 24px;
		padding: 0 var(--space-2);
		border: none;
		border-radius: var(--radius-sm);
		background: none;
		color: var(--c-muted);
		font-size: 12px;
		font-weight: 500;
	}
	.seg button.active {
		background: var(--c-panel);
		color: var(--c-fg);
		box-shadow: var(--shadow-sm);
	}
	.n {
		font-size: 11px;
		opacity: 0.75;
	}
	.add {
		height: 28px;
		font-size: 12px;
	}
	.list {
		flex: 1;
		overflow-y: auto;
		padding: var(--space-2);
		display: flex;
		flex-direction: column;
		gap: var(--space-2);
	}
	.hint {
		margin: var(--space-2);
		font-size: 12.5px;
		color: var(--c-muted);
	}
	.empty {
		display: flex;
		flex-direction: column;
		align-items: center;
		gap: var(--space-2);
		padding: var(--space-6) var(--space-3);
		text-align: center;
		color: var(--c-muted);
		font-size: 12.5px;
	}
	.empty p {
		margin: 0;
	}
	.thread {
		padding: var(--space-2) var(--space-3);
		border: 1px solid var(--c-border);
		border-left: 3px solid var(--c-accent);
		border-radius: var(--radius-md);
		background: var(--c-panel);
		cursor: pointer;
	}
	.thread.active {
		border-color: var(--c-accent);
		box-shadow: 0 0 0 2px var(--c-accent-soft);
	}
	.thread.new {
		cursor: default;
		border-left-color: var(--c-primary);
	}
	blockquote {
		margin: 0 0 var(--space-2);
		padding: 2px var(--space-2);
		border-left: 2px solid var(--c-border-strong);
		font-family: var(--font-mono);
		font-size: 11.5px;
		color: var(--c-muted);
		display: -webkit-box;
		-webkit-line-clamp: 3;
		line-clamp: 3;
		-webkit-box-orient: vertical;
		overflow: hidden;
	}
	blockquote.gone {
		text-decoration: line-through;
	}
	.gone-tag {
		margin-left: 6px;
		font-family: var(--font-sans);
		font-size: 10.5px;
		color: var(--c-warning);
		text-decoration: none;
		display: inline-block;
	}
	.comment + .comment {
		margin-top: var(--space-2);
		padding-top: var(--space-2);
		border-top: 1px dashed var(--c-border);
	}
	.c-head {
		display: flex;
		align-items: center;
		gap: 6px;
	}
	.avatar {
		display: grid;
		place-items: center;
		width: 20px;
		height: 20px;
		border-radius: 50%;
		background: var(--c-accent-soft);
		color: var(--c-accent-text);
		font-size: 10.5px;
		font-weight: 600;
	}
	.c-who {
		font-size: 12.5px;
		font-weight: 600;
	}
	.c-when {
		flex: 1;
		font-size: 11px;
		color: var(--c-muted);
	}
	.tiny {
		width: 22px;
		height: 22px;
	}
	.c-body {
		margin: 4px 0 0;
		font-size: 13px;
		white-space: pre-wrap;
		word-break: break-word;
	}
	.t-actions {
		margin-top: var(--space-2);
		cursor: default;
	}
	.area {
		height: auto;
		padding: var(--space-2);
		resize: vertical;
		font-size: 13px;
		line-height: 1.4;
	}
	.area.small {
		min-height: 32px;
	}
	.row {
		display: flex;
		justify-content: flex-end;
		gap: var(--space-1);
		margin-top: var(--space-1);
	}
	.row .btn {
		height: 28px;
		font-size: 12px;
	}
</style>
