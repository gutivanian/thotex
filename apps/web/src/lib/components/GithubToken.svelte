<!--
	GithubToken — enter, keep or forget the GitHub access token used for sync.
	The token stays in this browser (localStorage) and goes to the ThoTeX API
	only as a request header.
-->
<script lang="ts">
	import { getGithubToken, setGithubToken } from '$lib/api';

	interface Props {
		/** Fired after the token is saved or forgotten. */
		onChange?: (token: string | null) => void;
	}

	let { onChange }: Props = $props();

	let saved = $state(getGithubToken());
	let draft = $state('');

	function save() {
		const t = draft.trim();
		if (!t) return;
		setGithubToken(t);
		saved = t;
		draft = '';
		onChange?.(t);
	}

	function forget() {
		setGithubToken(null);
		saved = null;
		onChange?.(null);
	}
</script>

{#if saved}
	<div class="row">
		<span class="state">Token <code>{saved.slice(0, 4)}…{saved.slice(-4)}</code></span>
		<button type="button" class="btn" onclick={forget}>Forget</button>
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
	</form>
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
		color: var(--c-muted);
		font-size: 13px;
	}
	code {
		font-family: var(--font-mono);
		color: var(--c-fg);
	}
	.link {
		font-size: 13px;
		color: var(--c-primary-text);
	}
</style>
