<!-- FileOutline — sectioning structure of the open file; click to jump. -->
<script lang="ts">
	import Icon from './Icon.svelte';
	import type { OutlineItem } from '$lib/latex/outline';

	interface Props {
		items: OutlineItem[];
		currentLine: number;
		onJump: (line: number) => void;
	}

	let { items, currentLine, onJump }: Props = $props();
	let open = $state(true);

	const minLevel = $derived(items.length ? Math.min(...items.map((i) => i.level)) : 0);
	// The section containing the cursor: the last heading at or above it.
	const activeIdx = $derived.by(() => {
		let idx = -1;
		items.forEach((it, i) => {
			if (it.line <= currentLine) idx = i;
		});
		return idx;
	});
</script>

<section class="outline" class:open>
	<button class="head" aria-expanded={open} onclick={() => (open = !open)}>
		<Icon name={open ? 'chevron-down' : 'chevron-right'} size={13} />
		<span>File outline</span>
	</button>
	{#if open}
		{#if items.length === 0}
			<p class="empty">No sections in this file. Add <code>\section{'{…}'}</code> to see its structure here.</p>
		{:else}
			<ul>
				{#each items as it, i (i)}
					<li>
						<button
							class="item"
							class:active={i === activeIdx}
							style:padding-left={`${10 + (it.level - minLevel) * 14}px`}
							onclick={() => onJump(it.line)}
							title={`\\${it.command} — line ${it.line}`}
						>
							{it.title}
						</button>
					</li>
				{/each}
			</ul>
		{/if}
	{/if}
</section>

<style>
	.outline {
		display: flex;
		flex-direction: column;
		min-height: 36px;
		border-top: 1px solid var(--c-border);
	}
	.outline.open {
		flex: 0 1 40%;
		min-height: 120px;
	}
	.head {
		display: flex;
		align-items: center;
		gap: 6px;
		height: 36px;
		padding: 0 var(--space-3);
		border: none;
		background: none;
		font-family: var(--font-display);
		font-weight: 600;
		font-size: 14px;
		text-align: left;
	}
	.empty {
		margin: 0;
		padding: var(--space-2) var(--space-4) var(--space-4);
		font-size: 12px;
		color: var(--c-muted);
	}
	ul {
		list-style: none;
		margin: 0;
		padding: 0 var(--space-1) var(--space-2);
		overflow-y: auto;
	}
	.item {
		display: block;
		width: 100%;
		padding: 4px var(--space-2);
		border: none;
		border-radius: var(--radius-sm);
		background: none;
		text-align: left;
		font-size: 12.5px;
		color: var(--c-muted);
		white-space: nowrap;
		overflow: hidden;
		text-overflow: ellipsis;
	}
	.item:hover {
		background: var(--c-raised);
		color: var(--c-fg);
	}
	.item.active {
		color: var(--c-primary-text);
		font-weight: 600;
	}
</style>
