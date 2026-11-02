<!--
	GithubToken — connect the user's own GitHub account for sync: "Continue
	with GitHub", then pick repositories (the platform's GitHub App, like
	Vercel). The sign-in token stays in this browser (localStorage) and goes
	to the ThoTeX API only as a request header. Registering the platform's
	app is a one-time operator step in Settings.
-->
<script lang="ts">
	import { onMount } from 'svelte';
	import Icon from './Icon.svelte';
	import { getGithubLogin, getGithubToken, githubRepos, githubOauthStatus, githubOauthUrl, setGithubToken, type GithubOauthStatus } from '$lib/api';

	interface Props {
		/** Fired after connecting or disconnecting. */
		onChange?: (token: string | null) => void;
	}

	let { onChange }: Props = $props();

	let saved = $state(getGithubToken());
	let login = $state(getGithubLogin());
	let status = $state<GithubOauthStatus | null>(null);
	let loaded = $state(false);
	/** Signed in, but the app may use no repository yet. */
	let noRepos = $state(false);
	let busy = $state(false);
	let error = $state<string | null>(null);

	async function checkRepos() {
		if (!getGithubToken() || !status?.install_url) return;
		noRepos = await githubRepos()
			.then((r) => r.repos.length === 0)
			.catch(() => false);
	}

	async function loadStatus() {
		status = await githubOauthStatus().catch(() => null);
		loaded = true;
		if (saved) void checkRepos();
	}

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

	/** Pick the repositories the app may use (GitHub's install page). */
	function chooseRepos() {
		if (status?.install_url) window.open(status.install_url, 'thotex-github', 'width=1000,height=760');
	}

	async function signIn() {
		error = null;
		// Opened in the click itself, so popup blockers allow it.
		const w = window.open('', 'thotex-github', 'width=1000,height=760');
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

	function disconnect() {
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
			<Icon name="git-branch" size={14} />
			<strong>{login ? `@${login}` : 'GitHub'}</strong>
		</span>
		{#if status?.install_url}
			<button type="button" class={`btn ${noRepos ? 'primary' : ''}`} onclick={chooseRepos}>{noRepos ? 'Choose repositories' : 'Repositories'}</button>
		{/if}
		<button type="button" class="btn" onclick={disconnect}>Disconnect</button>
	</div>
{:else if status?.configured}
	<div class="row">
		<button type="button" class="btn primary" disabled={busy} onclick={() => void signIn()}>
			<Icon name="git-branch" size={15} />
			{busy ? 'Waiting for GitHub…' : 'Continue with GitHub'}
		</button>
	</div>
{:else if loaded}
	<div class="row">
		<span class="state">GitHub is not available yet.</span>
		{#if status?.can_setup}<a class="btn primary" href="/settings">Set up in Settings</a>{/if}
	</div>
{/if}
{#if error}<p class="err" role="alert">{error}</p>{/if}

<style>
	.row {
		display: flex;
		align-items: center;
		gap: 8px;
		flex-wrap: wrap;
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
	.err {
		margin: 6px 0 0;
		color: var(--c-error);
		font-size: 13px;
	}
</style>
