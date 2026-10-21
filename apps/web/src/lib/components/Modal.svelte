<!-- Modal — dialog with scrim, focus trap, Escape/scrim to close. -->
<script lang="ts">
	import type { Snippet } from 'svelte';
	import Icon from './Icon.svelte';

	interface Props {
		open: boolean;
		title: string;
		onClose: () => void;
		children: Snippet;
		footer?: Snippet;
		width?: string;
		/** Remove body padding (for layouts that manage their own, e.g. settings). */
		flush?: boolean;
	}

	let { open, title, onClose, children, footer, width = '440px', flush = false }: Props = $props();

	let dialog = $state<HTMLDivElement | null>(null);
	let returnFocus: HTMLElement | null = null;

	$effect(() => {
		if (!open) return;
		returnFocus = document.activeElement as HTMLElement | null;
		queueMicrotask(() => {
			const first = dialog?.querySelector<HTMLElement>('[autofocus], input, select, textarea, button:not(.close)');
			(first ?? dialog)?.focus();
		});
		return () => returnFocus?.focus?.();
	});

	function trap(e: KeyboardEvent) {
		if (e.key === 'Escape') {
			e.stopPropagation();
			onClose();
			return;
		}
		if (e.key !== 'Tab' || !dialog) return;
		const els = [...dialog.querySelectorAll<HTMLElement>('button:not(:disabled), input, select, textarea, a[href], [tabindex="0"]')];
		if (els.length === 0) return;
		const first = els[0];
		const last = els[els.length - 1];
		if (e.shiftKey && document.activeElement === first) {
			e.preventDefault();
			last.focus();
		} else if (!e.shiftKey && document.activeElement === last) {
			e.preventDefault();
			first.focus();
		}
	}
</script>

<svelte:window
	onkeydown={(e) => {
		// Focus fell back to the page (e.g. the button pressed got disabled
		// while working): Escape still closes the dialog.
		if (open && e.key === 'Escape' && document.activeElement === document.body) {
			e.preventDefault();
			onClose();
		}
	}}
/>

{#if open}
	<div class="scrim" role="presentation" onpointerdown={(e) => e.target === e.currentTarget && onClose()}>
		<div
			class="dialog"
			role="dialog"
			aria-modal="true"
			aria-label={title}
			tabindex="-1"
			style:width={`min(${width}, calc(100vw - 2rem))`}
			bind:this={dialog}
			onkeydown={trap}
		>
			<header>
				<h2>{title}</h2>
				<button type="button" class="icon-btn close" aria-label="Close" onclick={onClose}><Icon name="x" /></button>
			</header>
			<div class="body" class:flush>
				{@render children()}
			</div>
			{#if footer}
				<footer>{@render footer()}</footer>
			{/if}
		</div>
	</div>
{/if}

<style>
	.scrim {
		position: fixed;
		inset: 0;
		z-index: var(--z-dialog);
		display: flex;
		align-items: flex-start;
		justify-content: center;
		padding: 10vh var(--space-4) var(--space-4);
		background: var(--c-scrim);
		animation: fade var(--duration-base) var(--ease-out);
	}
	.dialog {
		display: flex;
		flex-direction: column;
		max-height: 80vh;
		background: var(--c-panel);
		border: 1px solid var(--c-border);
		border-radius: var(--radius-xl);
		box-shadow: var(--shadow-lg);
		animation: rise var(--duration-base) var(--ease-out);
	}
	@keyframes fade {
		from {
			opacity: 0;
		}
	}
	@keyframes rise {
		from {
			opacity: 0;
			transform: translateY(8px) scale(0.99);
		}
	}
	header {
		display: flex;
		align-items: center;
		gap: var(--space-2);
		padding: var(--space-4) var(--space-4) var(--space-3) var(--space-5);
		border-bottom: 1px solid var(--c-border);
	}
	h2 {
		flex: 1;
		margin: 0;
		font-size: 1.25rem;
	}
	.body {
		padding: var(--space-5);
		overflow-y: auto;
	}
	.body.flush {
		padding: 0;
		display: flex;
		min-height: 0;
	}
	footer {
		display: flex;
		justify-content: flex-end;
		gap: var(--space-2);
		padding: var(--space-3) var(--space-5) var(--space-4);
		border-top: 1px solid var(--c-border);
	}
</style>
