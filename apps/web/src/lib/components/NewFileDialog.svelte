<!-- NewFileDialog — modal to enter a validated project-relative path (new / rename / duplicate). -->
<script lang="ts">
	import { validatePath } from '$lib/paths';
	import Modal from './Modal.svelte';

	interface Props {
		open: boolean;
		onCreate: (path: string) => void;
		onClose: () => void;
		title?: string;
		confirmLabel?: string;
		/** Pre-filled value (e.g. "chapters/" or the current name when renaming). */
		initial?: string;
		/** Paths that already exist (to warn before overwriting). */
		existing?: string[];
		/** Field label. */
		label?: string;
	}

	let { open, onCreate, onClose, title = 'New file', confirmLabel = 'Create', initial = '', existing = [], label = 'File path' }: Props = $props();

	let value = $state('');
	let error = $state<string | null>(null);
	let input = $state<HTMLInputElement | null>(null);

	$effect(() => {
		if (open) {
			value = initial;
			error = null;
			setTimeout(() => {
				if (!input) return;
				input.focus();
				// Select the base name (not the folder or extension), like Overleaf.
				const slash = value.lastIndexOf('/') + 1;
				const dot = value.lastIndexOf('.');
				input.setSelectionRange(slash, dot > slash ? dot : value.length);
			}, 0);
		}
	});

	function submit() {
		const err = validatePath(value);
		if (err) {
			error = err;
			return;
		}
		const p = value.trim();
		if (existing.includes(p) && p !== initial) {
			error = 'A file with this path already exists.';
			return;
		}
		onCreate(p);
	}
</script>

<Modal {open} {title} {onClose} width="420px">
	<form
		onsubmit={(e) => {
			e.preventDefault();
			submit();
		}}
	>
		<label for="path-input">{label}</label>
		<input id="path-input" class="field mono" bind:this={input} bind:value placeholder="chapters/intro.tex" autocomplete="off" spellcheck="false" />
		<p class="help">Relative to the project root. Folders are created automatically.</p>
		{#if error}
			<p class="error" role="alert">{error}</p>
		{/if}
	</form>
	{#snippet footer()}
		<button class="btn" onclick={onClose}>Cancel</button>
		<button class="btn primary" onclick={submit}>{confirmLabel}</button>
	{/snippet}
</Modal>

<style>
	label {
		display: block;
		margin-bottom: var(--space-2);
		font-size: 13px;
		font-weight: 500;
	}
	.help {
		margin: var(--space-2) 0 0;
		font-size: 12px;
		color: var(--c-muted);
	}
	.error {
		margin: var(--space-2) 0 0;
		font-size: 13px;
		color: var(--c-error);
	}
</style>
