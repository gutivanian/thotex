<!-- Toasts — renders the global toast queue (bottom-centre, polite live region). -->
<script lang="ts">
	import { toasts, dismissToast } from '$lib/toast.svelte';
	import Icon from './Icon.svelte';
</script>

<div class="toasts" role="status" aria-live="polite">
	{#each toasts as t (t.id)}
		<div class={`toast ${t.kind}`}>
			<Icon name={t.kind === 'error' ? 'alert-circle' : t.kind === 'success' ? 'check' : 'info'} />
			<span>{t.message}</span>
			{#if t.action}
				{@const a = t.action}
				<button class="act" onclick={() => (dismissToast(t.id), a.run())}>{a.label}</button>
			{/if}
			<button class="icon-btn" aria-label="Dismiss" onclick={() => dismissToast(t.id)}><Icon name="x" size={14} /></button>
		</div>
	{/each}
</div>

<style>
	.toasts {
		position: fixed;
		left: 50%;
		bottom: calc(var(--space-6) + env(safe-area-inset-bottom));
		transform: translateX(-50%);
		z-index: var(--z-toast);
		display: flex;
		flex-direction: column;
		gap: var(--space-2);
		width: min(440px, calc(100vw - 2rem));
		pointer-events: none;
	}
	.toast {
		pointer-events: auto;
		display: flex;
		align-items: center;
		gap: var(--space-2);
		padding: var(--space-2) var(--space-2) var(--space-2) var(--space-3);
		border-radius: var(--radius-lg);
		background: var(--c-fg);
		color: var(--c-bg);
		box-shadow: var(--shadow-lg);
		font-size: 13px;
		animation: in var(--duration-base) var(--ease-out);
	}
	.toast span {
		flex: 1;
	}
	.toast.error {
		background: var(--c-error-soft);
		color: var(--c-error);
		border: 1px solid var(--c-error);
	}
	.toast.success :global(.icon) {
		color: var(--c-success-soft);
	}
	.toast .act {
		padding: 3px 10px;
		border: 1px solid currentColor;
		border-radius: var(--radius-md);
		background: transparent;
		color: inherit;
		font: inherit;
		font-weight: 600;
		cursor: pointer;
	}
	.toast .icon-btn {
		color: inherit;
		width: 26px;
		height: 26px;
	}
	@keyframes in {
		from {
			opacity: 0;
			transform: translateY(8px);
		}
	}
</style>
