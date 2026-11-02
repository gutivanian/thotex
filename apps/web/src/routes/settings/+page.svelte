<!--
	Settings — everything about the account in one place: profile, password,
	appearance, the AI assistant connection (MCP) and GitHub. Sections are
	addressable (/settings#github). The operator also registers the
	platform's GitHub App here once; everyone else only sees the sign-in.
-->
<script lang="ts">
	import { onMount } from 'svelte';
	import { goto } from '$app/navigation';
	import {
		ApiError,
		changePassword,
		getMe,
		githubAppManifest,
		githubOauthStatus,
		oauthConnections,
		oauthRevoke,
		updateMe,
		type GithubOauthStatus,
		type OauthConnection
	} from '$lib/api';
	import { clearSession, getToken } from '$lib/auth';
	import { prefs, savePrefs, setTheme, type ThemeChoice } from '$lib/prefs.svelte';
	import { EDITOR_THEMES } from '$lib/editorThemes';
	import type { Me } from '$lib/types';
	import GithubToken from '$lib/components/GithubToken.svelte';
	import McpDialog from '$lib/components/McpDialog.svelte';
	import Icon, { type IconName } from '$lib/components/Icon.svelte';

	type Section = 'profile' | 'password' | 'appearance' | 'ai' | 'github';
	const SECTIONS: { id: Section; label: string; icon: IconName }[] = [
		{ id: 'profile', label: 'Profile', icon: 'users' },
		{ id: 'password', label: 'Password', icon: 'keyboard' },
		{ id: 'appearance', label: 'Appearance', icon: 'contrast' },
		{ id: 'ai', label: 'AI assistant', icon: 'sparkle' },
		{ id: 'github', label: 'GitHub', icon: 'git-branch' }
	];

	let section = $state<Section>('profile');
	let me = $state<Me | null>(null);

	// Profile
	let name = $state('');
	let profileBusy = $state(false);
	let profileMsg = $state<{ ok: boolean; text: string } | null>(null);

	// Password
	let currentPw = $state('');
	let newPw = $state('');
	let confirmPw = $state('');
	let pwBusy = $state(false);
	let pwMsg = $state<{ ok: boolean; text: string } | null>(null);

	// AI assistant: apps connected with sign-in (OAuth)
	let apps = $state<OauthConnection[] | null>(null);
	let copied = $state(false);
	const mcpUrl = $derived(typeof location !== 'undefined' ? `${location.origin}/mcp` : '/mcp');

	async function loadApps() {
		apps = await oauthConnections().catch((e) => {
			sessionEnded(e);
			return [];
		});
	}

	async function disconnectApp(id: string) {
		await oauthRevoke(id).catch((e) => sessionEnded(e));
		await loadApps();
	}

	$effect(() => {
		if (section === 'ai' && apps === null) void loadApps();
	});

	// GitHub
	let ghStatus = $state<GithubOauthStatus | null>(null);
	let ghLoading = $state(true);
	let ghBusy = $state(false);
	let ghError = $state<string | null>(null);

	function errText(e: unknown): string {
		if (e instanceof ApiError) return e.message;
		return e instanceof Error ? e.message : String(e);
	}

	/** A 401 means the sign-in ended: back to the login page. */
	function sessionEnded(e: unknown): boolean {
		if (e instanceof ApiError && e.status === 401) {
			clearSession();
			try {
				sessionStorage.setItem('thotex_after_login', `/settings#${section}`);
			} catch {
				/* ignore */
			}
			goto('/login');
			return true;
		}
		return false;
	}

	function fromHash() {
		const h = location.hash.replace('#', '') as Section;
		if (SECTIONS.some((s) => s.id === h)) section = h;
	}

	function pick(s: Section) {
		section = s;
		history.replaceState(history.state, '', `#${s}`);
	}

	onMount(() => {
		if (!getToken()) {
			try {
				sessionStorage.setItem('thotex_after_login', `/settings${location.hash}`);
			} catch {
				/* ignore */
			}
			goto('/login');
			return;
		}
		fromHash();
		window.addEventListener('hashchange', fromHash);
		void getMe()
			.then((m) => {
				me = m;
				name = m.display_name ?? '';
			})
			.catch((e) => sessionEnded(e));
		void githubOauthStatus()
			.then((s) => (ghStatus = s))
			.catch((e) => {
				if (!sessionEnded(e)) ghError = errText(e);
			})
			.finally(() => (ghLoading = false));
		return () => window.removeEventListener('hashchange', fromHash);
	});

	async function saveProfile() {
		profileBusy = true;
		profileMsg = null;
		try {
			me = await updateMe(name.trim());
			name = me.display_name ?? '';
			profileMsg = { ok: true, text: 'Saved.' };
		} catch (e) {
			if (!sessionEnded(e)) profileMsg = { ok: false, text: errText(e) };
		} finally {
			profileBusy = false;
		}
	}

	const pwProblem = $derived(
		newPw && newPw.length < 8 ? 'At least 8 characters.' : confirmPw && newPw !== confirmPw ? 'The passwords do not match.' : null
	);

	async function savePassword() {
		if (pwProblem || !currentPw || !newPw || newPw !== confirmPw) return;
		pwBusy = true;
		pwMsg = null;
		try {
			const r = await changePassword(currentPw, newPw);
			currentPw = newPw = confirmPw = '';
			pwMsg = {
				ok: true,
				text: r.signed_out_sessions ? `Password changed. Signed out on ${r.signed_out_sessions} other device${r.signed_out_sessions === 1 ? '' : 's'}.` : 'Password changed.'
			};
		} catch (e) {
			if (!sessionEnded(e)) pwMsg = { ok: false, text: errText(e) };
		} finally {
			pwBusy = false;
		}
	}

	async function setupGithubApp() {
		ghBusy = true;
		ghError = null;
		try {
			const { action, manifest } = await githubAppManifest();
			// GitHub sends the operator back here after the app is installed.
			try {
				sessionStorage.setItem('thotex_github_return', '/settings#github');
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
			if (!sessionEnded(e)) ghError = errText(e);
			ghBusy = false;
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
		<a class="back" href="/projects"><Icon name="arrow-left" size={14} /> Projects</a>
	</header>

	<div class="layout">
		<nav class="nav" aria-label="Settings sections">
			{#each SECTIONS as s (s.id)}
				<button class:active={section === s.id} aria-current={section === s.id ? 'page' : undefined} onclick={() => pick(s.id)}>
					<Icon name={s.icon} size={16} />
					{s.label}
				</button>
			{/each}
		</nav>

		<main>
			{#if section === 'profile'}
				<section class="card" aria-labelledby="h-profile">
					<h2 id="h-profile">Profile</h2>
					<form
						class="form"
						onsubmit={(e) => {
							e.preventDefault();
							void saveProfile();
						}}
					>
						<label for="s-name">Display name</label>
						<input id="s-name" class="field" bind:value={name} maxlength="80" autocomplete="name" />
						<label for="s-email">Email</label>
						<input id="s-email" class="field" value={me?.email ?? ''} readonly />
						<div class="actions">
							<button class="btn primary" type="submit" disabled={profileBusy || !me}>{profileBusy ? 'Saving…' : 'Save'}</button>
							{#if profileMsg}<span class:ok={profileMsg.ok} class:err={!profileMsg.ok} role="status">{profileMsg.text}</span>{/if}
						</div>
					</form>
				</section>
			{:else if section === 'password'}
				<section class="card" aria-labelledby="h-password">
					<h2 id="h-password">Password</h2>
					<form
						class="form"
						onsubmit={(e) => {
							e.preventDefault();
							void savePassword();
						}}
					>
						<label for="s-cur">Current password</label>
						<input id="s-cur" class="field" type="password" bind:value={currentPw} autocomplete="current-password" />
						<label for="s-new">New password</label>
						<input id="s-new" class="field" type="password" bind:value={newPw} autocomplete="new-password" aria-describedby="s-pw-hint" />
						<label for="s-confirm">Confirm new password</label>
						<input id="s-confirm" class="field" type="password" bind:value={confirmPw} autocomplete="new-password" aria-describedby="s-pw-hint" />
						<span id="s-pw-hint" class="hint" class:err={!!pwProblem}>{pwProblem ?? 'At least 8 characters. Other devices are signed out.'}</span>
						<div class="actions">
							<button class="btn primary" type="submit" disabled={pwBusy || !currentPw || !newPw || newPw !== confirmPw || !!pwProblem}>
								{pwBusy ? 'Changing…' : 'Change password'}
							</button>
							{#if pwMsg}<span class:ok={pwMsg.ok} class:err={!pwMsg.ok} role="status">{pwMsg.text}</span>{/if}
						</div>
					</form>
				</section>
			{:else if section === 'appearance'}
				<section class="card" aria-labelledby="h-appearance">
					<h2 id="h-appearance">Appearance</h2>
					<div class="form">
						<label for="s-theme">Theme</label>
						<select id="s-theme" class="field" value={prefs.theme} onchange={(e) => setTheme((e.currentTarget as HTMLSelectElement).value as ThemeChoice)}>
							<option value="system">System</option>
							<option value="light">Light</option>
							<option value="dark">Dark</option>
						</select>
						<label for="s-editor-theme">Editor theme</label>
						<select
							id="s-editor-theme"
							class="field"
							value={prefs.editorTheme}
							onchange={(e) => {
								prefs.editorTheme = (e.currentTarget as HTMLSelectElement).value;
								savePrefs();
							}}
						>
							{#each EDITOR_THEMES as et (et.id)}<option value={et.id}>{et.label}</option>{/each}
						</select>
					</div>
				</section>
			{:else if section === 'ai'}
				<section class="card" aria-labelledby="h-ai">
					<h2 id="h-ai">AI assistant</h2>
					<div class="sub">
						<h3>Claude.ai and other apps</h3>
						<p class="hint">Add a custom connector with this URL, then sign in and allow.</p>
						<div class="copyrow">
							<code data-testid="mcp-url">{mcpUrl}</code>
							<button
								class="btn"
								onclick={() => {
									void navigator.clipboard?.writeText(mcpUrl);
									copied = true;
									setTimeout(() => (copied = false), 1500);
								}}>{copied ? 'Copied' : 'Copy'}</button
							>
						</div>
						<h4>Connected apps</h4>
						{#if apps === null}
							<p class="hint">Loading…</p>
						{:else if apps.length === 0}
							<p class="hint">None.</p>
						{:else}
							<ul class="apps">
								{#each apps as a (a.client_id)}
									<li>
										<span class="app-name">{a.client_name || 'Unnamed app'}</span>
										<span class="hint">{new Date(a.last_authorized).toLocaleDateString()}</span>
										<button class="btn" onclick={() => void disconnectApp(a.client_id)}>Disconnect</button>
									</li>
								{/each}
							</ul>
						{/if}
					</div>
					<div class="sub">
						<h3>Claude Code and Claude Desktop</h3>
						<McpDialog inline open={true} onClose={() => {}} onSessionError={sessionEnded} />
					</div>
				</section>
			{:else}
				<section class="card" aria-labelledby="h-github">
					<h2 id="h-github">GitHub</h2>
					{#if ghLoading}
						<p class="hint">Loading…</p>
					{:else if ghStatus && !ghStatus.configured && ghStatus.can_setup}
						<button class="btn primary start" disabled={ghBusy} onclick={setupGithubApp}>
							{ghBusy ? 'Opening GitHub…' : 'Set up GitHub App'}
						</button>
					{:else}
						<GithubToken />
					{/if}
					{#if ghError}<p class="err" role="alert">{ghError}</p>{/if}
				</section>
			{/if}
		</main>
	</div>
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
		flex: 1;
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
	.back {
		display: inline-flex;
		align-items: center;
		gap: 6px;
		color: var(--c-muted);
		text-decoration: none;
		font-size: 14px;
	}
	.back:hover {
		color: var(--c-fg);
	}
	.layout {
		display: grid;
		grid-template-columns: 220px minmax(0, 1fr);
		gap: var(--space-6);
		max-width: 960px;
		margin: 0 auto;
		padding: var(--space-6) var(--space-4) 3rem;
	}
	.nav {
		display: flex;
		flex-direction: column;
		gap: 2px;
		align-self: start;
		position: sticky;
		top: var(--space-4);
	}
	.nav button {
		display: flex;
		align-items: center;
		gap: 10px;
		height: 38px;
		padding: 0 12px;
		border: none;
		border-radius: 8px;
		background: none;
		color: var(--c-muted);
		font: inherit;
		font-size: 14px;
		text-align: left;
		cursor: pointer;
	}
	.nav button:hover {
		background: var(--c-raised);
		color: var(--c-fg);
	}
	.nav button.active {
		background: var(--c-primary-soft);
		color: var(--c-primary-text);
		font-weight: 600;
	}
	.nav button:focus-visible {
		outline: 2px solid var(--c-ring);
		outline-offset: 1px;
	}
	main {
		min-width: 0;
	}
	.card {
		display: grid;
		gap: var(--space-4);
		background: var(--c-panel);
		border: 1px solid var(--c-border);
		border-radius: var(--radius-lg);
		padding: var(--space-5, 1.25rem);
	}
	.card h2 {
		margin: 0;
		font-family: var(--font-display);
		font-size: 1.25rem;
		font-weight: 600;
	}
	.form {
		display: grid;
		gap: 6px;
		max-width: 420px;
	}
	.form label {
		margin-top: 8px;
		font-size: 13px;
		font-weight: 600;
	}
	.form input[readonly] {
		color: var(--c-muted);
	}
	.actions {
		display: flex;
		align-items: center;
		gap: var(--space-3);
		margin-top: var(--space-3);
		flex-wrap: wrap;
	}
	.start {
		justify-self: start;
	}
	.sub {
		display: grid;
		gap: 8px;
		padding-top: var(--space-3);
		border-top: 1px solid var(--c-border);
	}
	.sub h3 {
		margin: 0;
		font-size: 14px;
		font-weight: 600;
	}
	.sub h4 {
		margin: 8px 0 0;
		font-size: 13px;
		font-weight: 600;
	}
	.copyrow {
		display: flex;
		gap: 8px;
		align-items: center;
	}
	.copyrow code {
		flex: 1;
		min-width: 0;
		padding: 8px 10px;
		border-radius: 6px;
		background: var(--c-raised);
		font: 13px var(--font-mono);
		overflow-wrap: anywhere;
	}
	.apps {
		list-style: none;
		margin: 0;
		padding: 0;
		display: grid;
		gap: 6px;
	}
	.apps li {
		display: flex;
		align-items: center;
		gap: 10px;
	}
	.app-name {
		flex: 1;
		min-width: 0;
		font-weight: 500;
	}
	.hint {
		margin: 0;
		color: var(--c-muted);
		font-size: 12.5px;
	}
	.ok {
		color: var(--c-success);
		font-size: 13px;
	}
	.err {
		color: var(--c-error);
		font-size: 13px;
		margin: 0;
	}
	@media (max-width: 720px) {
		.layout {
			grid-template-columns: minmax(0, 1fr);
			gap: var(--space-4);
			padding-top: var(--space-4);
		}
		.nav {
			position: static;
			flex-direction: row;
			overflow-x: auto;
			gap: 4px;
			padding-bottom: 2px;
		}
		.nav button {
			flex-shrink: 0;
			height: 36px;
		}
	}
</style>
