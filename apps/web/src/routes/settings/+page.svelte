<script lang="ts">
	import { onMount } from 'svelte';
	import { goto } from '$app/navigation';
	import {
		githubOauthStatus,
		githubAppManifest,
		githubOauthUrl,
		type GithubOauthStatus
	} from '$lib/api';
	import { getToken } from '$lib/auth';

	let status = $state<GithubOauthStatus | null>(null);
	let loading = $state(true);
	let error = $state<string | null>(null);
	let busy = $state(false);

	onMount(async () => {
		if (!getToken()) {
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

	async function signInWithGithub() {
		busy = true;
		error = null;
		try {
			const { url } = await githubOauthUrl();
			window.location.href = url;
		} catch (e) {
			error = e instanceof Error ? e.message : 'Could not start GitHub sign-in';
			busy = false;
		}
	}
</script>

<svelte:head>
	<title>Settings — ThoTeX</title>
</svelte:head>

<div class="settings">
	<header class="topbar">
		<a href="/projects" class="brand" title="All projects"> <span class="mark">T</span> </a>
		<h1>Settings</h1>
	</header>

	<main>
		<section class="card">
			<h2>GitHub</h2>

			{#if loading}
				<p class="muted">Checking GitHub status…</p>
			{:else if error && !status}
				<p class="error">{error}</p>
			{:else if status}
				{#if !status.configured}
					<p class="muted">
						Connect ThoTeX to GitHub to push and pull projects without
						tokens or SSH keys — just sign in with GitHub, like Overleaf.
					</p>
					{#if status.can_setup}
						<p class="muted">
							As server administrator you can create the GitHub App with
							one click. GitHub will ask you to confirm, then you're done.
						</p>
						<button class="btn primary" disabled={busy} onclick={setupGithubApp}>
							{busy ? 'Opening GitHub…' : 'Set up GitHub App'}
						</button>
					{:else}
						<p class="muted">Ask your server administrator to set up the GitHub App first.</p>
					{/if}
				{:else}
					<p class="muted">
						GitHub is connected on this server. Sign in with your GitHub
						account to push and pull — no tokens or SSH keys needed.
					</p>
					<button class="btn primary" disabled={busy} onclick={signInWithGithub}>
						{busy ? 'Redirecting…' : 'Sign in with GitHub'}
					</button>
					{#if status.install_url}
						<p class="muted small">
							<a href={status.install_url} target="_blank" rel="noreferrer">
								Choose which repositories ThoTeX may access
							</a>
						</p>
					{/if}
				{/if}
				{#if error}
					<p class="error">{error}</p>
				{/if}
			{/if}
		</section>

		<a class="back" href="/projects">← All projects</a>
	</main>
</div>

<style>
	.settings {
		min-height: 100dvh;
		background: var(--bg, #f7f5f0);
		color: var(--fg, #1c1a17);
	}
	.topbar {
		display: flex;
		align-items: center;
		gap: 0.75rem;
		padding: 0.75rem 1rem;
		border-bottom: 1px solid var(--border, #e5e0d5);
	}
	.topbar h1 {
		font-size: 1.1rem;
		margin: 0;
	}
	.brand {
		text-decoration: none;
	}
	.mark {
		display: inline-flex;
		align-items: center;
		justify-content: center;
		width: 2rem;
		height: 2rem;
		border-radius: 0.5rem;
		background: var(--accent, #4f46e5);
		color: #fff;
		font-weight: 700;
	}
	main {
		max-width: 42rem;
		margin: 0 auto;
		padding: 1.5rem 1rem 3rem;
	}
	.card {
		background: var(--card, #fff);
		border: 1px solid var(--border, #e5e0d5);
		border-radius: 0.75rem;
		padding: 1.25rem;
	}
	.card h2 {
		margin: 0 0 0.5rem;
		font-size: 1.05rem;
	}
	.muted {
		color: var(--muted, #6b655c);
		line-height: 1.5;
	}
	.small {
		font-size: 0.85rem;
	}
	.error {
		color: #b3261e;
	}
	.btn {
		display: inline-flex;
		align-items: center;
		justify-content: center;
		min-height: 44px;
		padding: 0.6rem 1.25rem;
		border-radius: 0.5rem;
		border: 1px solid transparent;
		font: inherit;
		cursor: pointer;
		margin-top: 0.5rem;
	}
	.btn.primary {
		background: var(--accent, #4f46e5);
		color: #fff;
	}
	.btn:disabled {
		opacity: 0.6;
		cursor: default;
	}
	.back {
		display: inline-block;
		margin-top: 1rem;
		color: var(--muted, #6b655c);
		text-decoration: none;
	}
</style>
