<script lang="ts">
	import { onMount } from 'svelte';
	import { goto } from '$app/navigation';
	import { getToken, setSession } from '$lib/auth';
	import { ApiError, login, register } from '$lib/api';

	let mode = $state<'login' | 'register'>('login');
	let email = $state('');
	let password = $state('');
	let displayName = $state('');
	let busy = $state(false);
	let error = $state<string | null>(null);

	onMount(() => {
		if (getToken()) goto('/projects', { replaceState: true });
	});

	async function submit() {
		error = null;
		const em = email.trim();
		if (!em || !password) {
			error = 'Email and password are required.';
			return;
		}
		busy = true;
		try {
			const res =
				mode === 'login'
					? await login(em, password)
					: await register(em, password, displayName.trim() || em.split('@')[0] || em);
			let token = res.token;
			if (!token) {
				// Some backends return only {user_id} on register — fall back to login.
				try {
					token = (await login(em, password)).token;
				} catch {
					token = undefined;
				}
			}
			if (!token) {
				error = 'Account created, but the server did not return a session token. Please sign in.';
				mode = 'login';
				return;
			}
			setSession(token, em);
			goto('/projects');
		} catch (e) {
			error =
				e instanceof ApiError
					? `${e.message}${e.code ? ` (${e.code})` : ''}`
					: e instanceof Error
						? e.message
						: String(e);
		} finally {
			busy = false;
		}
	}
</script>

<svelte:head>
	<title>ThoTeX — Sign in</title>
</svelte:head>

<main>
	<div class="card">
		<h1>ThoTeX</h1>
		<div class="tabs" role="tablist">
			<button
				role="tab"
				aria-selected={mode === 'login'}
				class:active={mode === 'login'}
				onclick={() => {
					mode = 'login';
					error = null;
				}}>Sign in</button
			>
			<button
				role="tab"
				aria-selected={mode === 'register'}
				class:active={mode === 'register'}
				onclick={() => {
					mode = 'register';
					error = null;
				}}>Register</button
			>
		</div>
		<form
			onsubmit={(e) => {
				e.preventDefault();
				void submit();
			}}
		>
			{#if mode === 'register'}
				<label>
					Display name
					<input type="text" bind:value={displayName} autocomplete="name" placeholder="Ada Lovelace" />
				</label>
			{/if}
			<label>
				Email
				<input type="email" bind:value={email} autocomplete="email" required placeholder="you@example.com" />
			</label>
			<label>
				Password
				<input
					type="password"
					bind:value={password}
					autocomplete={mode === 'login' ? 'current-password' : 'new-password'}
					required
				/>
			</label>
			{#if error}
				<p class="error" role="alert">{error}</p>
			{/if}
			<button type="submit" disabled={busy} class="primary">
				{busy ? 'Please wait…' : mode === 'login' ? 'Sign in' : 'Create account'}
			</button>
		</form>
	</div>
</main>

<style>
	main {
		font-family: system-ui, sans-serif;
		min-height: 100vh;
		min-height: 100dvh;
		display: flex;
		align-items: center;
		justify-content: center;
		background: var(--color-bg-subtle);
		margin: 0;
		padding: 1rem;
		box-sizing: border-box;
	}
	.card {
		background: var(--color-surface);
		border: 1px solid var(--color-border);
		border-radius: var(--radius-xl);
		padding: 1.5rem;
		width: min(340px, calc(100vw - 2rem));
		box-sizing: border-box;
		box-shadow: var(--shadow-md);
	}
	h1 {
		margin: 0 0 1rem;
		font-size: 1.5rem;
		text-align: center;
	}
	.tabs {
		display: flex;
		gap: 0.5rem;
		margin-bottom: 1rem;
	}
	.tabs button {
		flex: 1;
		padding: 0.5rem;
		border: 1px solid var(--color-border);
		background: var(--color-bg-subtle);
		border-radius: 6px;
		cursor: pointer;
	}
	.tabs button.active {
		background: var(--color-info-bg);
		border-color: var(--color-primary);
		font-weight: 600;
	}
	label {
		display: block;
		font-size: 0.85rem;
		color: var(--color-text-muted);
		margin-bottom: 0.75rem;
	}
	input {
		display: block;
		width: 100%;
		margin-top: 0.3rem;
		padding: 0.55rem;
		font-size: 0.95rem;
		box-sizing: border-box;
		border: 1px solid var(--color-border);
		border-radius: 6px;
	}
	.error {
		color: var(--color-danger);
		font-size: 0.85rem;
	}
	button.primary {
		width: 100%;
		padding: 0.6rem;
		font-size: 1rem;
		font-weight: 600;
		cursor: pointer;
		border-radius: 6px;
		border: 1px solid var(--color-primary);
		background: var(--color-primary);
		color: var(--color-surface);
	}
	button.primary:disabled {
		opacity: 0.6;
		cursor: default;
	}
	button.primary:not(:disabled):hover {
		background: var(--color-primary-hover);
		border-color: var(--color-primary-hover);
	}
	button.primary:not(:disabled):active {
		background: var(--color-primary-active);
		border-color: var(--color-primary-active);
	}
	.tabs button:not(.active):not(:disabled):hover {
		background: var(--color-bg-subtle);
	}
</style>
