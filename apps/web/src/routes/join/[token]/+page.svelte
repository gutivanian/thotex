<script lang="ts">
	import markUrl from '$lib/assets/brand/mark.webp';
	import { onMount } from 'svelte';
	import { page } from '$app/stores';
	import { goto } from '$app/navigation';
	import { clearSession, getToken } from '$lib/auth';
	import { ApiError, joinShareLink } from '$lib/api';
	import Icon from '$lib/components/Icon.svelte';

	let error = $state<string | null>(null);

	onMount(async () => {
		const token = $page.params.token ?? '';
		if (!getToken()) {
			// Come back here after signing in.
			try {
				sessionStorage.setItem('thotex_after_login', `/join/${token}`);
			} catch {
				/* ignore */
			}
			goto('/login', { replaceState: true });
			return;
		}
		try {
			const r = await joinShareLink(token);
			goto(`/projects/${encodeURIComponent(r.project_id)}`, { replaceState: true });
		} catch (e) {
			if (e instanceof ApiError && e.status === 401) {
				// Expired session: sign in again, then come back to this link.
				clearSession();
				try {
					sessionStorage.setItem('thotex_after_login', `/join/${token}`);
				} catch {
					/* ignore */
				}
				goto('/login', { replaceState: true });
				return;
			}
			error = e instanceof ApiError ? e.message : e instanceof Error ? e.message : String(e);
		}
	});
</script>

<svelte:head>
	<title>Joining project — ThoTeX</title>
</svelte:head>

<div class="wrap">
	{#if error}
		<Icon name="alert-circle" size={30} />
		<h1>Can’t open this link</h1>
		<p>{error}</p>
		<a class="btn primary" href="/projects">Go to your projects</a>
	{:else}
		<img class="mark" src={markUrl} alt="" aria-hidden="true" />
		<p>Joining project…</p>
	{/if}
</div>

<style>
	.wrap {
		min-height: 100vh;
		min-height: 100dvh;
		display: flex;
		flex-direction: column;
		align-items: center;
		justify-content: center;
		gap: var(--space-3);
		padding: var(--space-6);
		text-align: center;
		color: var(--c-muted);
	}
	h1 {
		margin: 0;
		color: var(--c-fg);
		font-size: 1.8rem;
	}
	p {
		margin: 0;
		max-width: 44ch;
	}
	.mark {
		display: block;
		width: 40px;
		height: 40px;
		border-radius: 10px;
	}
</style>
