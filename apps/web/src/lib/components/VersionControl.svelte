<!--
	VersionControl — the editor's side panel for the two kinds of version
	control: GitHub (sync with a GitHub repository; sign in with GitHub, no
	tokens) and Git (the project's own repository on ThoTeX: branches, and
	cloning it with git, which needs a git token as the password).
-->
<script lang="ts">
	import Icon from './Icon.svelte';
	import GitPanel from './GitPanel.svelte';
	import GithubPanel from './GithubPanel.svelte';
	import type { PullResult } from '$lib/api';

	interface Props {
		open: boolean;
		projectId: string;
		projectName: string;
		isOwner: boolean;
		canWrite: boolean;
		onClose: () => void;
		beforeSync?: () => Promise<void>;
		/** Project files changed (merge or pull). */
		onChanged: () => void;
		onSessionError: (e: unknown) => boolean;
		/** Bumped to show the GitHub tab with fresh status (new commits on GitHub). */
		showGithub?: number;
	}

	let { open, projectId, projectName, isOwner, canWrite, onClose, beforeSync, onChanged, onSessionError, showGithub = 0 }: Props = $props();

	type Kind = 'github' | 'git';
	const KEY = 'thotex_vc_tab';
	function remembered(): Kind {
		try {
			return localStorage.getItem(KEY) === 'git' ? 'git' : 'github';
		} catch {
			return 'github';
		}
	}
	let kind = $state<Kind>(remembered());
	let reloadKey = $state(0);

	let shownGithub = 0;
	$effect(() => {
		if (showGithub > shownGithub) {
			shownGithub = showGithub;
			kind = 'github';
			reloadKey += 1;
		}
	});

	function pick(k: Kind) {
		kind = k;
		try {
			localStorage.setItem(KEY, k);
		} catch {
			/* storage unavailable */
		}
	}
</script>

<section class="side" aria-label="Version control">
	<div class="head">
		<span class="title">Version control</span>
		<button class="icon-btn" title="Refresh" aria-label="Refresh version control" onclick={() => (reloadKey += 1)}><Icon name="refresh" size={15} /></button>
		<button class="icon-btn" aria-label="Close version control" onclick={onClose}><Icon name="x" /></button>
	</div>
	<div class="seg" role="tablist" aria-label="Version control type">
		<button role="tab" id="vc-tab-github" aria-selected={kind === 'github'} aria-controls="vc-body" class:active={kind === 'github'} onclick={() => pick('github')}>
			GitHub
		</button>
		<button role="tab" id="vc-tab-git" aria-selected={kind === 'git'} aria-controls="vc-body" class:active={kind === 'git'} onclick={() => pick('git')}>
			Git
		</button>
	</div>
	<div class="body" id="vc-body" role="tabpanel" aria-labelledby={kind === 'github' ? 'vc-tab-github' : 'vc-tab-git'}>
		{#key `${kind}:${reloadKey}`}
			{#if kind === 'github'}
				<GithubPanel inline {open} {projectId} {projectName} {isOwner} {canWrite} {onClose} {beforeSync} onPulled={onChanged} {onSessionError} />
			{:else}
				<GitPanel inline {open} {projectId} {canWrite} {onClose} {beforeSync} onMerged={onChanged} {onSessionError} />
			{/if}
		{/key}
	</div>
</section>

<style>
	.side {
		display: flex;
		flex-direction: column;
		height: 100%;
		min-height: 0;
	}
	.head {
		display: flex;
		align-items: center;
		height: var(--toolbar-h);
		padding: 0 var(--space-2) 0 var(--space-3);
		border-bottom: 1px solid var(--c-border);
		flex-shrink: 0;
	}
	.title {
		flex: 1;
		font-family: var(--font-display);
		font-weight: 600;
		font-size: 15px;
	}
	.seg {
		display: grid;
		grid-template-columns: 1fr 1fr;
		gap: 4px;
		margin: 12px 12px 0;
		padding: 3px;
		border-radius: 8px;
		background: var(--c-raised);
		flex-shrink: 0;
	}
	.seg button {
		display: inline-flex;
		align-items: center;
		justify-content: center;
		gap: 6px;
		height: 30px;
		border: none;
		border-radius: 6px;
		background: none;
		color: var(--c-muted);
		font: inherit;
		font-size: 13px;
		font-weight: 500;
		cursor: pointer;
	}
	.seg button.active {
		background: var(--c-panel);
		color: var(--c-fg);
		box-shadow: 0 1px 2px rgb(0 0 0 / 0.12);
	}
	.seg button:focus-visible {
		outline: 2px solid var(--c-ring);
		outline-offset: 1px;
	}
	.body {
		flex: 1;
		min-height: 0;
		overflow-y: auto;
	}
</style>
