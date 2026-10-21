<!--
	AiAssistPanel — writing help on the selected text: improve, fix grammar,
	shorten, expand, formal, simplify, translate, a custom instruction, or a
	question. The result is previewed and only enters the document when
	applied (as a tracked change when suggesting).
-->
<script lang="ts">
	import Icon from './Icon.svelte';
	import { ApiError, aiAssist, type AssistAction } from '$lib/api';

	interface Props {
		projectId: string;
		canWrite: boolean;
		/** The editor's current selection and some text around it. */
		getSelection: () => { text: string; context: string } | null;
		onReplace: (text: string) => void;
		onInsert: (text: string) => void;
		onClose: () => void;
		onSessionError: (e: unknown) => boolean;
	}

	let { projectId, canWrite, getSelection, onReplace, onInsert, onClose, onSessionError }: Props = $props();

	const ACTIONS: [AssistAction, string][] = [
		['improve', 'Improve'],
		['grammar', 'Fix grammar'],
		['shorten', 'Shorten'],
		['expand', 'Expand'],
		['formal', 'More formal'],
		['simplify', 'Simplify'],
		['translate_en', 'To English'],
		['translate_id', 'Ke Indonesia']
	];

	let instruction = $state('');
	let busy = $state(false);
	let error = $state<string | null>(null);
	let result = $state<{ text: string; replaces: boolean; source: string } | null>(null);

	async function run(action: AssistAction) {
		const sel = getSelection();
		if (!sel || !sel.text.trim()) {
			error = 'Select some text in the editor first.';
			return;
		}
		busy = true;
		error = null;
		try {
			const r = await aiAssist(projectId, {
				action,
				text: sel.text,
				instruction: action === 'custom' || action === 'ask' ? instruction.trim() : undefined,
				context: sel.context,
				language: navigator.language || 'en'
			});
			result = { text: r.text, replaces: r.replaces_selection, source: sel.text };
		} catch (e) {
			if (!onSessionError(e)) error = e instanceof ApiError ? `${e.message}${e.code ? ` (${e.code})` : ''}` : String(e);
		} finally {
			busy = false;
		}
	}
</script>

<div class="panel">
	<div class="head">
		<span class="title">AI assistant</span>
		<button class="icon-btn" aria-label="Close AI assistant" onclick={onClose}><Icon name="x" /></button>
	</div>
	<div class="body">
		<p class="muted">Acts on the text selected in the editor.</p>
		<div class="actions">
			{#each ACTIONS as [id, label] (id)}
				<button class="btn" disabled={busy} onclick={() => void run(id)}>{label}</button>
			{/each}
		</div>
		<form
			class="custom"
			onsubmit={(e) => {
				e.preventDefault();
				void run('custom');
			}}
		>
			<label class="sr-only" for="ai-instruction">Instruction or question</label>
			<textarea id="ai-instruction" class="field" rows="2" bind:value={instruction} placeholder="Instruction or question"></textarea>
			<div class="row">
				<button class="btn primary" type="submit" disabled={busy || !instruction.trim()}>Rewrite</button>
				<button class="btn" type="button" disabled={busy || !instruction.trim()} onclick={() => void run('ask')}>Ask</button>
			</div>
		</form>
		{#if busy}<p class="muted" role="status">Thinking…</p>{/if}
		{#if error}<p class="err" role="alert">{error}</p>{/if}
		{#if result}
			<div class="result" aria-label="AI result">
				<pre data-testid="ai-result">{result.text}</pre>
				{#if result.replaces && canWrite}
					<div class="row">
						<button class="btn primary" onclick={() => { onReplace(result!.text); result = null; }}>Replace selection</button>
						<button class="btn" onclick={() => { onInsert(result!.text); result = null; }}>Insert below</button>
					</div>
				{/if}
				<button class="btn ghost" onclick={() => void navigator.clipboard?.writeText(result?.text ?? '')}>Copy</button>
			</div>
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
		justify-content: space-between;
		padding: 8px 10px;
		border-bottom: 1px solid var(--c-border);
	}
	.title {
		font-weight: 600;
	}
	.body {
		padding: 10px;
		display: grid;
		gap: 10px;
		overflow: auto;
	}
	.actions {
		display: flex;
		flex-wrap: wrap;
		gap: 6px;
	}
	.actions .btn {
		font-size: 12px;
		height: 28px;
	}
	.custom {
		display: grid;
		gap: 6px;
	}
	.custom textarea {
		width: 100%;
		resize: vertical;
	}
	.row {
		display: flex;
		gap: 6px;
		flex-wrap: wrap;
	}
	.result {
		display: grid;
		gap: 6px;
		border: 1px solid var(--c-border);
		border-left: 3px solid var(--c-accent);
		border-radius: 8px;
		padding: 8px;
	}
	pre {
		margin: 0;
		white-space: pre-wrap;
		font: 12.5px var(--font-mono);
		max-height: 40vh;
		overflow: auto;
	}
	.muted {
		color: var(--c-muted);
		margin: 0;
		font-size: 12px;
	}
	.err {
		color: var(--c-error);
		margin: 0;
	}
</style>
