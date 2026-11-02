<!--
	CommandPalette — every action in one searchable list (Ctrl/⌘+K).
	Arrow keys move, Enter runs, Escape closes.
-->
<script lang="ts" module>
	export interface Command {
		id: string;
		label: string;
		group: string;
		shortcut?: string;
		run: () => void;
	}
</script>

<script lang="ts">
	import { tick } from 'svelte';

	interface Props {
		open: boolean;
		commands: Command[];
		onClose: () => void;
	}

	let { open, commands, onClose }: Props = $props();

	let query = $state('');
	let active = $state(0);
	let input = $state<HTMLInputElement | null>(null);
	let list = $state<HTMLUListElement | null>(null);

	/** Subsequence match; lower is better, null when it does not match. */
	function score(text: string, q: string): number | null {
		if (!q) return 0;
		const t = text.toLowerCase();
		const direct = t.indexOf(q);
		if (direct >= 0) return direct;
		let pos = -1;
		let gaps = 0;
		for (const ch of q) {
			const next = t.indexOf(ch, pos + 1);
			if (next < 0) return null;
			gaps += next - pos - 1;
			pos = next;
		}
		return 100 + gaps;
	}

	const shown = $derived.by(() => {
		const q = query.trim().toLowerCase();
		const hits = commands
			.map((c) => ({ c, s: score(`${c.group} ${c.label}`, q) ?? score(c.label, q) }))
			.filter((x): x is { c: Command; s: number } => x.s !== null);
		// Loose letter-by-letter matches only when nothing contains the text.
		const direct = hits.filter((x) => x.s < 100);
		return (direct.length ? direct : hits)
			.sort((a, b) => a.s - b.s)
			.slice(0, 60)
			.map((x) => x.c);
	});

	$effect(() => {
		if (open) {
			query = '';
			active = 0;
			void tick().then(() => input?.focus());
		}
	});

	$effect(() => {
		void query;
		active = 0;
	});

	function runAt(i: number) {
		const c = shown[i];
		if (!c) return;
		onClose();
		// Let the palette close (and focus return) before the action runs.
		setTimeout(() => c.run(), 0);
	}

	function onKey(e: KeyboardEvent) {
		if (e.key === 'ArrowDown') {
			e.preventDefault();
			active = Math.min(active + 1, shown.length - 1);
		} else if (e.key === 'ArrowUp') {
			e.preventDefault();
			active = Math.max(active - 1, 0);
		} else if (e.key === 'Enter') {
			e.preventDefault();
			runAt(active);
		} else if (e.key === 'Escape') {
			e.preventDefault();
			onClose();
		}
		void tick().then(() => list?.querySelector('[aria-selected="true"]')?.scrollIntoView({ block: 'nearest' }));
	}
</script>

{#if open}
	<div class="scrim" role="presentation" onpointerdown={(e) => e.target === e.currentTarget && onClose()}>
		<div class="palette" role="dialog" aria-modal="true" aria-label="Command palette">
			<input
				bind:this={input}
				bind:value={query}
				class="q"
				placeholder="Type a command or a file name"
				aria-label="Search commands"
				role="combobox"
				aria-expanded="true"
				aria-controls="palette-list"
				aria-activedescendant={shown[active] ? `cmd-${shown[active].id}` : undefined}
				onkeydown={onKey}
			/>
			<ul id="palette-list" role="listbox" aria-label="Commands" bind:this={list}>
				{#each shown as c, i (c.id)}
					<li
						id={`cmd-${c.id}`}
						role="option"
						aria-selected={i === active}
						class:active={i === active}
						onpointerenter={() => (active = i)}
						onpointerdown={(e) => {
							e.preventDefault();
							runAt(i);
						}}
					>
						<span class="group">{c.group}</span>
						<span class="label">{c.label}</span>
						{#if c.shortcut}<kbd>{c.shortcut}</kbd>{/if}
					</li>
				{:else}
					<li class="none" role="option" aria-selected="false">No matching command</li>
				{/each}
			</ul>
		</div>
	</div>
{/if}

<style>
	.scrim {
		position: fixed;
		inset: 0;
		z-index: 900;
		background: color-mix(in oklch, var(--c-bg, #000) 40%, transparent);
		display: flex;
		justify-content: center;
		align-items: flex-start;
		padding-top: 12vh;
	}
	.palette {
		width: min(620px, calc(100vw - 32px));
		background: var(--c-panel);
		border: 1px solid var(--c-border);
		border-radius: 12px;
		box-shadow: var(--shadow-md);
		overflow: hidden;
	}
	.q {
		width: 100%;
		padding: 14px 16px;
		border: 0;
		border-bottom: 1px solid var(--c-border);
		background: transparent;
		color: var(--c-fg);
		font: 15px var(--font-sans);
		outline: none;
	}
	ul {
		list-style: none;
		margin: 0;
		padding: 6px;
		max-height: 52vh;
		overflow: auto;
	}
	li {
		display: flex;
		gap: 10px;
		align-items: center;
		padding: 7px 10px;
		border-radius: 8px;
		cursor: pointer;
		font-size: 14px;
	}
	li.active {
		background: var(--c-primary-soft);
	}
	.group {
		flex: none;
		min-width: 70px;
		color: var(--c-muted);
		font-size: 12px;
	}
	.label {
		flex: 1;
		min-width: 0;
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	kbd {
		font: 11px var(--font-mono);
		color: var(--c-muted);
	}
	.none {
		color: var(--c-muted);
		cursor: default;
	}
</style>
