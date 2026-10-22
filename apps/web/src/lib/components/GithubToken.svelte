<!--
	GithubToken — connect GitHub for sync: sign in with GitHub (when the
	server has an OAuth app) or paste an access token. Either way the token
	stays in this browser (localStorage) and goes to the ThoTeX API only as a
	request header.
-->
<script lang="ts">
	import { onMount } from 'svelte';
	import Icon from './Icon.svelte';
	import { getGithubLogin, getGithubToken, githubOauthStatus, githubOauthUrl, setGithubToken } from '$lib/api';

	interface Props {
		/** Fired after the token is saved or forgotten. */
		onChange?: (token: string | null) => void;
	}

	let { onChange }: Props = $props();

	let saved = $state(getGithubToken());
	let login = $state(getGithubLogin());
	let draft = $state('');
	let oauth = $state(false);
	let useToken = $state(false);
	let busy = $state(false);
	let error = $state<string | null>(null);

	onMount(() => {
		githubOauthStatus()
			.then((s) => (oauth = s.configured))
			.catch(() => (oauth = false));
		const onMessage = (e: MessageEvent) => {
			if (e.origin !== location.origin || e.data?.type !== 'thotex-github') return;
			busy = false;
			if (!e.data.ok) {
				error = 'GitHub sign-in failed.';
				return;
			}
			saved = getGithubToken();
			login = getGithubLogin();
			error = null;
			onChange?.(saved);
		};
		window.addEventListener('message', onMessage);
		return () => window.removeEventListener('message', onMessage);
	});

	async function signIn() {
		error = null;
		// Opened in the click itself, so popup blockers allow it.
		const w = window.open('', 'thotex-github', 'width=560,height=720');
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
		<button type="button" class="btn" onclick={forget}>Disconnect</button>
	</div>
{:else}
	{#if oauth && !useToken}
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
			{#if oauth}<button type="button" class="link-btn" onclick={() => (useToken = false)}>Sign in instead</button>{/if}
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
