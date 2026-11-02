<!--
	Settings — the user's own GitHub connection ("Continue with GitHub",
	repositories, disconnect). The operator also registers the platform's
	GitHub App here once (GitHub's manifest flow); everyone else only ever
	sees the sign-in.
-->
<script lang="ts">
	import { onMount } from 'svelte';
	import { goto } from '$app/navigation';
	import { githubOauthStatus, githubAppManifest, type GithubOauthStatus } from '$lib/api';
	import { getToken } from '$lib/auth';
	import GithubToken from '$lib/components/GithubToken.svelte';
	import Icon from '$lib/components/Icon.svelte';

	let status = $state<GithubOauthStatus | null>(null);
	let loading = $state(true);
	let error = $state<string | null>(null);
	let busy = $state(false);

	onMount(async () => {
		if (!getToken()) {
			try {
				sessionStorage.setItem('thotex_after_login', '/settings');
			} catch {
				/* ignore */
			}
			goto('/login');
			return;
		}
		try {
			status = await githubOauthStatus();
		} catch (e) {
			error = e instanceof Error ? e.message : 'Could not load GitHub status';
		} finally {
			loading = false;
		}
	});

	async function setupGithubApp() {
		busy = true;
		error = null;
		try {
			const { action, manifest } = await githubAppManifest();
			// GitHub sends the operator back here after the app is installed.
			try {
				sessionStorage.setItem('thotex_github_return', '/settings');
			} catch {
				/* ignore */
			}
			// Submit the manifest to GitHub via a form POST (manifest flow).
			const form = document.createElement('form');
			form.method = 'POST';
			form.action = action;
			const input = document.createElement('input');
			input.type = 'hidden';
			input.name = 'manifest';
			input.value = manifest;
			form.appendChild(input);
			document.body.appendChild(form);
			form.submit();
		} catch (e) {
			error = e instanceof Error ? e.message : 'Setup failed';
			busy = false;
		}
	}
</script>

<svelte:head>
	<title>Settings — ThoTeX</title>
</svelte:head>

<div class="settings">
	<header class="topbar">
		<a href="/projects" class="brand" title="All projects" aria-label="All projects"><span class="mark" aria-hidden="true">T</span></a>
		<h1>Settings</h1>
	</header>

	<main>
		<section class="card" aria-labelledby="gh-title">
			<h2 id="gh-title"><Icon name="git-branch" size={18} /> GitHub</h2>
			{#if loading}
				<p class="muted">Loading…</p>
			{:else if status && !status.configured && status.can_setup}
				<button class="btn primary" disabled={busy} onclick={setupGithubApp}>
					{busy ? 'Opening GitHub…' : 'Set up GitHub App'}
				</button>
			{:else}
				<GithubToken />
			{/if}
			{#if error}<p class="error" role="alert">{error}</p>{/if}
		</section>

		<a class="back" href="/projects"><Icon name="arrow-left" size={14} /> All projects</a>
	</main>
</div>

<style>
	.settings {
		min-height: 100vh;
		min-height: 100dvh;
		background: var(--c-bg);
		color: var(--c-fg);
	}
	.topbar {
		display: flex;
		align-items: center;
		gap: var(--space-3);
		padding: var(--space-3) var(--space-4);
		border-bottom: 1px solid var(--c-border);
		background: var(--c-surface);
	}
	.topbar h1 {
		margin: 0;
		font-family: var(--font-display);
		font-size: 1.15rem;
		font-weight: 600;
	}
	.brand {
		text-decoration: none;
	}
	.mark {
		display: grid;
		place-items: center;
		width: 32px;
		height: 32px;
		border-radius: 8px;
		background: var(--c-primary-solid);
		color: var(--c-primary-fg);
		font-family: var(--font-display);
		font-weight: 700;
		font-size: 19px;
		box-shadow: inset 0 -3px 0 var(--c-accent-solid);
	}
	main {
		max-width: 42rem;
		margin: 0 auto;
		padding: var(--space-6) var(--space-4) 3rem;
	}
	.card {
		display: grid;
		gap: var(--space-3);
		background: var(--c-panel);
		border: 1px solid var(--c-border);
		border-radius: var(--radius-lg);
		padding: var(--space-4) var(--space-5, 1.25rem);
	}
	.card h2 {
		display: flex;
		align-items: center;
		gap: 8px;
		margin: 0;
		font-family: var(--font-display);
		font-size: 1.05rem;
		font-weight: 600;
	}
	.card .btn {
		justify-self: start;
	}
	.muted {
		margin: 0;
		color: var(--c-muted);
	}
	.error {
		margin: 0;
		color: var(--c-error);
	}
	.back {
		display: inline-flex;
		align-items: center;
		gap: 6px;
		margin-top: var(--space-4);
		color: var(--c-muted);
		text-decoration: none;
		font-size: 14px;
	}
	.back:hover {
		color: var(--c-fg);
	}
</style>
