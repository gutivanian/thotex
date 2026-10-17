<script lang="ts">
	import { onMount } from 'svelte';
	import { goto } from '$app/navigation';
	import { clearSession, getEmail } from '$lib/auth';
	import { ApiError, listProjects, createProject } from '$lib/api';
	import type { Project } from '$lib/types';

	let projects = $state<Project[]>([]);
	let loading = $state(true);
	let error = $state<string | null>(null);
	let newName = $state('');
	let creating = $state(false);
	const email = getEmail();

	function sessionExpired(e: unknown): boolean {
		if (e instanceof ApiError && e.status === 401) {
			clearSession();
			goto('/login');
			return true;
		}
		return false;
	}

	function errMsg(e: unknown): string {
		return e instanceof ApiError
			? `${e.message}${e.code ? ` (${e.code})` : ''}`
			: e instanceof Error
				? e.message
				: String(e);
	}

	async function load() {
		loading = true;
		error = null;
		try {
			projects = await listProjects();
		} catch (e) {
			if (!sessionExpired(e)) error = errMsg(e);
		} finally {
			loading = false;
		}
	}

	async function create() {
		const name = newName.trim();
		if (!name) {
			error = 'Project name is required.';
			return;
		}
		creating = true;
		error = null;
		try {
			const p = await createProject(name);
			goto(`/projects/${encodeURIComponent(p.id)}`);
		} catch (e) {
			if (!sessionExpired(e)) error = errMsg(e);
		} finally {
			creating = false;
		}
	}

	function logout() {
		clearSession();
		goto('/login');
	}

	onMount(load);
</script>

<svelte:head>
	<title>ThoTeX — Projects</title>
</svelte:head>

<main>
	<header>
		<h1>ThoTeX</h1>
		<span class="user">{email}</span>
		<button onclick={logout}>Sign out</button>
	</header>

	<section class="panel">
		<h2>Projects</h2>
		{#if loading}
			<p>Loading…</p>
		{:else if error}
			<p class="error">{error}</p>
			<button onclick={load}>Retry</button>
		{:else if projects.length === 0}
			<p class="hint">No projects yet — create your first one below.</p>
		{:else}
			<ul>
				{#each projects as p (p.id)}
					<li>
						<a href={`/projects/${encodeURIComponent(p.id)}`}>{p.name}</a>
					</li>
				{/each}
			</ul>
		{/if}
	</section>

	<section class="panel">
		<h2>New project</h2>
		<form
			class="inline"
			onsubmit={(e) => {
				e.preventDefault();
				void create();
			}}
		>
			<input type="text" bind:value={newName} placeholder="My thesis" aria-label="Project name" />
			<button type="submit" disabled={creating}>{creating ? 'Creating…' : 'Create'}</button>
		</form>
	</section>
</main>

<style>
	main {
		font-family: system-ui, sans-serif;
		max-width: 720px;
		margin: 0 auto;
		padding: 1rem;
	}
	@media (min-width: 640px) {
		main {
			padding: 1.5rem;
		}
	}
	header {
		display: flex;
		align-items: center;
		gap: 1rem;
		margin-bottom: 1.5rem;
	}
	h1 {
		margin: 0;
		font-size: 1.4rem;
	}
	.user {
		margin-left: auto;
		color: var(--color-text-muted);
		font-size: 0.85rem;
	}
	.panel {
		border: 1px solid var(--color-border);
		border-radius: var(--radius-lg);
		padding: 1rem;
		margin-bottom: 1rem;
		background: var(--color-surface);
		box-shadow: var(--shadow-sm);
	}
	h2 {
		margin: 0 0 0.75rem;
		font-size: 1.05rem;
	}
	ul {
		list-style: none;
		padding: 0;
		margin: 0;
	}
	li {
		padding: 0.4rem 0;
		border-bottom: 1px solid var(--color-bg-subtle);
	}
	li:last-child {
		border-bottom: none;
	}
	a {
		color: var(--color-info);
		text-decoration: none;
		font-weight: 500;
	}
	a:hover {
		text-decoration: underline;
	}
	.inline {
		display: flex;
		gap: 0.5rem;
		flex-wrap: wrap;
	}
	.inline input {
		flex: 1;
		min-width: min(200px, 100%);
		padding: 0.5rem;
		font-size: 0.95rem;
		border: 1px solid var(--color-border);
		border-radius: 6px;
	}
	@media (pointer: coarse) {
		.inline button {
			min-height: 44px;
		}
		li a {
			display: block;
			padding: 0.6rem 0;
		}
	}
	button {
		padding: 0.5rem 1rem;
		cursor: pointer;
		border-radius: 6px;
		border: 1px solid var(--color-border);
		background: var(--color-surface);
	}
	button:not(:disabled):hover {
		background: var(--color-bg-subtle);
		border-color: var(--color-border-strong);
	}
	button:disabled {
		opacity: 0.6;
		cursor: default;
	}
	.error {
		color: var(--color-danger);
	}
	.hint {
		color: var(--color-text-muted);
	}
</style>
