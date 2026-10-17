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
	import { EditorState, type Extension } from '@codemirror/state';
	import {
		EditorView,
		keymap,
		lineNumbers,
		highlightActiveLine,
		highlightSpecialChars,
		drawSelection,
		dropCursor
	} from '@codemirror/view';
	import { defaultKeymap, history, historyKeymap } from '@codemirror/commands';
	import { bracketMatching, syntaxHighlighting, defaultHighlightStyle } from '@codemirror/language';

	interface Props {
		/** Document text. The editor adopts external changes (e.g. file switch). */
		content: string;
		/** Fired on every document change. */
		onChange?: (doc: string) => void;
		/** Fired on Ctrl/Cmd+S. */
		onSave?: () => void;
		/** Extra CodeMirror extensions (collab binding injects here). */
		extraExtensions?: Extension[];
		/** Called once the EditorView is created. */
		onViewReady?: (view: EditorView) => void;
	}

	let { content, onChange, onSave, extraExtensions = [], onViewReady }: Props = $props();

	let host = $state<HTMLDivElement | null>(null);
	let view: EditorView | undefined;
	let appliedContent = '';

	onMount(() => {
		if (!host) return;
		appliedContent = content;
		const startState = EditorState.create({
			doc: content,
			extensions: [
				lineNumbers(),
				highlightSpecialChars(),
				highlightActiveLine(),
				drawSelection(),
				dropCursor(),
				history(),
				bracketMatching(),
				syntaxHighlighting(defaultHighlightStyle, { fallback: true }),
				keymap.of([
					{
						key: 'Mod-s',
						preventDefault: true,
						run: () => {
							onSave?.();
							return true;
						}
					}
				]),
				keymap.of([...defaultKeymap, ...historyKeymap]),
				EditorView.lineWrapping,
				EditorView.updateListener.of((update) => {
					if (update.docChanged) {
						appliedContent = update.state.doc.toString();
						onChange?.(appliedContent);
					}
				}),
				...extraExtensions
			]
		});
		view = new EditorView({ state: startState, parent: host });
		onViewReady?.(view);
	});

	// Adopt externally supplied content (file switch / reload) without
	// clobbering in-progress typing: only dispatch when it differs from
	// what the editor already shows.
	$effect(() => {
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
		min-height: 420px;
		overflow: auto;
		text-align: left;
	}
	.editor-host :global(.cm-editor) {
		height: 100%;
		min-height: 60dvh;
		font-size: 15px;
	}
	@media (min-width: 1024px) {
		.editor-host,
		.editor-host :global(.cm-editor) {
			min-height: 420px;
		}
		.editor-host :global(.cm-editor) {
			font-size: 14px;
		}
	}
</style>
