<!-- FileTree — collapsible directory tree over project-relative file paths. -->
<script lang="ts">
	import { SvelteSet } from 'svelte/reactivity';

	interface Props {
		files: string[];
		activePath: string | null;
		/** Path with unsaved changes (dirty indicator). */
		dirtyPath: string | null;
		onSelect: (path: string) => void;
		onDelete: (path: string) => void;
		onNewFile: () => void;
	}

	let { files, activePath, dirtyPath, onSelect, onDelete, onNewFile }: Props = $props();

	interface Row {
		key: string;
		name: string;
		depth: number;
		kind: 'dir' | 'file';
		path: string;
	}

	const collapsed = new SvelteSet<string>();

	function buildRows(): Row[] {
		const dirSet = new Set<string>();
		for (const f of files) {
			const parts = f.split('/');
			for (let i = 1; i < parts.length; i++) dirSet.add(parts.slice(0, i).join('/'));
		}
		const byParent = new Map<string, Row[]>();
		const addRow = (row: Row) => {
			const parent = row.path.includes('/') ? row.path.slice(0, row.path.lastIndexOf('/')) : '';
			const list = byParent.get(parent);
			if (list) list.push(row);
			else byParent.set(parent, [row]);
		};
		for (const d of [...dirSet].sort()) {
			const name = d.split('/').pop() ?? d;
			addRow({ key: `d:${d}`, name, depth: d.split('/').length - 1, kind: 'dir', path: d });
		}
		for (const f of [...files].sort()) {
			const name = f.split('/').pop() ?? f;
			addRow({ key: `f:${f}`, name, depth: f.split('/').length - 1, kind: 'file', path: f });
		}
		const rows: Row[] = [];
		const walk = (parent: string) => {
			const kids = byParent.get(parent) ?? [];
			kids.sort((a, b) =>
				a.kind === b.kind ? a.name.localeCompare(b.name) : a.kind === 'dir' ? -1 : 1
			);
			for (const k of kids) {
				rows.push(k);
				if (k.kind === 'dir' && !collapsed.has(k.path)) walk(k.path);
			}
		};
		walk('');
		return rows;
	}

	const rows = $derived(buildRows());

	function toggleDir(path: string) {
		if (collapsed.has(path)) collapsed.delete(path);
		else collapsed.add(path);
	}
</script>

<div class="explorer">
	<div class="explorer-head">
		<span>Files</span>
		<button class="new" onclick={onNewFile} title="New file" aria-label="New file">+ New</button>
	</div>
	{#if rows.length === 0}
		<p class="hint">No files yet — create the first one.</p>
	{:else}
		<ul>
			{#each rows as row (row.key)}
				<li style={`padding-left: ${0.4 + row.depth * 0.9}rem`}>
					{#if row.kind === 'dir'}
						<button class="row dir" onclick={() => toggleDir(row.path)} aria-expanded={!collapsed.has(row.path)}>
							<span class="caret">{collapsed.has(row.path) ? '▸' : '▾'}</span>
							<span class="name">{row.name}/</span>
						</button>
					{:else}
						<button
							class="row file"
							class:active={row.path === activePath}
							onclick={() => onSelect(row.path)}
							title={row.path}
						>
							<span class="name">{row.name}</span>
							{#if row.path === dirtyPath}<span class="dirty" title="Unsaved changes">●</span>{/if}
							<span
								class="del"
								role="button"
								tabindex="0"
								title={`Delete ${row.path}`}
								aria-label={`Delete ${row.path}`}
								onclick={(e) => {
									e.stopPropagation();
									onDelete(row.path);
								}}
								onkeydown={(e) => {
									if (e.key === 'Enter' || e.key === ' ') {
										e.preventDefault();
										e.stopPropagation();
										onDelete(row.path);
									}
								}}>×</span
							>
						</button>
					{/if}
				</li>
			{/each}
		</ul>
	{/if}
</div>

<style>
	.explorer-head {
		display: flex;
		align-items: center;
		justify-content: space-between;
		margin-bottom: 0.5rem;
		font-weight: 600;
		font-size: 0.9rem;
	}
	.new {
		padding: 0.2rem 0.6rem;
		font-size: 0.8rem;
		cursor: pointer;
	}
	.hint {
		color: var(--color-text-muted);
		font-size: 0.85rem;
	}
	ul {
		list-style: none;
		padding: 0;
		margin: 0;
	}
	li {
		margin: 0;
	}
	.row {
		display: flex;
		align-items: center;
		gap: 0.3rem;
		width: 100%;
		text-align: left;
		background: none;
		border: none;
		padding: 0.25rem 0.3rem;
		border-radius: 4px;
		font-family: monospace;
		font-size: 0.85rem;
		cursor: pointer;
		color: inherit;
	}
	.row:hover {
		background: var(--color-bg-subtle);
	}
	.row.file.active {
		background: var(--color-info-bg);
	}
	.dir .name {
		color: var(--color-text-muted);
	}
	.caret {
		width: 1em;
		display: inline-block;
		color: var(--color-text-faint);
	}
	.name {
		flex: 1;
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	.dirty {
		color: var(--color-warning);
		font-size: 0.7rem;
	}
	.del {
		visibility: hidden;
		color: var(--color-danger);
		font-weight: bold;
		padding: 0 0.3rem;
		border-radius: 3px;
	}
	.row:hover .del,
	.row:focus-within .del {
		visibility: visible;
	}
	.del:hover {
		background: var(--color-danger-bg);
	}
	/* Touch: no hover — always show the delete affordance, roomier rows. */
	@media (hover: none) {
		.del {
			visibility: visible;
		}
	}
	@media (pointer: coarse) {
		.row {
			padding: 0.5rem 0.3rem;
		}
		.new {
			min-height: 36px;
		}
	}
</style>
