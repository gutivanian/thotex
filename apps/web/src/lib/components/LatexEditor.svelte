<!--
	LatexEditor — CodeMirror 6 editing surface for ThoTeX.

	COLLAB INTEGRATION POINT (additive — do not restructure this component):
	the collaboration workstream mounts its Yjs binding under src/lib/collab/
	and passes the resulting CodeMirror extensions via `extraExtensions`,
	optionally using `onViewReady` to grab the EditorView instance.
	Nothing else in this file needs to move for that.
-->
<script lang="ts">
	import { onDestroy, onMount } from 'svelte';
	import { Compartment, EditorState, RangeSetBuilder, type Extension } from '@codemirror/state';
	import {
		EditorView,
		keymap,
		lineNumbers,
		highlightActiveLine,
		highlightActiveLineGutter,
		highlightSpecialChars,
		drawSelection,
		dropCursor,
		rectangularSelection,
		crosshairCursor,
		Decoration
	} from '@codemirror/view';
	import { defaultKeymap, history, historyKeymap, indentWithTab } from '@codemirror/commands';
	import {
		bracketMatching,
		syntaxHighlighting,
		HighlightStyle,
		foldGutter,
		foldKeymap,
		indentOnInput
	} from '@codemirror/language';
	import { search, searchKeymap, highlightSelectionMatches } from '@codemirror/search';
	import { autocompletion, closeBrackets, closeBracketsKeymap, completionKeymap } from '@codemirror/autocomplete';
	import { lintKeymap } from '@codemirror/lint';
	import { tags as t } from '@lezer/highlight';
	import { latex } from 'codemirror-lang-latex';
	import { prefs } from '$lib/prefs.svelte';
	import { editorTheme, editorThemeVars } from '$lib/editorThemes';
	import { wrap, toggleComment } from '$lib/latex/commands';
	import { spellCheck } from '$lib/spell/spell';
	import { visualMode } from '$lib/latex/visual';
	import { refCompletion, EMPTY_INDEX, type RefIndex } from '$lib/latex/refs';
	import { richPaste } from '$lib/latex/paste';
	import { chktexLinter, packageCompletion, packageHover } from '$lib/latex/texlint';

	interface Props {
		/** Document text. The editor adopts external changes (e.g. file switch). */
		content: string;
		/** Fired on every document change. */
		onChange?: (doc: string) => void;
		/** Fired on Ctrl/Cmd+S. */
		onSave?: () => void;
		/** Fired on Ctrl/Cmd+Enter. */
		onCompile?: () => void;
		/** Fired when the cursor moves (1-based line/column). */
		onCursor?: (line: number, col: number) => void;
		/** Extra CodeMirror extensions (collab binding injects here). */
		extraExtensions?: Extension[];
		/** Called once the EditorView is created. */
		onViewReady?: (view: EditorView) => void;
		/** File name, used to pick the language mode. */
		fileName?: string;
		/** View-only access: no edits. */
		readOnly?: boolean;
		/** Commented ranges to highlight (review). */
		highlights?: { from: number; to: number; id: string; active: boolean }[];
		/** Fired when a highlighted range is clicked. */
		onHighlightClick?: (id: string) => void;
		/** Spell check dictionary ('off' disables). */
		spellLanguage?: string;
		/** Visual editor (rendered LaTeX). */
		visual?: boolean;
		/** Labels and bibliography keys for \\cite / \\ref completion. */
		refIndex?: () => RefIndex;
		/** Project of the file (server-side checks). */
		projectId?: string;
		/** ChkTeX warnings (when the server has chktex). */
		chktex?: boolean;
	}

	let {
		content,
		onChange,
		onSave,
		onCompile,
		onCursor,
		extraExtensions = [],
		onViewReady,
		fileName = '',
		readOnly = false,
		highlights = [],
		onHighlightClick,
		spellLanguage = 'off',
		visual = false,
		refIndex = () => EMPTY_INDEX,
		projectId = '',
		chktex = false
	}: Props = $props();

	let host = $state<HTMLDivElement | null>(null);
	let view: EditorView | undefined;
	let appliedContent = '';

	const langConf = new Compartment();
	const wrapConf = new Compartment();
	const bracketConf = new Compartment();
	const fontConf = new Compartment();
	const roConf = new Compartment();
	const markConf = new Compartment();
	const spellConf = new Compartment();
	const visualConf = new Compartment();
	const texConf = new Compartment();
	const themeConf = new Compartment();

	/** The chosen editor colour theme as CSS variables (none for "ThoTeX"). */
	function themeExt(): Extension {
		const t = editorTheme(prefs.editorTheme);
		return t.palette ? EditorView.theme({ '&': editorThemeVars(t.id) }, { dark: t.dark }) : [];
	}

	/** ChkTeX, package completion and package hover cards. */
	function texExt(name: string, check: boolean): Extension {
		if (!/\.(tex|sty|cls|ltx)$/i.test(name) || !projectId) return [];
		return [packageCompletion(), packageHover(), check && /\.tex$/i.test(name) ? chktexLinter(() => projectId) : []];
	}

	function roExt(ro: boolean): Extension {
		return [EditorState.readOnly.of(ro), EditorView.editable.of(!ro)];
	}

	/** Decorations for review highlights, clamped to the current document. */
	function markExt(list: typeof highlights): Extension {
		if (list.length === 0) return [];
		return EditorView.decorations.compute([], (state) => {
			const len = state.doc.length;
			const sorted = list
				.filter((h) => h.from < h.to && h.to <= len)
				.sort((a, b) => a.from - b.from || a.to - b.to);
			const b = new RangeSetBuilder<Decoration>();
			for (const h of sorted) {
				b.add(
					h.from,
					h.to,
					Decoration.mark({
						class: h.active ? 'cm-review cm-review-active' : 'cm-review',
						attributes: { 'data-thread': h.id }
					})
				);
			}
			return b.finish();
		});
	}

	// Token colours come from the Carmine palette via CSS variables, so the
	// same style works in light and dark themes; an editor theme overrides
	// them with --ed-* variables (lib/editorThemes.ts).
	const highlight = HighlightStyle.define([
		{ tag: [t.keyword, t.controlKeyword, t.function(t.variableName)], color: 'var(--ed-keyword, var(--c-primary-text))' },
		{ tag: [t.tagName, t.typeName, t.className], color: 'var(--ed-tag, var(--c-accent-text))', fontWeight: '500' },
		{ tag: [t.comment, t.lineComment, t.blockComment], color: 'var(--ed-comment, var(--c-muted))', fontStyle: 'italic' },
		{ tag: [t.string, t.special(t.string), t.attributeValue], color: 'var(--ed-string, var(--c-success))' },
		{ tag: [t.number, t.atom, t.bool], color: 'var(--ed-number, var(--c-warning))' },
		{ tag: [t.bracket, t.brace, t.squareBracket, t.paren], color: 'var(--ed-bracket, var(--c-secondary-text))' },
		{ tag: [t.operator, t.processingInstruction, t.meta], color: 'var(--ed-operator, var(--c-info))' },
		{ tag: [t.heading], color: 'var(--ed-heading, var(--c-fg))', fontWeight: '700' },
		{ tag: [t.emphasis], fontStyle: 'italic' },
		{ tag: [t.strong], fontWeight: '700' },
		{ tag: [t.variableName, t.labelName, t.propertyName], color: 'var(--ed-variable, var(--c-secondary-text))' },
		{ tag: [t.invalid], color: 'var(--ed-invalid, var(--c-error))' }
	]);

	const chrome = EditorView.theme({
		'&': { height: '100%', backgroundColor: 'var(--ed-bg, var(--c-panel))', color: 'var(--ed-fg, var(--c-fg))' },
		'.cm-scroller': { fontFamily: 'var(--font-mono)', lineHeight: '1.6' },
		'.cm-content': { caretColor: 'var(--ed-cursor, var(--c-primary))', padding: '8px 0 40vh' },
		'.cm-cursor, .cm-dropCursor': { borderLeftColor: 'var(--ed-cursor, var(--c-primary))', borderLeftWidth: '2px' },
		'&.cm-focused > .cm-scroller > .cm-selectionLayer .cm-selectionBackground, .cm-selectionBackground, ::selection':
			{ backgroundColor: 'var(--ed-selection, var(--c-accent-soft)) !important' },
		'.cm-gutters': {
			backgroundColor: 'var(--ed-bg, var(--c-panel))',
			color: 'var(--ed-gutter-fg, var(--c-muted))',
			border: 'none',
			borderRight: '1px solid var(--ed-border, var(--c-border))'
		},
		'.cm-activeLine': { backgroundColor: 'var(--ed-active-line, color-mix(in oklch, var(--c-raised) 55%, transparent))' },
		'.cm-activeLineGutter': { backgroundColor: 'var(--ed-active-line, var(--c-raised))', color: 'var(--ed-fg, var(--c-fg))' },
		'.cm-matchingBracket': { backgroundColor: 'var(--c-primary-soft)', outline: '1px solid var(--c-primary)' },
		'.cm-searchMatch': { backgroundColor: 'var(--c-warning-soft)', outline: '1px solid var(--c-warning)' },
		'.cm-searchMatch.cm-searchMatch-selected': { backgroundColor: 'var(--c-accent-soft)' },
		'.cm-selectionMatch': { backgroundColor: 'var(--c-primary-soft)' },
		'.cm-foldPlaceholder': { backgroundColor: 'var(--c-raised)', border: '1px solid var(--c-border)', color: 'var(--c-muted)' },
		'.cm-panels': { backgroundColor: 'var(--c-surface)', color: 'var(--c-fg)' },
		'.cm-panels.cm-panels-top': { borderBottom: '1px solid var(--c-border)' },
		'.cm-panel.cm-search': { padding: '8px 10px', fontFamily: 'var(--font-sans)', fontSize: '13px' },
		'.cm-panel.cm-search input, .cm-panel.cm-search button': { fontFamily: 'var(--font-sans)', fontSize: '12.5px' },
		'.cm-textfield': {
			backgroundColor: 'var(--c-panel)',
			border: '1px solid var(--c-border-strong)',
			borderRadius: '6px',
			padding: '3px 8px',
			color: 'var(--c-fg)'
		},
		'.cm-button': {
			backgroundImage: 'none',
			backgroundColor: 'var(--c-panel)',
			border: '1px solid var(--c-border-strong)',
			borderRadius: '6px',
			padding: '3px 10px',
			color: 'var(--c-fg)'
		},
		'.cm-tooltip': {
			backgroundColor: 'var(--c-panel)',
			border: '1px solid var(--c-border)',
			borderRadius: '8px',
			boxShadow: 'var(--shadow-md)',
			overflow: 'hidden'
		},
		'.cm-tooltip-autocomplete > ul': { fontFamily: 'var(--font-mono)', fontSize: '12.5px' },
		'.cm-tooltip-autocomplete > ul > li[aria-selected]': { backgroundColor: 'var(--c-primary-soft)', color: 'var(--c-fg)' },
		'.cm-completionDetail': { color: 'var(--c-muted)', fontStyle: 'normal' },
		'.cm-diagnostic-error': { borderLeftColor: 'var(--c-error)' },
		'.cm-diagnostic-warning': { borderLeftColor: 'var(--c-warning)' },
		'.cm-lintRange-error': { backgroundImage: 'none', textDecoration: 'underline wavy var(--c-error)' },
		'.cm-lintRange-warning': { backgroundImage: 'none', textDecoration: 'underline wavy var(--c-warning)' },
		'.cm-review': {
			backgroundColor: 'var(--c-accent-soft)',
			borderBottom: '2px solid var(--c-accent)',
			cursor: 'pointer'
		},
		'.cm-review-active': { backgroundColor: 'color-mix(in oklch, var(--c-accent) 35%, transparent)' },
		'.cm-lintRange-info': { backgroundImage: 'none', textDecoration: 'underline dotted var(--c-info)' },
		'.cm-diagnostic-info': { borderLeftColor: 'var(--c-info)' },
		'.cm-pkg-card': { padding: '8px 10px', maxWidth: '360px', fontFamily: 'var(--font-sans)', fontSize: '12.5px', display: 'grid', gap: '4px' },
		'.cm-pkg-head': { display: 'flex', gap: '8px', alignItems: 'baseline' },
		'.cm-pkg-ok': { color: 'var(--c-success)', fontSize: '11.5px' },
		'.cm-pkg-missing': { color: 'var(--c-error)', fontSize: '11.5px' },
		'.cm-pkg-version': { color: 'var(--c-muted)', fontSize: '11.5px' },
		'.cm-pkg-desc': { color: 'var(--c-secondary-text)' },
		'.cm-pkg-links': { display: 'flex', gap: '12px' },
		'.cm-pkg-links a': { color: 'var(--c-primary-text)' }
	});

	function isTexLike(name: string): boolean {
		return /\.(tex|sty|cls|ltx|dtx|bib|bbx|cbx)$/i.test(name) || !name.includes('.');
	}

	function langExt(): Extension {
		if (!isTexLike(fileName)) return [];
		return [
			latex({
				autoCloseTags: prefs.closeBrackets,
				enableLinting: prefs.codeCheck,
				enableTooltips: true,
				// Its own autocompletion() overrides every other source; the
				// LaTeX source is also registered as language data, so a plain
				// autocompletion() offers it together with \cite / \ref and
				// package names.
				enableAutocomplete: false,
				autoCloseBrackets: false
			}),
			prefs.autoComplete ? autocompletion({ activateOnTyping: true, icons: true }) : []
		];
	}

	const fontTheme = () => EditorView.theme({ '&': { fontSize: `${prefs.fontSize}px` } });

	onMount(() => {
		if (!host) return;
		appliedContent = content;
		const startState = EditorState.create({
			doc: content,
			extensions: [
				EditorView.contentAttributes.of({ 'aria-label': `Source of ${fileName}` }),
				lineNumbers(),
				foldGutter({ markerDOM: (open) => {
					const s = document.createElement('span');
					s.className = 'fold-marker';
					s.textContent = open ? '▾' : '▸';
					return s;
				} }),
				highlightSpecialChars(),
				highlightActiveLine(),
				highlightActiveLineGutter(),
				highlightSelectionMatches(),
				drawSelection(),
				dropCursor(),
				rectangularSelection(),
				crosshairCursor(),
				indentOnInput(),
				history(),
				bracketMatching(),
				search({ top: true }),
				syntaxHighlighting(highlight),
				chrome,
				langConf.of(langExt()),
				wrapConf.of(prefs.lineWrapping ? EditorView.lineWrapping : []),
				bracketConf.of(prefs.closeBrackets ? closeBrackets() : []),
				fontConf.of(fontTheme()),
				themeConf.of(themeExt()),
				roConf.of(roExt(readOnly)),
				markConf.of(markExt(highlights)),
				spellConf.of(/\.tex$/i.test(fileName) ? spellCheck(spellLanguage) : []),
				visualConf.of(/\.tex$/i.test(fileName) ? visualMode(visual) : []),
				/\.tex$/i.test(fileName) ? [refCompletion(() => refIndex()), richPaste()] : [],
				texConf.of(texExt(fileName, chktex)),
				EditorView.domEventHandlers({
					click: (e) => {
						const el = (e.target as HTMLElement | null)?.closest?.('[data-thread]');
						const id = el?.getAttribute('data-thread');
						if (id) onHighlightClick?.(id);
						return false;
					}
				}),
				keymap.of([
					{
						key: 'Mod-s',
						preventDefault: true,
						run: () => {
							onSave?.();
							return true;
						}
					},
					{
						key: 'Mod-Enter',
						preventDefault: true,
						run: () => {
							onCompile?.();
							return true;
						}
					},
					{ key: 'Mod-b', preventDefault: true, run: (v) => (wrap(v, '\\textbf{', '}'), true) },
					{ key: 'Mod-i', preventDefault: true, run: (v) => (wrap(v, '\\textit{', '}'), true) },
					{ key: 'Mod-/', preventDefault: true, run: (v) => (toggleComment(v), true) }
				]),
				keymap.of([
					...closeBracketsKeymap,
					...defaultKeymap,
					...searchKeymap,
					...historyKeymap,
					...foldKeymap,
					...completionKeymap,
					...lintKeymap,
					indentWithTab
				]),
				EditorView.updateListener.of((update) => {
					if (update.docChanged) {
						appliedContent = update.state.doc.toString();
						onChange?.(appliedContent);
					}
					if (update.selectionSet || update.docChanged) {
						const head = update.state.selection.main.head;
						const line = update.state.doc.lineAt(head);
						onCursor?.(line.number, head - line.from + 1);
					}
				}),
				...extraExtensions
			]
		});
		view = new EditorView({ state: startState, parent: host });
		onViewReady?.(view);
	});

	// Live-apply preference changes without remounting.
	$effect(() => {
		const wrapOn = prefs.lineWrapping;
		const brackets = prefs.closeBrackets;
		// Touch the reactive prefs that langExt()/fontTheme() read.
		void [prefs.fontSize, prefs.autoComplete, prefs.codeCheck, prefs.editorTheme, fileName];
		if (!view) return;
		view.dispatch({
			effects: [
				wrapConf.reconfigure(wrapOn ? EditorView.lineWrapping : []),
				bracketConf.reconfigure(brackets ? closeBrackets() : []),
				langConf.reconfigure(langExt()),
				fontConf.reconfigure(fontTheme()),
				themeConf.reconfigure(themeExt())
			]
		});
	});

	$effect(() => {
		const lang = spellLanguage;
		const vis = visual;
		const name = fileName;
		const check = chktex;
		if (!view) return;
		view.dispatch({
			effects: [
				spellConf.reconfigure(/\.tex$/i.test(name) ? spellCheck(lang) : []),
				visualConf.reconfigure(/\.tex$/i.test(name) ? visualMode(vis) : []),
				texConf.reconfigure(texExt(name, check))
			]
		});
	});

	$effect(() => {
		const ro = readOnly;
		const list = highlights;
		if (!view) return;
		view.dispatch({ effects: [roConf.reconfigure(roExt(ro)), markConf.reconfigure(markExt(list))] });
	});

	// Adopt externally supplied content (file switch / reload) without
	// clobbering in-progress typing: only dispatch when it differs from
	// what the editor already shows.
	// Never while bound to a shared (Yjs) document: it is the source of truth,
	// and an adopted copy would be merged into it, duplicating the text.
	$effect(() => {
		if (extraExtensions.length > 0) return;
		if (view && content !== appliedContent) {
			view.dispatch({
				changes: { from: 0, to: view.state.doc.length, insert: content }
			});
			appliedContent = content;
		}
	});

	onDestroy(() => {
		view?.destroy();
		view = undefined;
	});
</script>

<div class="editor-host" bind:this={host}></div>

<style>
	.editor-host {
		height: 100%;
		min-height: 0;
		overflow: hidden;
		text-align: left;
	}
	.editor-host :global(.cm-editor) {
		height: 100%;
	}
	.editor-host :global(.cm-editor.cm-focused) {
		outline: none;
	}
	.editor-host :global(.fold-marker) {
		display: inline-block;
		width: 12px;
		color: var(--c-muted);
		cursor: pointer;
	}
</style>
