<!--
	GithubToken — connect GitHub for sync: sign in with GitHub and pick
	repositories (the server's GitHub App), or paste an access token. The
	server's administrator creates the GitHub App here in one click ("Set up
	GitHub"). Tokens stay in this browser (localStorage) and go to the ThoTeX
	API only as a request header.
-->
<script lang="ts">
	import { onMount } from 'svelte';
	import Icon from './Icon.svelte';
	import { getGithubLogin, getGithubToken, githubAppManifest, githubRepos, githubOauthStatus, githubOauthUrl, setGithubToken, type GithubOauthStatus } from '$lib/api';

	interface Props {
		/** Fired after the token is saved or forgotten. */
		onChange?: (token: string | null) => void;
	}

	let { onChange }: Props = $props();

	let saved = $state(getGithubToken());
	let login = $state(getGithubLogin());
	let draft = $state('');
	let status = $state<GithubOauthStatus | null>(null);
	const oauth = $derived(status?.configured === true);
	let useToken = $state(false);
	/** Signed in, but the app may use no repository yet. */
	let noRepos = $state(false);

	async function checkRepos() {
		if (!getGithubLogin() || !status?.install_url) return;
		noRepos = await githubRepos()
			.then((r) => r.repos.length === 0)
			.catch(() => false);
	}
	let busy = $state(false);
	let error = $state<string | null>(null);

	onMount(() => {
		void loadStatus();
		const onMessage = (e: MessageEvent) => {
			if (e.origin !== location.origin) return;
			if (e.data?.type === 'thotex-github-installed') {
				// Repositories added or removed: lists refresh.
				void checkRepos();
				onChange?.(saved);
				return;
			}
			if (e.data?.type !== 'thotex-github') return;
			busy = false;
			if (!e.data.ok) {
				error = 'GitHub sign-in failed.';
				return;
			}
			saved = getGithubToken();
			login = getGithubLogin();
			error = null;
			void checkRepos();
			onChange?.(saved);
		};
		window.addEventListener('message', onMessage);
		return () => window.removeEventListener('message', onMessage);
	});

	async function loadStatus() {
		status = await githubOauthStatus().catch(() => null);
		if (saved) void checkRepos();
	}

	function popup(): Window | null {
		return window.open('', 'thotex-github', 'width=1000,height=760');
	}

	/** Pick the repositories the app may use (GitHub's install page). */
	function chooseRepos() {
		if (status?.install_url) window.open(status.install_url, 'thotex-github', 'width=1000,height=760');
	}

	/** Administrator: create the server's GitHub App (GitHub's manifest flow, in a new tab). */
	async function setUp() {
		error = null;
		const w = window.open('', '_blank');
		busy = true;
		try {
			const { action, manifest } = await githubAppManifest();
			if (!w) throw new Error('popup blocked');
			const doc = w.document;
			const form = doc.createElement('form');
			form.method = 'post';
			form.action = action;
			const field = doc.createElement('input');
			field.type = 'hidden';
			field.name = 'manifest';
			field.value = manifest;
			form.appendChild(field);
			doc.body.appendChild(form);
			form.submit();
			// Back here after the app is made and installed: show the sign-in.
			const poll = setInterval(() => {
				if (w.closed) {
					clearInterval(poll);
					busy = false;
				}
				void loadStatus();
				if (status?.configured) {
					clearInterval(poll);
					busy = false;
				}
			}, 3000);
		} catch {
			w?.close();
			busy = false;
			error = 'GitHub setup could not start.';
		}
	}

	async function signIn() {
		error = null;
		// Opened in the click itself, so popup blockers allow it.
		const w = popup();
		busy = true;
		try {
			const { url } = await githubOauthUrl();
			if (w) w.location.href = url;
			else location.href = url;
		} catch {
			w?.close();
			busy = false;
			error = 'GitHub sign-in is unavailable.';
		}
	}

	function save() {
		const t = draft.trim();
		if (!t) return;
		setGithubToken(t);
		saved = t;
		login = null;
		draft = '';
		onChange?.(t);
	}

	function forget() {
		noRepos = false;
		setGithubToken(null);
		saved = null;
		login = null;
		onChange?.(null);
	}
</script>

{#if saved}
	<div class="row">
		<span class="state">
			{#if login}<Icon name="git-branch" size={14} /> <strong>@{login}</strong>{:else}Token <code>{saved.slice(0, 4)}…{saved.slice(-4)}</code>{/if}
		</span>
		{#if login && status?.install_url}
			<button type="button" class={`btn ${noRepos ? 'primary' : ''}`} onclick={chooseRepos}>{noRepos ? 'Choose repositories' : 'Repositories'}</button>
		{/if}
		<button type="button" class="btn" onclick={forget}>Disconnect</button>
	</div>
{:else}
	{#if !oauth && status?.can_setup && !useToken}
		<div class="row">
			<button type="button" class="btn primary" disabled={busy} onclick={() => void setUp()}>
				<Icon name="git-branch" size={15} />
				{busy ? 'Setting up on GitHub…' : 'Set up GitHub'}
			</button>
			<button type="button" class="link-btn" onclick={() => (useToken = true)}>Use a token</button>
		</div>
	{:else if oauth && !useToken}
		<div class="row">
			<button type="button" class="btn primary" disabled={busy} onclick={() => void signIn()}>
				<Icon name="git-branch" size={15} />
				{busy ? 'Waiting for GitHub…' : 'Continue with GitHub'}
			</button>
			<button type="button" class="link-btn" onclick={() => (useToken = true)}>Use a token</button>
		</div>
	{:else}
		<form
			class="row"
			onsubmit={(e) => {
				e.preventDefault();
				save();
			}}
		>
			<label class="sr-only" for="gh-token">GitHub access token</label>
			<input
				id="gh-token"
				class="field"
				type="password"
				autocomplete="off"
				placeholder="GitHub access token"
				bind:value={draft}
			/>
			<button type="submit" class="btn" disabled={!draft.trim()}>Save</button>
			<a class="link" href="https://github.com/settings/personal-access-tokens/new" target="_blank" rel="noopener noreferrer">New token</a>
			{#if oauth || status?.can_setup}<button type="button" class="link-btn" onclick={() => (useToken = false)}>{oauth ? 'Sign in instead' : 'Set up instead'}</button>{/if}
		</form>
	{/if}
	{#if error}<p class="err" role="alert">{error}</p>{/if}
{/if}

<style>
	.row {
		display: flex;
		align-items: center;
		gap: 8px;
		flex-wrap: wrap;
	}
	.row .field {
		flex: 1;
		min-width: 180px;
	}
	.state {
		flex: 1;
		display: inline-flex;
		align-items: center;
		gap: 6px;
		color: var(--c-muted);
		font-size: 13px;
	}
	.state strong {
		color: var(--c-fg);
		font-weight: 600;
	}
	code {
		font-family: var(--font-mono);
		color: var(--c-fg);
	}
	.link,
	.link-btn {
		font-size: 13px;
		color: var(--c-primary-text);
	}
	.link-btn {
		border: none;
		background: none;
		padding: 0;
		font: inherit;
		font-size: 13px;
		cursor: pointer;
		text-decoration: underline;
	}
	.err {
		margin: 6px 0 0;
		color: var(--c-error);
		font-size: 13px;
	}
</style>
