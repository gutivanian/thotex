<!--
	McpDialog — connect an AI assistant (Claude Code, Claude Desktop or any
	MCP client) to ThoTeX with a personal token.
-->
<script lang="ts">
	import Modal from './Modal.svelte';
	import Icon from './Icon.svelte';
	import { ApiError, createGitToken } from '$lib/api';

	interface Props {
		open: boolean;
		onClose: () => void;
		onSessionError: (e: unknown) => boolean;
		/** In the Settings page instead of a dialog. */
		inline?: boolean;
	}

	let { open, onClose, onSessionError, inline = false }: Props = $props();

	let token = $state<string | null>(null);
	let error = $state<string | null>(null);
	const endpoint = $derived(typeof location !== 'undefined' ? `${location.origin}/mcp` : '/mcp');
	const shown = $derived(token ?? '<personal token>');
	const claudeCode = $derived(`claude mcp add --transport http thotex ${endpoint} --header "Authorization: Bearer ${shown}"`);
	const desktop = $derived(
		JSON.stringify({ mcpServers: { thotex: { type: 'http', url: endpoint, headers: { Authorization: `Bearer ${shown}` } } } }, null, 2)
	);

	async function makeToken() {
		error = null;
		try {
			token = (await createGitToken('AI assistant (MCP)')).token;
		} catch (e) {
			if (!onSessionError(e)) error = e instanceof ApiError ? `${e.message}${e.code ? ` (${e.code})` : ''}` : String(e);
		}
	}
</script>

{#snippet content()}
	<div class="panel">
		<p class="muted">The assistant can read, edit and compile your projects with your access. Every change is kept in the project history.</p>
		<div class="row">
			<code data-testid="mcp-endpoint">{endpoint}</code>
		</div>
		{#if token}
			<div class="row">
				<code data-testid="mcp-token">{token}</code>
				<button class="icon-btn" aria-label="Copy token" onclick={() => void navigator.clipboard?.writeText(token ?? '')}><Icon name="copy" /></button>
			</div>
			<p class="muted">Shown once.</p>
		{:else}
			<button class="btn primary" onclick={() => void makeToken()}>Create token</button>
		{/if}
		<h3>Claude Code</h3>
		<pre>{claudeCode}</pre>
		<h3>Claude Desktop and other MCP clients</h3>
		<pre>{desktop}</pre>
		{#if error}<p class="err" role="alert">{error}</p>{/if}
	</div>
{/snippet}

{#if inline}
	{@render content()}
{:else}
	<Modal {open} title="Connect an AI assistant" {onClose} width="600px">
		{@render content()}
	</Modal>
{/if}

<style>
	.panel {
		display: grid;
		gap: 10px;
	}
	h3 {
		margin: 6px 0 0;
		font-size: 13px;
	}
	.row {
		display: flex;
		gap: 8px;
		align-items: center;
	}
	code,
	pre {
		flex: 1;
		margin: 0;
		padding: 6px 8px;
		background: var(--c-raised);
		border-radius: 6px;
		font: 12px var(--font-mono);
		white-space: pre-wrap;
		overflow-wrap: anywhere;
	}
	.btn {
		justify-self: start;
	}
	.muted {
		color: var(--c-muted);
		margin: 0;
		font-size: 13px;
	}
	.err {
		color: var(--c-error);
		margin: 0;
	}
</style>
