<!-- EditorToolbar — Overleaf-style formatting bar acting on the active CodeMirror view. -->
<script lang="ts">
	import type { EditorView } from '@codemirror/view';
	import { undo, redo } from '@codemirror/commands';
	import { openSearchPanel } from '@codemirror/search';
	import Icon from './Icon.svelte';
	import Menu, { type MenuItem } from './Menu.svelte';
	import { wrap, insertSnippet, setHeading, insertList, toggleComment, SNIPPETS, SYMBOLS } from '$lib/latex/commands';

	interface Props {
		view: EditorView | null;
		/** Heading command on the cursor line (for the style label). */
		heading: string | null;
		disabled?: boolean;
		/** Start a review comment on the selection (hidden when absent). */
		onComment?: () => void;
		/** Edits are recorded as suggestions (track changes). */
		suggesting?: boolean;
		/** Switch between editing and suggesting (hidden when absent). */
		onToggleSuggesting?: () => void;
		/** Visual editor on (rendered LaTeX). */
		visual?: boolean;
		/** Switch between source and visual (hidden when absent). */
		onToggleVisual?: (on: boolean) => void;
	}

	let { view, heading, disabled = false, onComment, suggesting = false, onToggleSuggesting, visual = false, onToggleVisual }: Props = $props();

	let symbolsOpen = $state(false);
	let symRoot = $state<HTMLDivElement | null>(null);

	const run = (fn: (v: EditorView) => void) => () => {
		if (view) fn(view);
	};

	const STYLE_LABEL: Record<string, string> = {
		part: 'Part',
		chapter: 'Chapter',
		section: 'Section',
		subsection: 'Subsection',
		subsubsection: 'Subsubsection',
		paragraph: 'Paragraph',
		subparagraph: 'Subparagraph'
	};

	const styleItems = $derived<MenuItem[]>([
		{ label: 'Normal text', checked: heading === null, onSelect: run((v) => setHeading(v, null)) },
		...['chapter', 'section', 'subsection', 'subsubsection', 'paragraph'].map((c) => ({
			label: STYLE_LABEL[c],
			checked: heading === c,
			onSelect: run((v) => setHeading(v, c))
		}))
	]);

	const mathItems: MenuItem[] = [
		{ label: 'Inline math', hint: '\\( … \\)', onSelect: run((v) => insertSnippet(v, SNIPPETS.inlineMath)) },
		{ label: 'Display math', hint: '\\[ … \\]', onSelect: run((v) => insertSnippet(v, SNIPPETS.displayMath)) },
		{ label: 'Numbered equation', hint: 'equation', onSelect: run((v) => insertSnippet(v, SNIPPETS.equation)) },
		{ label: 'Aligned equations', hint: 'align', onSelect: run((v) => insertSnippet(v, SNIPPETS.align)) }
	];

	// Everything the narrow-width breakpoints can hide stays reachable here.
	const moreItems = $derived<MenuItem[]>([
		// Undo / Redo leave the toolbar first in a narrow editor.
		{ label: 'Undo', icon: 'undo', shortcut: 'Ctrl+Z', onSelect: run((v) => undo(v)) },
		{ label: 'Redo', icon: 'redo', shortcut: 'Ctrl+Y', onSelect: run((v) => redo(v)) },
		{ label: 'Find and replace', icon: 'search', shortcut: 'Ctrl+F', onSelect: run((v) => openSearchPanel(v)) },
		{ kind: 'separator' },
		{ label: 'Link', icon: 'link', onSelect: run((v) => insertSnippet(v, SNIPPETS.link)) },
		{ label: 'Cross reference', icon: 'at', onSelect: run((v) => insertSnippet(v, SNIPPETS.ref)) },
		{ label: 'Citation', icon: 'quote', onSelect: run((v) => insertSnippet(v, SNIPPETS.cite)) },
		{ label: 'Figure', icon: 'image', onSelect: run((v) => insertSnippet(v, SNIPPETS.figure)) },
		{ label: 'Table', icon: 'table', onSelect: run((v) => insertSnippet(v, SNIPPETS.table)) },
		{ label: 'Bulleted list', icon: 'list', onSelect: run((v) => insertList(v, 'itemize')) },
		{ label: 'Numbered list', icon: 'list-ordered', onSelect: run((v) => insertList(v, 'enumerate')) },
		{ kind: 'separator' },
		{ label: 'Footnote', onSelect: run((v) => insertSnippet(v, SNIPPETS.footnote)) },
		{ label: 'Abstract', onSelect: run((v) => insertSnippet(v, SNIPPETS.abstract)) },
		{ label: 'Title block', onSelect: run((v) => insertSnippet(v, SNIPPETS.title)) },
		{ kind: 'separator' },
		...(onComment ? [{ label: 'Add comment', icon: 'quote' as const, onSelect: () => onComment?.() }] : []),
		{ label: 'Toggle comment', shortcut: 'Ctrl+/', onSelect: run(toggleComment) },
		// The Source / Visual switch leaves the toolbar on a phone.
		...(onToggleVisual ? [{ kind: 'separator' as const }, { label: 'Visual editor', checked: visual, onSelect: () => onToggleVisual?.(!visual) }] : [])
	]);

	$effect(() => {
		if (!symbolsOpen) return;
		const close = (e: PointerEvent) => {
			if (symRoot && !symRoot.contains(e.target as Node)) symbolsOpen = false;
		};
		document.addEventListener('pointerdown', close, true);
		return () => document.removeEventListener('pointerdown', close, true);
	});
</script>

<div class="toolbar" role="toolbar" aria-label="Formatting" class:disabled>
	<div class="group opt-1">
		<button class="icon-btn" title="Undo (Ctrl+Z)" aria-label="Undo" disabled={!view} onclick={run((v) => undo(v))}><Icon name="undo" /></button>
		<button class="icon-btn" title="Redo (Ctrl+Y)" aria-label="Redo" disabled={!view} onclick={run((v) => redo(v))}><Icon name="redo" /></button>
	</div>
	<span class="sep opt-1"></span>
	<Menu items={styleItems} label="Paragraph style" triggerClass="btn ghost style-btn" disabled={!view}>
		{#snippet trigger()}
			<span class="style-label">{heading ? STYLE_LABEL[heading] : 'Normal text'}</span>
			<Icon name="chevron-down" size={13} />
		{/snippet}
	</Menu>
	<span class="sep opt-format"></span>
	<div class="group opt-format">
		<button class="icon-btn" title="Bold (Ctrl+B)" aria-label="Bold" disabled={!view} onclick={run((v) => wrap(v, '\\textbf{', '}'))}><Icon name="bold" /></button>
		<button class="icon-btn" title="Italic (Ctrl+I)" aria-label="Italic" disabled={!view} onclick={run((v) => wrap(v, '\\textit{', '}'))}><Icon name="italic" /></button>
	</div>
	<span class="sep opt-math"></span>
	<div class="group opt-math">
		<Menu items={mathItems} label="Insert math" triggerClass="icon-btn" disabled={!view} title="Insert math">
			{#snippet trigger()}<Icon name="sigma" />{/snippet}
		</Menu>
		<div class="sym-root" bind:this={symRoot}>
			<button
				class="icon-btn"
				title="Insert symbol"
				aria-label="Insert symbol"
				aria-haspopup="dialog"
				aria-expanded={symbolsOpen}
				disabled={!view}
				onclick={() => (symbolsOpen = !symbolsOpen)}><Icon name="omega" /></button
			>
			{#if symbolsOpen}
				<div class="symbols" role="dialog" aria-label="Symbols">
					{#each SYMBOLS as s (s.tex)}
						<button
							title={s.tex}
							onclick={() => {
								if (view) insertSnippet(view, `${s.tex}${s.tex.endsWith('{}') ? '' : ' '}|`.replace('{}|', '{|}'));
								symbolsOpen = false;
							}}>{s.label}</button
						>
					{/each}
				</div>
			{/if}
		</div>
	</div>
	<span class="sep opt-2"></span>
	<div class="group opt-2">
		<button class="icon-btn" title="Insert link" aria-label="Insert link" disabled={!view} onclick={run((v) => insertSnippet(v, SNIPPETS.link))}><Icon name="link" /></button>
		<button class="icon-btn" title="Insert cross reference" aria-label="Insert cross reference" disabled={!view} onclick={run((v) => insertSnippet(v, SNIPPETS.ref))}><Icon name="at" /></button>
		<button class="icon-btn" title="Insert citation" aria-label="Insert citation" disabled={!view} onclick={run((v) => insertSnippet(v, SNIPPETS.cite))}><Icon name="quote" /></button>
	</div>
	<span class="sep opt-3"></span>
	<div class="group opt-3">
		<button class="icon-btn" title="Insert figure" aria-label="Insert figure" disabled={!view} onclick={run((v) => insertSnippet(v, SNIPPETS.figure))}><Icon name="image" /></button>
		<button class="icon-btn" title="Insert table" aria-label="Insert table" disabled={!view} onclick={run((v) => insertSnippet(v, SNIPPETS.table))}><Icon name="table" /></button>
		<button class="icon-btn" title="Bulleted list" aria-label="Bulleted list" disabled={!view} onclick={run((v) => insertList(v, 'itemize'))}><Icon name="list" /></button>
		<button class="icon-btn" title="Numbered list" aria-label="Numbered list" disabled={!view} onclick={run((v) => insertList(v, 'enumerate'))}><Icon name="list-ordered" /></button>
	</div>
	{#if onComment}
		<span class="sep opt-2"></span>
		<button class="icon-btn opt-2" title="Add comment on selection" aria-label="Add comment" disabled={!view} onclick={onComment}><Icon name="quote" /></button>
	{/if}
	<Menu items={moreItems} label="More editor toolbar items" triggerClass="icon-btn" disabled={!view} title="More">
		{#snippet trigger()}<Icon name="more" />{/snippet}
	</Menu>
	<span class="grow"></span>
	{#if onToggleVisual}
		<div class="view-seg" role="radiogroup" aria-label="Editor view">
			<button role="radio" aria-checked={!visual} class:on={!visual} onclick={() => onToggleVisual(false)}>Source</button>
			<button role="radio" aria-checked={visual} class:on={visual} onclick={() => onToggleVisual(true)}>Visual</button>
		</div>
	{/if}
	{#if onToggleSuggesting}
		<button
			class="mode-btn"
			class:on={suggesting}
			aria-pressed={suggesting}
			title={suggesting ? 'Suggesting: your edits are tracked for review' : 'Editing: your edits change the text directly'}
			onclick={onToggleSuggesting}
		>
			<span class="mode-icon"><Icon name={suggesting ? 'pen-line' : 'edit'} size={14} /></span>
			<span class="mode-label">{suggesting ? 'Suggesting' : 'Editing'}</span>
			<span class="mode-short">{suggesting ? 'Suggest' : 'Edit'}</span>
		</button>
	{/if}
	<button class="icon-btn find-btn" title="Find and replace (Ctrl+F)" aria-label="Find and replace" disabled={!view} onclick={run((v) => openSearchPanel(v))}><Icon name="search" /></button>
</div>

<style>
	.view-seg {
		display: inline-flex;
		padding: 2px;
		border: 1px solid var(--c-border);
		border-radius: 999px;
		background: var(--c-panel);
		margin-right: 6px;
	}
	.view-seg button {
		height: 22px;
		padding: 0 10px;
		border: 0;
		border-radius: 999px;
		background: none;
		color: var(--c-secondary-text);
		font-size: 12px;
		font-weight: 500;
		cursor: pointer;
	}
	.view-seg button.on {
		background: var(--c-primary-soft);
		color: var(--c-primary-text);
	}
	.mode-btn {
		display: inline-flex;
		align-items: center;
		gap: 5px;
		height: 26px;
		padding: 0 9px;
		border: 1px solid var(--c-border);
		border-radius: 999px;
		background: var(--c-panel);
		color: var(--c-secondary-text);
		font-size: 12px;
		font-weight: 500;
		cursor: pointer;
		white-space: nowrap;
	}
	.mode-btn:hover {
		border-color: var(--c-border-strong);
		color: var(--c-fg);
	}
	.mode-btn.on {
		border-color: var(--c-accent);
		background: var(--c-accent-soft);
		color: var(--c-accent-text);
	}
	.mode-short {
		display: none;
	}
	.mode-icon {
		display: inline-flex;
	}
	/* The mode keeps a word at every width: a short one when narrow. */
	@container (max-width: 640px) {
		.mode-label {
			display: none;
		}
		.mode-short {
			display: inline;
		}
	}
	@container (max-width: 520px) {
		.find-btn {
			display: none;
		}
	}
	@container (max-width: 440px) {
		.mode-icon {
			display: none;
		}
	}
	/* Very narrow editors (file tree and PDF open on a small screen): insert
	   and format buttons give way; the menus and shortcuts still have them. */
	@container (max-width: 360px) {
		.toolbar .opt-math {
			display: none;
		}
	}
	@container (max-width: 280px) {
		.toolbar .opt-format {
			display: none;
		}
	}
	@container (max-width: 220px) {
		.toolbar .mode-btn {
			padding: 0 6px;
		}
	}
	@container (max-width: 440px) {
		.view-seg {
			display: none;
		}
	}
	@container (max-width: 560px) {
		.view-seg button {
			padding: 0 7px;
			font-size: 11.5px;
		}
	}
	.toolbar {
		container-type: inline-size;
		display: flex;
		align-items: center;
		gap: 2px;
		height: var(--toolbar-h);
		padding: 0 var(--space-2);
		border-bottom: 1px solid var(--c-border);
		background: var(--c-surface);
		min-width: 0;
	}
	.toolbar.disabled {
		opacity: 0.6;
		pointer-events: none;
	}
	.group {
		display: flex;
		gap: 1px;
	}
	.sep {
		width: 1px;
		height: 18px;
		margin: 0 4px;
		background: var(--c-border);
	}
	.grow {
		flex: 1;
	}
	.toolbar :global(.style-btn) {
		height: 28px;
		padding: 0 var(--space-2);
		gap: 4px;
		font-size: 12.5px;
		min-width: 118px;
		justify-content: space-between;
	}
	.style-label {
		overflow: hidden;
		text-overflow: ellipsis;
	}
	.sym-root {
		position: relative;
	}
	.symbols {
		position: absolute;
		top: calc(100% + 4px);
		left: 0;
		z-index: var(--z-menu);
		display: grid;
		grid-template-columns: repeat(8, 32px);
		gap: 2px;
		padding: var(--space-2);
		background: var(--c-panel);
		border: 1px solid var(--c-border);
		border-radius: var(--radius-lg);
		box-shadow: var(--shadow-lg);
	}
	.symbols button {
		height: 32px;
		border: none;
		border-radius: var(--radius-sm);
		background: none;
		font-family: var(--font-display);
		font-size: 16px;
	}
	.symbols button:hover {
		background: var(--c-primary-soft);
		color: var(--c-primary-text);
	}
	/* Breakpoints follow the real content width (~890px with every group,
	   the Source/Visual switch and the Editing/Suggesting button), so the
	   right-hand controls never spill over the PDF pane; hidden actions
	   remain in the More menu. */
	@container (max-width: 900px) {
		.opt-3 {
			display: none;
		}
	}
	@container (max-width: 780px) {
		.opt-2 {
			display: none;
		}
	}
	@container (max-width: 600px) {
		.opt-1 {
			display: none;
		}
		.toolbar :global(.style-btn) {
			min-width: 0;
		}
	}
</style>
