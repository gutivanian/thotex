<!-- BuildHistory — recent compiles for the project; open a build's PDF or log. -->
<script lang="ts">
	import Icon from './Icon.svelte';
	import type { SessionHistoryEntry } from '$lib/types';

	interface Props {
		history: SessionHistoryEntry[];
		currentBuildId: string | null;
		busy: boolean;
		onViewPdf: (entry: SessionHistoryEntry) => void;
		onViewLog: (entry: SessionHistoryEntry) => void;
		onClose: () => void;
	}

	let { history, currentBuildId, busy, onViewPdf, onViewLog, onClose }: Props = $props();

	function pill(status: string): string {
		if (status === 'SUCCEEDED') return 'ok';
		if (status === 'FAILED' || status === 'TIMED_OUT') return 'bad';
		if (status === 'CANCELLED') return 'muted';
		return 'busy';
	}

	function when(iso: string): string {
		const d = new Date(iso);
		if (Number.isNaN(d.getTime())) return iso;
		const diff = (Date.now() - d.getTime()) / 1000;
		if (diff < 60) return 'just now';
		if (diff < 3600) return `${Math.floor(diff / 60)} min ago`;
		if (diff < 86400) return `${Math.floor(diff / 3600)} h ago`;
		return d.toLocaleString(undefined, { dateStyle: 'medium', timeStyle: 'short' });
	}
</script>

<div class="history">
	<div class="head">
		<span class="title">Compile history</span>
		<button class="icon-btn" aria-label="Close history" onclick={onClose}><Icon name="x" /></button>
	</div>
	{#if history.length === 0}
		<p class="hint">No compiles yet. Press <kbd>Ctrl</kbd> + <kbd>Enter</kbd> to compile.</p>
	{:else}
		<ol>
			{#each history as h (h.build_id)}
				<li class:current={h.build_id === currentBuildId}>
					<div class="top">
						<span class={`pill ${pill(h.status)}`}>{h.status.replace('_', ' ')}</span>
						<span class="time">{when(h.created_at)}</span>
					</div>
					<div class="file mono">{h.root_file}</div>
					<div class="actions">
						{#if h.status === 'SUCCEEDED' && h.artifact_available !== false}
							<button class="btn ghost" disabled={busy} onclick={() => onViewPdf(h)}><Icon name="file-text" size={14} /> PDF</button>
						{/if}
						<button class="btn ghost" onclick={() => onViewLog(h)}><Icon name="outline" size={14} /> Log</button>
					</div>
				</li>
			{/each}
		</ol>
	{/if}
</div>

<style>
	.history {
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
	.hint {
		padding: var(--space-4);
		margin: 0;
		font-size: 12.5px;
		color: var(--c-muted);
	}
	ol {
		list-style: none;
		margin: 0;
		padding: var(--space-2);
		overflow-y: auto;
		display: flex;
		flex-direction: column;
		gap: var(--space-2);
	}
	li {
		padding: var(--space-2) var(--space-3);
		border: 1px solid var(--c-border);
		border-radius: var(--radius-md);
		background: var(--c-panel);
	}
	li.current {
		border-color: var(--c-primary);
		box-shadow: 0 0 0 1px var(--c-primary-soft);
	}
	.top {
		display: flex;
		align-items: center;
		justify-content: space-between;
		gap: var(--space-2);
	}
	.time {
		font-size: 11.5px;
		color: var(--c-muted);
	}
	.file {
		margin-top: 4px;
		font-size: 12px;
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	.actions {
		display: flex;
		gap: 2px;
		margin: 4px -8px -4px;
	}
	.actions .btn {
		height: 26px;
		font-size: 12px;
	}
</style>
