<!--
	ClaudeCodeDialog — connect Claude Code on the user's computer to ThoTeX
	(sign-in through OAuth, no token) and see whether it is connected. With
	the editor open, Claude Code reads the selection, opens files and proposes
	edits shown here as diffs.
-->
<script lang="ts">
	import Modal from './Modal.svelte';
	import Icon from './Icon.svelte';
	import { ide, setReviewEdits } from '$lib/ide.svelte';

	interface Props {
		open: boolean;
		onClose: () => void;
		/** Review setting changed (report it to the bridge). */
		onChanged: () => void;
	}

	let { open, onClose, onChanged }: Props = $props();

	const endpoint = $derived(typeof location !== 'undefined' ? `${location.origin}/mcp` : '/mcp');
	const command = $derived(`claude mcp add --transport http thotex ${endpoint}`);
	let copied = $state(false);
</script>

<Modal {open} title="Claude Code" {onClose} width="560px">
	<div class="panel">
		<div class="status" data-testid="claude-status">
			<span class="dot" class:on={ide.connected} aria-hidden="true"></span>
			{#if ide.connected}
				Connected{ide.client ? ` · ${ide.client}` : ''}
			{:else}
				Not connected
			{/if}
		</div>
		<h3>1. Terminal</h3>
		<div class="copyrow">
			<code data-testid="claude-command">{command}</code>
			<button
				class="icon-btn"
				aria-label="Copy command"
				onclick={() => {
					void navigator.clipboard?.writeText(command);
					copied = true;
					setTimeout(() => (copied = false), 1500);
				}}><Icon name={copied ? 'check' : 'copy'} /></button
			>
		</div>
		<h3>2. Claude Code</h3>
		<code class="block">/mcp → thotex → Authenticate</code>
		<label class="check">
			<input
				type="checkbox"
				checked={ide.reviewEdits}
				onchange={(e) => {
					setReviewEdits(e.currentTarget.checked);
					onChanged();
				}}
			/>
			Review edits
		</label>
	</div>
</Modal>

<style>
	.panel {
		display: grid;
		gap: 10px;
	}
	.status {
		display: flex;
		align-items: center;
		gap: 8px;
		font-weight: 600;
	}
	.dot {
		width: 9px;
		height: 9px;
		border-radius: 50%;
		background: var(--c-border);
	}
	.dot.on {
		background: var(--c-success);
	}
	h3 {
		margin: 6px 0 0;
		font-size: 13px;
	}
	.copyrow {
		display: flex;
		gap: 8px;
		align-items: center;
	}
	code {
		flex: 1;
		margin: 0;
		padding: 6px 8px;
		background: var(--c-raised);
		border-radius: 6px;
		font: 12px var(--font-mono);
		white-space: pre-wrap;
		overflow-wrap: anywhere;
	}
	.check {
		display: inline-flex;
		align-items: center;
		gap: 8px;
		margin-top: 6px;
	}
</style>
