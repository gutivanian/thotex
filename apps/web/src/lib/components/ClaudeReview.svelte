<!--
	ClaudeReview — an edit proposed by Claude Code (through the IDE bridge),
	shown as a diff to accept or reject. Closing the dialog rejects it.
-->
<script lang="ts">
	import Modal from './Modal.svelte';
	import { diffLines, diffStats, type DiffLine } from '$lib/diff';
	import type { IdeReview } from '$lib/ide.svelte';

	interface Props {
		review: IdeReview | null;
		/** More edits waiting after this one. */
		queued: number;
		onDecide: (accept: boolean, feedback: string) => void;
	}

	let { review, queued, onDecide }: Props = $props();

	let feedback = $state('');
	let busy = $state(false);

	$effect(() => {
		void review?.id;
		feedback = '';
		busy = false;
	});

	const lines = $derived<DiffLine[]>(review ? diffLines(review.old, review.new) : []);
	const stats = $derived(diffStats(lines));

	type Row = DiffLine | { kind: 'fold'; count: number };
	const rows = $derived.by<Row[]>(() => {
		const keep = new Uint8Array(lines.length);
		lines.forEach((l, i) => {
			if (l.kind !== 'equal') for (let j = Math.max(0, i - 3); j <= Math.min(lines.length - 1, i + 3); j++) keep[j] = 1;
		});
		const out: Row[] = [];
		let run = 0;
		lines.forEach((l, i) => {
			if (keep[i]) {
				if (run) out.push({ kind: 'fold', count: run });
				run = 0;
				out.push(l);
			} else run++;
		});
		if (run) out.push({ kind: 'fold', count: run });
		return out;
	});

	function decide(accept: boolean) {
		if (busy) return;
		busy = true;
		onDecide(accept, feedback.trim());
	}
</script>

<Modal open={review !== null} title="Claude Code" onClose={() => decide(false)} width="860px">
	{#if review}
		<div class="head">
			<code class="path">{review.path}</code>
			<span class="pill">{review.summary}</span>
			<span class="stats"><span class="add">+{stats.added}</span> <span class="del">−{stats.removed}</span></span>
			{#if queued > 0}<span class="pill muted">+{queued}</span>{/if}
		</div>
		<div class="body">
			<table class="diff" aria-label={`Proposed change to ${review.path}`}>
				<tbody>
					{#each rows as r, i (i)}
						{#if r.kind === 'fold'}
							<tr class="fold"><td colspan="3">⋯ {r.count}</td></tr>
						{:else}
							<tr class={r.kind}>
								<td class="no">{r.oldNo ?? ''}</td>
								<td class="no">{r.newNo ?? ''}</td>
								<td class="code"><span class="sign">{r.kind === 'add' ? '+' : r.kind === 'del' ? '−' : ' '}</span>{r.text}</td>
							</tr>
						{/if}
					{/each}
				</tbody>
			</table>
		</div>
		<div class="foot">
			<label class="sr-only" for="claude-feedback">Feedback for Claude</label>
			<input id="claude-feedback" class="field" placeholder="Feedback (optional)" maxlength="2000" bind:value={feedback} onkeydown={(e) => e.key === 'Enter' && decide(false)} />
			<button class="btn" disabled={busy} onclick={() => decide(false)}>Reject</button>
			<button class="btn primary" disabled={busy} onclick={() => decide(true)}>Accept</button>
		</div>
	{/if}
</Modal>

<style>
	.head {
		display: flex;
		align-items: center;
		gap: var(--space-2);
		flex-wrap: wrap;
		margin-bottom: var(--space-2);
	}
	.path {
		font: 13px var(--font-mono);
		overflow-wrap: anywhere;
	}
	.pill {
		padding: 1px 8px;
		border-radius: var(--radius-full);
		background: var(--c-raised);
		font-size: 12px;
	}
	.pill.muted {
		color: var(--c-muted);
	}
	.stats {
		margin-left: auto;
		font: 12px var(--font-mono);
	}
	.stats .add {
		color: var(--c-success);
	}
	.stats .del {
		color: var(--c-error);
	}
	.body {
		max-height: min(60vh, 560px);
		overflow: auto;
		border: 1px solid var(--c-border);
		border-radius: var(--radius-md);
	}
	.diff {
		width: 100%;
		border-collapse: collapse;
		font-family: var(--font-mono);
		font-size: 12.5px;
		line-height: 1.55;
	}
	.diff td {
		padding: 0 var(--space-2);
		vertical-align: top;
	}
	.no {
		width: 1%;
		min-width: 38px;
		text-align: right;
		color: var(--c-muted);
		user-select: none;
		border-right: 1px solid var(--c-border);
	}
	.code {
		white-space: pre-wrap;
		word-break: break-word;
	}
	.sign {
		display: inline-block;
		width: 1.2em;
		color: var(--c-muted);
		user-select: none;
	}
	tr.add {
		background: var(--c-success-soft);
	}
	tr.add .sign {
		color: var(--c-success);
	}
	tr.del {
		background: var(--c-error-soft);
	}
	tr.del .sign {
		color: var(--c-error);
	}
	tr.fold td {
		padding: 2px var(--space-2);
		background: var(--c-surface);
		color: var(--c-muted);
		font-size: 12px;
	}
	.foot {
		display: flex;
		gap: var(--space-2);
		margin-top: var(--space-3);
	}
	.foot .field {
		flex: 1;
		min-width: 0;
	}
</style>
