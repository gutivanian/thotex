<!-- FileTree — collapsible directory tree over project-relative file paths. -->
<script lang="ts">
	import { SvelteSet } from 'svelte/reactivity';
	import Icon, { type IconName } from './Icon.svelte';
	import Art from '$lib/components/Art.svelte';
	import Menu, { type MenuItem } from './Menu.svelte';

	interface Props {
		files: string[];
		activePath: string | null;
		/** Path with unsaved changes (dirty indicator). */
		dirtyPath: string | null;
		/** Compile root ("main document"). */
		rootFile: string;
		onSelect: (path: string) => void;
		onDelete: (path: string) => void;
		/** Create a file; `dir` pre-fills the folder. */
		onNewFile: (dir?: string) => void;
		onRename: (path: string) => void;
		onDuplicate: (path: string) => void;
		onSetRoot: (path: string) => void;
		onUpload: () => void;
		onRenameFolder?: (dir: string) => void;
		onDeleteFolder?: (dir: string) => void;
		onCollapse?: () => void;
		/** View-only access: hide every action that changes files. */
		readOnly?: boolean;
	}

	let {
		files,
		activePath,
		dirtyPath,
		rootFile,
		onSelect,
		onDelete,
		onNewFile,
		onRename,
		onDuplicate,
		onSetRoot,
		onUpload,
		onRenameFolder,
		onDeleteFolder,
		onCollapse,
		readOnly = false
	}: Props = $props();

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

	function iconFor(name: string): IconName {
		if (/\.(png|jpe?g|gif|svg|eps|pdf)$/i.test(name)) return 'image';
		if (/\.bib$/i.test(name)) return 'book';
		if (/\.(tex|sty|cls)$/i.test(name)) return 'file-text';
		return 'file';
	}

	function folderMenu(dir: string): MenuItem[] {
		return [
			{ label: 'New file', icon: 'file-plus', onSelect: () => onNewFile(dir) },
			...(onRenameFolder ? [{ label: 'Rename folder', icon: 'edit' as const, onSelect: () => onRenameFolder(dir) }] : []),
			...(onDeleteFolder ? [{ kind: 'separator' as const }, { label: 'Delete folder', icon: 'trash' as const, onSelect: () => onDeleteFolder(dir) }] : [])
		];
	}

	function fileMenu(path: string): MenuItem[] {
		const isTex = path.endsWith('.tex');
		return [
			{ label: 'Rename', icon: 'edit', onSelect: () => onRename(path) },
			{ label: 'Duplicate', icon: 'copy', onSelect: () => onDuplicate(path) },
			...(isTex && path !== rootFile
				? [{ label: 'Set as main document', icon: 'target' as const, onSelect: () => onSetRoot(path) }]
				: []),
			{ kind: 'separator' },
			{ label: 'Delete', icon: 'trash', onSelect: () => onDelete(path) }
		];
	}
</script>

<div class="explorer">
	<div class="explorer-head">
		<span class="title">Files</span>
		{#if !readOnly}
			<button class="icon-btn" onclick={() => onNewFile()} title="New file" aria-label="New file"><Icon name="file-plus" /></button>
			<button class="icon-btn" onclick={onUpload} title="Upload files" aria-label="Upload files"><Icon name="upload" /></button>
		{/if}
		{#if onCollapse}
			<button class="icon-btn" onclick={onCollapse} title="Hide file tree" aria-label="Hide file tree"><Icon name="chevron-left" /></button>
		{/if}
	</div>
	{#if rows.length === 0}
		<div class="empty">
			<Art name="empty-files" size={104} />
			<p>No files yet.</p>
			{#if !readOnly}
				<button class="btn" onclick={() => onNewFile()}><Icon name="file-plus" /> New file</button>
			{/if}
		</div>
	{:else}
		<ul class="tree" aria-label="Project files">
			{#each rows as row (row.key)}
				<li style={`--depth: ${row.depth}`}>
					{#if row.kind === 'dir'}
						<div class="row dir">
							<button
								class="row-main"
								aria-expanded={!collapsed.has(row.path)}
								onclick={() => toggleDir(row.path)}
							>
								<Icon name={collapsed.has(row.path) ? 'chevron-right' : 'chevron-down'} size={13} class="caret" />
								<Icon name={collapsed.has(row.path) ? 'folder' : 'folder-open'} size={15} class="ficon dir-icon" />
								<span class="name">{row.name}</span>
							</button>
							{#if !readOnly}
								<button class="icon-btn row-act" title={`New file in ${row.path}`} aria-label={`New file in ${row.path}`} onclick={() => onNewFile(row.path)}>
									<Icon name="plus" size={14} />
								</button>
								<div class="row-act">
									<Menu items={folderMenu(row.path)} label={`Actions for folder ${row.path}`} align="end" triggerClass="icon-btn">
										{#snippet trigger()}<Icon name="more" size={15} />{/snippet}
									</Menu>
								</div>
							{/if}
						</div>
					{:else}
						<div class="row file" class:active={row.path === activePath}>
							<button
								class="row-main"
								aria-current={row.path === activePath ? 'true' : undefined}
								onclick={() => onSelect(row.path)}
								title={row.path}
							>
								<span class="caret-space"></span>
								<Icon name={iconFor(row.name)} size={15} class="ficon" />
								<span class="name">{row.name}</span>
								{#if row.path === rootFile}<span class="main-badge" title="Main document">main</span>{/if}
								{#if row.path === dirtyPath}<span class="dirty" title="Unsaved changes" aria-label="Unsaved changes"></span>{/if}
							</button>
							{#if !readOnly}
							<div class="row-act">
								<Menu items={fileMenu(row.path)} label={`Actions for ${row.path}`} align="end" triggerClass="icon-btn">
									{#snippet trigger()}<Icon name="more" size={15} />{/snippet}
								</Menu>
							</div>
							{/if}
						</div>
					{/if}
				</li>
			{/each}
		</ul>
	{/if}
</div>

<style>
	.explorer {
		display: flex;
		flex-direction: column;
		min-height: 0;
		height: 100%;
	}
	.explorer-head {
		display: flex;
		align-items: center;
		gap: 2px;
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
	.explorer-head .icon-btn {
		width: 28px;
		height: 28px;
	}
	.empty {
		padding: var(--space-6) var(--space-4);
		text-align: center;
		color: var(--c-muted);
	}
	.empty :global(.art) {
		margin: 0 auto var(--space-2);
	}
	.tree {
		list-style: none;
		margin: 0;
		padding: var(--space-2) var(--space-1);
		overflow-y: auto;
		flex: 1;
	}
	.row {
		position: relative;
		display: flex;
		align-items: center;
		border-radius: var(--radius-md);
	}
	.row:hover {
		background: var(--c-raised);
	}
	.row.file.active {
		background: var(--c-primary-soft);
	}
	.row.file.active::before {
		content: '';
		position: absolute;
		left: 0;
		top: 6px;
		bottom: 6px;
		width: 3px;
		border-radius: 3px;
		background: var(--c-primary);
	}
	.row-main {
		flex: 1;
		min-width: 0;
		display: flex;
		align-items: center;
		gap: 6px;
		height: 30px;
		padding: 0 var(--space-2) 0 calc(var(--space-2) + var(--depth) * 14px);
		border: none;
		background: none;
		text-align: left;
		font-size: 13px;
		color: var(--c-fg);
	}
	.row-main:focus-visible {
		outline-offset: -2px;
	}
	.row.file.active .row-main {
		font-weight: 600;
	}
	.row-main :global(.caret) {
		color: var(--c-muted);
	}
	.caret-space {
		width: 13px;
		flex: none;
	}
	.row-main :global(.ficon) {
		color: var(--c-muted);
	}
	.row.file.active .row-main :global(.ficon) {
		color: var(--c-primary-text);
	}
	.row-main :global(.dir-icon) {
		color: var(--c-secondary-text);
	}
	.name {
		flex: 1;
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	.main-badge {
		font-size: 10px;
		font-weight: 600;
		letter-spacing: 0.04em;
		text-transform: uppercase;
		padding: 0 6px;
		border-radius: var(--radius-full);
		background: var(--c-accent-soft);
		color: var(--c-accent-text);
	}
	.dirty {
		width: 7px;
		height: 7px;
		border-radius: 50%;
		background: var(--c-warning);
		flex: none;
	}
	.row-act {
		opacity: 0;
		margin-right: 2px;
	}
	.row-act :global(.icon-btn),
	.row-act.icon-btn {
		width: 24px;
		height: 24px;
	}
	.row:hover .row-act,
	.row:focus-within .row-act,
	.row-act:has(:global([aria-expanded='true'])) {
		opacity: 1;
	}
	@media (hover: none) {
		.row-act {
			opacity: 1;
		}
	}
	@media (pointer: coarse) {
		.row-main {
			height: 40px;
		}
	}
</style>
