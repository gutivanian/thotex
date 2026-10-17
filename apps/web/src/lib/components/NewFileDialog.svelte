<!-- NewFileDialog — inline modal to create a file at a validated relative path. -->
<script lang="ts">
	import { validatePath } from '$lib/paths';

	interface Props {
		open: boolean;
		onCreate: (path: string) => void;
		onClose: () => void;
	}

	let { open, onCreate, onClose }: Props = $props();

	let value = $state('');
	let error = $state<string | null>(null);
	let input = $state<HTMLInputElement | null>(null);

	$effect(() => {
		if (open) {
			value = '';
			error = null;
			setTimeout(() => input?.focus(), 0);
		}
	});

	function submit() {
		const err = validatePath(value);
		if (err) {
			error = err;
			return;
		}
		onCreate(value.trim());
	}
</script>

{#if open}
	<div
		class="overlay"
		role="presentation"
		onclick={onClose}
		onkeydown={(e) => {
			if (e.key === 'Escape') onClose();
		}}
	>
		<div
			class="dialog"
			role="dialog"
			tabindex="-1"
			aria-modal="true"
			aria-label="New file"
			onclick={(e) => e.stopPropagation()}
			onkeydown={(e) => e.stopPropagation()}
		>
			<h3>New file</h3>
			<label>
				Path (relative, e.g. <span class="mono">chapters/intro.tex</span>)
				<input
					bind:this={input}
					bind:value
					placeholder="main.tex"
					onkeydown={(e) => {
						if (e.key === 'Enter') submit();
					}}
				/>
			</label>
			{#if error}
				<p class="error">{error}</p>
			{/if}
			<div class="actions">
				<button onclick={onClose}>Cancel</button>
				<button class="primary" onclick={submit}>Create</button>
			</div>
		</div>
	</div>
{/if}

<style>
	.overlay {
		position: fixed;
		inset: 0;
		background: rgba(0, 0, 0, 0.35);
		display: flex;
		align-items: center;
		justify-content: center;
		z-index: 50;
	}
	.dialog {
		background: var(--color-surface);
		border-radius: var(--radius-lg);
		padding: 1.25rem;
		width: min(340px, calc(100vw - 3rem));
		box-sizing: border-box;
		box-shadow: var(--shadow-lg);
	}
	h3 {
		margin: 0 0 0.75rem;
	}
	label {
		display: block;
		font-size: 0.85rem;
		color: var(--color-text-muted);
	}
	input {
		display: block;
		width: 100%;
		margin-top: 0.4rem;
		padding: 0.5rem;
		font-size: 0.95rem;
		font-family: monospace;
		box-sizing: border-box;
	}
	.mono {
		font-family: monospace;
	}
	.error {
		color: var(--color-danger);
		font-size: 0.85rem;
		margin: 0.5rem 0 0;
	}
	.actions {
		display: flex;
		justify-content: flex-end;
		gap: 0.5rem;
		margin-top: 1rem;
	}
	button {
		padding: 0.45rem 1rem;
		cursor: pointer;
	}
	.primary {
		font-weight: 600;
	}
</style>
