<!--
	OAuth consent for MCP clients (e.g. a Claude.ai connector): the signed-in
	user allows or denies access. Allow returns the client to its redirect URI
	with a one-time code; Deny returns it with error=access_denied (only to a
	redirect URI the client registered).
-->
<script lang="ts">
	import { onMount } from 'svelte';
	import { goto } from '$app/navigation';
	import { ApiError, getMe, oauthApprove, oauthClient } from '$lib/api';
	import { clearSession, getToken } from '$lib/auth';
	import type { Me } from '$lib/types';
	import Icon from '$lib/components/Icon.svelte';

	let me = $state<Me | null>(null);
	let clientName = $state<string | null>(null);
	let error = $state<string | null>(null);
	let ready = $state(false);
	let busy = $state(false);
	let params = $state<URLSearchParams | null>(null);

	function toLogin() {
		try {
			sessionStorage.setItem('thotex_after_login', `${location.pathname}${location.search}`);
		} catch {
			/* ignore */
		}
		goto('/login', { replaceState: true });
	}

	onMount(async () => {
		const p = new URLSearchParams(location.search);
		params = p;
		if (!getToken()) return toLogin();
		const clientId = p.get('client_id') ?? '';
		const redirect = p.get('redirect_uri') ?? '';
		if (p.get('response_type') !== 'code' || !clientId || !redirect || !p.get('code_challenge')) {
			error = 'This sign-in link is incomplete.';
			return;
		}
		try {
			const [m, c] = await Promise.all([getMe(), oauthClient(clientId, redirect)]);
			me = m;
			if (!c.redirect_ok) {
				error = 'This app is not allowed to sign in here.';
				return;
			}
			clientName = c.client_name;
			ready = true;
		} catch (e) {
			if (e instanceof ApiError && e.status === 401) {
				clearSession();
				return toLogin();
			}
			error = e instanceof ApiError && e.status === 404 ? 'Unknown app. Start the connection again from the app.' : e instanceof Error ? e.message : String(e);
		}
	});

	async function allow() {
		if (!params) return;
		busy = true;
		try {
			const r = await oauthApprove({
				client_id: params.get('client_id') ?? '',
				redirect_uri: params.get('redirect_uri') ?? '',
				code_challenge: params.get('code_challenge') ?? '',
				code_challenge_method: params.get('code_challenge_method') ?? 'S256',
				state: params.get('state') ?? undefined,
				scope: params.get('scope') ?? undefined
			});
			location.href = r.redirect;
		} catch (e) {
			busy = false;
			error = e instanceof Error ? e.message : String(e);
		}
	}

	function deny() {
		if (!params) return;
		const u = new URL(params.get('redirect_uri') ?? '');
		u.searchParams.set('error', 'access_denied');
		const st = params.get('state');
		if (st) u.searchParams.set('state', st);
		location.href = u.toString();
	}
</script>

<svelte:head>
	<title>Allow access — ThoTeX</title>
</svelte:head>

<div class="wrap">
	<div class="card">
		<span class="mark" aria-hidden="true">T</span>
		{#if error}
			<Icon name="alert-circle" size={28} />
			<h1>Can’t connect</h1>
			<p class="muted">{error}</p>
			<a class="btn" href="/projects">Projects</a>
		{:else if !ready}
			<p class="muted">Loading…</p>
		{:else}
			<h1>Allow <strong>{clientName || 'this app'}</strong> to use ThoTeX?</h1>
			<p class="who">Signed in as <strong>{me?.display_name || me?.email}</strong>{#if me?.display_name}&nbsp;· {me.email}{/if}</p>
			<ul class="scopes">
				<li><Icon name="files" size={16} /> List and read your projects and files</li>
				<li><Icon name="edit" size={16} /> Edit files (kept in the project history)</li>
				<li><Icon name="play" size={16} /> Compile and read build logs</li>
			</ul>
			<div class="actions">
				<button class="btn" onclick={deny} disabled={busy}>Deny</button>
				<button class="btn primary" onclick={() => void allow()} disabled={busy}>{busy ? 'Connecting…' : 'Allow'}</button>
			</div>
			<p class="foot">Disconnect any time in Settings → AI assistant.</p>
		{/if}
	</div>
</div>

<style>
	.wrap {
		min-height: 100vh;
		min-height: 100dvh;
		display: grid;
		place-items: center;
		padding: var(--space-6) var(--space-4);
		background: var(--c-bg);
		color: var(--c-fg);
	}
	.card {
		display: grid;
		gap: var(--space-3);
		justify-items: center;
		width: 100%;
		max-width: 440px;
		padding: var(--space-6) var(--space-5, 1.25rem);
		border: 1px solid var(--c-border);
		border-radius: var(--radius-xl, 14px);
		background: var(--c-panel);
		text-align: center;
	}
	.mark {
		display: grid;
		place-items: center;
		width: 44px;
		height: 44px;
		border-radius: 11px;
		background: var(--c-primary-solid);
		color: var(--c-primary-fg);
		font-family: var(--font-display);
		font-weight: 700;
		font-size: 26px;
		box-shadow: inset 0 -4px 0 var(--c-accent-solid);
	}
	h1 {
		margin: 0;
		font-family: var(--font-display);
		font-size: 1.35rem;
		font-weight: 600;
		line-height: 1.3;
	}
	.who,
	.muted,
	.foot {
		margin: 0;
		color: var(--c-muted);
		font-size: 13px;
	}
	.who strong {
		color: var(--c-fg);
	}
	.scopes {
		list-style: none;
		margin: var(--space-2) 0;
		padding: var(--space-3);
		width: 100%;
		display: grid;
		gap: 10px;
		border: 1px solid var(--c-border);
		border-radius: var(--radius-lg);
		text-align: left;
		font-size: 14px;
	}
	.scopes li {
		display: flex;
		align-items: center;
		gap: 10px;
	}
	.actions {
		display: grid;
		grid-template-columns: 1fr 1fr;
		gap: var(--space-2);
		width: 100%;
	}
	.foot {
		font-size: 12px;
	}
</style>
