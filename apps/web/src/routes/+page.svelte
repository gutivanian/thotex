<script lang="ts">
	import { onMount } from 'svelte';
	import { goto } from '$app/navigation';
	import { getToken } from '$lib/auth';

	onMount(() => {
		goto(getToken() ? '/projects' : '/login', { replaceState: true });
	});
</script>

<svelte:head>
	<title>ThoTeX</title>
</svelte:head>

<div class="boot" aria-busy="true">
	<span class="mark" aria-hidden="true">T</span>
	<span class="sr-only">Loading ThoTeX…</span>
</div>

<style>
	.boot {
		min-height: 100vh;
		min-height: 100dvh;
		display: grid;
		place-items: center;
	}
	.mark {
		display: grid;
		place-items: center;
		width: 40px;
		height: 40px;
		border-radius: 10px;
		background: var(--c-primary-solid);
		color: var(--c-primary-fg);
		font-family: var(--font-display);
		font-weight: 700;
		font-size: 24px;
		box-shadow: inset 0 -4px 0 var(--c-accent-solid);
		animation: breathe 1.2s ease-in-out infinite alternate;
	}
	@keyframes breathe {
		to {
			opacity: 0.5;
		}
	}
</style>
