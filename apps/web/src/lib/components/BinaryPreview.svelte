<!-- BinaryPreview — shows an uploaded image or PDF instead of the text editor. -->
<script lang="ts">
	import { onDestroy } from 'svelte';
	import Icon from './Icon.svelte';
	import PdfViewer from './PdfViewer.svelte';
	import { fetchRawFile } from '$lib/api';

	interface Props {
		projectId: string;
		path: string;
		size?: number;
	}

	let { projectId, path, size }: Props = $props();

	let url = $state<string | null>(null);
	let error = $state<string | null>(null);
	const ext = $derived(path.split('.').pop()?.toLowerCase() ?? '');
	const isImage = $derived(['png', 'jpg', 'jpeg', 'gif', 'webp', 'svg', 'bmp'].includes(ext));
	const isPdf = $derived(ext === 'pdf');

	$effect(() => {
		const p = path;
		error = null;
		let cancelled = false;
		void fetchRawFile(projectId, p)
			.then((blob) => {
				if (cancelled) return;
				if (url) URL.revokeObjectURL(url);
				// SVGs render through <img>, which never runs their scripts.
				url = URL.createObjectURL(ext === 'svg' ? new Blob([blob], { type: 'image/svg+xml' }) : blob);
			})
			.catch((e: unknown) => {
				if (!cancelled) error = e instanceof Error ? e.message : String(e);
			});
		return () => {
			cancelled = true;
		};
	});

	onDestroy(() => {
		if (url) URL.revokeObjectURL(url);
	});

	function human(n?: number): string {
		if (!n) return '';
		if (n < 1024) return `${n} B`;
		if (n < 1048576) return `${(n / 1024).toFixed(1)} KB`;
		return `${(n / 1048576).toFixed(1)} MB`;
	}
</script>

<div class="bp">
	<div class="bar">
		<Icon name={isImage ? 'image' : 'file'} size={14} />
		<span class="name mono">{path}</span>
		{#if size}<span class="size">{human(size)}</span>{/if}
		<span class="grow"></span>
		{#if url}
			<a class="btn ghost" href={url} download={path.split('/').pop()}><Icon name="download" size={14} /> Download</a>
		{/if}
	</div>
	<div class="body">
		{#if error}
			<p class="msg err">{error}</p>
		{:else if !url}
			<p class="msg">Loading…</p>
		{:else if isImage}
			<div class="img-wrap"><img src={url} alt={path} /></div>
		{:else if isPdf}
			<PdfViewer pdfUrl={url} />
		{:else}
			<div class="msg">
				<p>This is a binary file and can’t be edited here.</p>
				<p class="hint">It is still copied into every compile, so <code>\input</code>, fonts and the like work.</p>
			</div>
		{/if}
	</div>
</div>

<style>
	.bp {
		display: flex;
		flex-direction: column;
		height: 100%;
		min-height: 0;
	}
	.bar {
		display: flex;
		align-items: center;
		gap: var(--space-2);
		height: var(--toolbar-h);
		padding: 0 var(--space-3);
		border-bottom: 1px solid var(--c-border);
		background: var(--c-surface);
		color: var(--c-muted);
	}
	.name {
		color: var(--c-fg);
		font-size: 12.5px;
	}
	.size {
		font-size: 12px;
	}
	.grow {
		flex: 1;
	}
	.bar .btn {
		height: 28px;
		font-size: 12px;
	}
	.body {
		flex: 1;
		min-height: 0;
		overflow: auto;
		background: var(--c-pdf-bg);
	}
	.img-wrap {
		min-height: 100%;
		display: grid;
		place-items: center;
		padding: var(--space-6);
		/* Checkerboard shows transparency. */
		background-image: conic-gradient(var(--c-raised) 25%, transparent 0 50%, var(--c-raised) 0 75%, transparent 0);
		background-size: 20px 20px;
	}
	img {
		max-width: 100%;
		max-height: 75vh;
		box-shadow: var(--shadow-md);
		background: white;
	}
	.msg {
		margin: var(--space-6);
		color: var(--c-muted);
	}
	.msg p {
		margin: 0 0 var(--space-2);
	}
	.hint {
		font-size: 12.5px;
	}
	.err {
		color: var(--c-error);
	}
</style>
