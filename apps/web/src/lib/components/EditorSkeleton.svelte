<!--
	EditorSkeleton — shown instead of the editor until the document is really
	there (file loading, live document syncing), so an empty editor is never
	mistaken for an empty file.
-->
<script lang="ts">
	interface Props {
		label?: string;
	}

	let { label = 'Loading…' }: Props = $props();

	// Line widths that look like LaTeX source (preamble, blank, paragraphs).
	const LINES = [38, 52, 46, 0, 30, 64, 88, 82, 91, 57, 0, 41, 86, 79, 93, 68, 0, 35, 72, 61];
</script>

<div class="skel" role="status" aria-live="polite" aria-busy="true">
	<span class="sr-only">{label}</span>
	<div class="gutter" aria-hidden="true">
		{#each LINES as _, i (i)}<span class="num"></span>{/each}
	</div>
	<div class="lines" aria-hidden="true">
		{#each LINES as w, i (i)}
			<span class="line" style:width={`${w}%`} style:animation-delay={`${(i % 6) * 80}ms`}></span>
		{/each}
	</div>
	<div class="badge" aria-hidden="true"><span class="spinner"></span>{label}</div>
</div>

<style>
	.skel {
		position: relative;
		display: flex;
		height: 100%;
		min-height: 0;
		overflow: hidden;
		background: var(--ed-bg, var(--c-panel));
	}
	.gutter {
		display: flex;
		flex-direction: column;
		align-items: flex-end;
		gap: 0;
		width: 44px;
		padding: 8px 10px 0 0;
		border-right: 1px solid var(--ed-border, var(--c-border));
		flex-shrink: 0;
	}
	.num {
		width: 12px;
		height: 8px;
		margin: 7px 0;
		border-radius: 3px;
		background: var(--c-raised);
		opacity: 0.7;
	}
	.lines {
		flex: 1;
		display: flex;
		flex-direction: column;
		padding: 8px 16px 0;
		min-width: 0;
	}
	.line {
		height: 10px;
		margin: 6px 0;
		border-radius: 4px;
		background: linear-gradient(90deg, var(--c-raised) 0%, var(--c-border) 50%, var(--c-raised) 100%);
		background-size: 200% 100%;
		animation: shimmer 1.4s ease-in-out infinite;
		max-width: 680px;
	}
	.badge {
		position: absolute;
		top: 12px;
		right: 16px;
		display: inline-flex;
		align-items: center;
		gap: 8px;
		padding: 5px 10px;
		border: 1px solid var(--c-border);
		border-radius: 999px;
		background: var(--c-surface);
		color: var(--c-muted);
		font-size: 12px;
	}
	.spinner {
		width: 12px;
		height: 12px;
		border: 2px solid var(--c-border);
		border-top-color: var(--c-primary);
		border-radius: 50%;
		animation: spin 0.8s linear infinite;
	}
	@keyframes shimmer {
		from {
			background-position: 100% 0;
		}
		to {
			background-position: -100% 0;
		}
	}
	@keyframes spin {
		to {
			transform: rotate(360deg);
		}
	}
	@media (prefers-reduced-motion: reduce) {
		.line,
		.spinner {
			animation: none;
		}
	}
</style>
