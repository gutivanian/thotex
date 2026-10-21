<!-- ShortcutsModal — keyboard shortcut reference. -->
<script lang="ts">
	import Modal from './Modal.svelte';

	interface Props {
		open: boolean;
		onClose: () => void;
	}
	let { open, onClose }: Props = $props();

	const mod = typeof navigator !== 'undefined' && /Mac|iPhone|iPad/.test(navigator.platform) ? '⌘' : 'Ctrl';

	const groups: { title: string; rows: [string, string[]][] }[] = [
		{
			title: 'Compile & files',
			rows: [
				['Recompile', [mod, 'Enter']],
				['Command palette', [mod, 'K']],
				['Save file', [mod, 'S']],
				['Toggle file tree', [mod, 'Shift', 'E']],
				['Focus mode (editor only)', [mod, 'Shift', 'M']],
				['Show cursor line in PDF', [mod, 'Shift', 'J']],
				['Go to source from PDF', ['Double-click']]
			]
		},
		{
			title: 'Editing',
			rows: [
				['Bold', [mod, 'B']],
				['Italic', [mod, 'I']],
				['Toggle comment', [mod, '/']],
				['Undo', [mod, 'Z']],
				['Redo', [mod, 'Y']],
				['Select all', [mod, 'A']],
				['Indent / outdent', ['Tab', '/', 'Shift', 'Tab']],
				['Trigger auto-complete', [mod, 'Space']]
			]
		},
		{
			title: 'Search',
			rows: [
				['Find in file', [mod, 'F']],
				['Find next / previous', ['F3', '/', 'Shift', 'F3']],
				['Select next occurrence', [mod, 'D']],
				['Go to line', [mod, 'Alt', 'G']],
				['Search whole project', [mod, 'Shift', 'F']]
			]
		}
	];
</script>

<Modal {open} title="Keyboard shortcuts" {onClose} width="640px">
	<div class="grid">
		{#each groups as g (g.title)}
			<section>
				<h3>{g.title}</h3>
				<dl>
					{#each g.rows as [label, keys] (label)}
						<div class="row">
							<dt>{label}</dt>
							<dd>
								{#each keys as k, i (i)}{#if k === '/'}<span class="or">/</span>{:else}<kbd>{k}</kbd>{/if}{/each}
							</dd>
						</div>
					{/each}
				</dl>
			</section>
		{/each}
	</div>
</Modal>

<style>
	.grid {
		display: grid;
		grid-template-columns: repeat(auto-fit, minmax(260px, 1fr));
		gap: var(--space-5) var(--space-8);
	}
	h3 {
		margin: 0 0 var(--space-2);
		font-size: 15px;
	}
	dl {
		margin: 0;
	}
	.row {
		display: flex;
		align-items: center;
		justify-content: space-between;
		gap: var(--space-3);
		padding: 6px 0;
		border-bottom: 1px solid var(--c-border);
		font-size: 13px;
	}
	dd {
		margin: 0;
		display: flex;
		gap: 3px;
		align-items: center;
	}
	.or {
		color: var(--c-muted);
		padding: 0 2px;
	}
</style>
