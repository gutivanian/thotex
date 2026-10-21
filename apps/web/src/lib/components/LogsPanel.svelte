<!-- LogsPanel — structured compile log (errors / warnings / info) with jump-to-source. -->
<script lang="ts">
	import Icon from './Icon.svelte';
	import type { ParsedLog, LogEntry, LogLevel } from '$lib/latex/logParser';
	import type { BuildRecord } from '$lib/types';
	import type { AiExplanation, AiFix } from '$lib/api';

	interface Props {
		build: BuildRecord | null;
		parsed: ParsedLog;
		onJump: (file: string | null, line: number) => void;
		onClose: () => void;
		/** AI help is configured on the server. */
		aiEnabled?: boolean;
		onExplain?: () => Promise<AiExplanation>;
		onApplyFix?: (fix: AiFix) => Promise<boolean>;
	}

	let { build, parsed, onJump, onClose, aiEnabled = false, onExplain, onApplyFix }: Props = $props();

	let ai = $state<AiExplanation | null>(null);
	let aiFor = $state<string | null>(null);
	let aiBusy = $state(false);
	let aiError = $state<string | null>(null);
	let applied = $state<Set<number>>(new Set());

	const failed = $derived(!!build && (build.status === 'FAILED' || parsed.errors.length > 0));
	// A new build clears the previous answer.
	$effect(() => {
		if (build?.id !== aiFor) {
			ai = null;
			aiError = null;
			applied = new Set();
		}
	});

	async function explain() {
		if (!onExplain || !build) return;
		aiBusy = true;
		aiError = null;
		try {
			ai = await onExplain();
			aiFor = build.id;
			applied = new Set();
		} catch (e) {
			aiError = e instanceof Error ? e.message : String(e);
		} finally {
			aiBusy = false;
		}
	}

	async function apply(i: number, fix: AiFix) {
		if (onApplyFix && (await onApplyFix(fix))) applied = new Set([...applied, i]);
	}

	let filter = $state<'all' | LogLevel>('all');
	let showRaw = $state(false);
	let expanded = $state<Set<number>>(new Set([0]));

	const list = $derived(
		filter === 'all' ? parsed.entries : filter === 'error' ? parsed.errors : filter === 'warning' ? parsed.warnings : parsed.info
	);

	const tabs = $derived([
		{ id: 'all' as const, label: 'All logs', n: parsed.entries.length },
		{ id: 'error' as const, label: 'Errors', n: parsed.errors.length },
		{ id: 'warning' as const, label: 'Warnings', n: parsed.warnings.length },
		{ id: 'info' as const, label: 'Info', n: parsed.info.length }
	]);

	function toggle(i: number) {
		const next = new Set(expanded);
		if (next.has(i)) next.delete(i);
		else next.add(i);
		expanded = next;
	}

	function levelIcon(l: LogLevel) {
		return l === 'error' ? 'alert-circle' : l === 'warning' ? 'alert-triangle' : 'info';
	}

	function where(e: LogEntry): string {
		if (!e.file && !e.line) return '';
		return `${e.file ?? build?.root_file ?? ''}${e.line ? `, line ${e.line}` : ''}`;
	}

	function duration(b: BuildRecord): string | null {
		if (!b.started_at || !b.completed_at) return null;
		const ms = new Date(b.completed_at).getTime() - new Date(b.started_at).getTime();
		return ms > 0 ? `${(ms / 1000).toFixed(1)}s` : null;
	}
</script>

<div class="logs">
	<div class="tabs" role="tablist" aria-label="Log filter">
		{#each tabs as tb (tb.id)}
			<button
				role="tab"
				aria-selected={filter === tb.id}
				class="tab"
				class:active={filter === tb.id}
				class:has-errors={tb.id === 'error' && tb.n > 0}
				onclick={() => (filter = tb.id)}
			>
				{tb.label}
				<span class="count">{tb.n}</span>
			</button>
		{/each}
		<span class="spacer"></span>
		<button class="btn ghost" onclick={onClose}><Icon name="arrow-left" size={14} /> Back to PDF</button>
	</div>

	<div class="body">
		{#if failed && aiEnabled && onExplain}
			<section class="ai" aria-label="AI help">
				{#if !ai}
					<button class="btn" disabled={aiBusy} onclick={() => void explain()}>
						<Icon name="sparkle" size={14} /> {aiBusy ? 'Asking AI…' : 'Explain with AI'}
					</button>
					{#if aiError}<p class="ai-err" role="alert">{aiError}</p>{/if}
				{:else}
					<p class="ai-summary">{ai.summary}</p>
					{#each ai.fixes as f, i (i)}
						<div class="ai-fix">
							<div class="ai-where">{f.file}, line {f.line}</div>
							<div class="ai-diff"><del>{f.find}</del> → <ins>{f.replace}</ins></div>
							{#if f.explanation}<p class="ai-why">{f.explanation}</p>{/if}
							{#if f.applicable && onApplyFix}
								<button class="btn primary" disabled={applied.has(i)} onclick={() => void apply(i, f)}>{applied.has(i) ? 'Applied' : 'Apply fix'}</button>
							{/if}
						</div>
					{/each}
				{/if}
			</section>
		{/if}
		{#if !build}
			<p class="empty">No compile has run yet.</p>
		{:else}
			<div class="meta">
				<span class={`pill ${build.status === 'SUCCEEDED' ? 'ok' : build.status === 'FAILED' || build.status === 'TIMED_OUT' ? 'bad' : 'busy'}`}>{build.status}</span>
				<span>{build.root_file}</span>
				<span>·</span>
				<span>{build.engine}</span>
				{#if duration(build)}<span>·</span><span>{duration(build)}</span>{/if}
				{#if build.error_code}<span class="code">{build.error_code}</span>{/if}
			</div>

			{#if list.length === 0}
				<div class="empty">
					<Icon name="check" size={20} />
					<p>
						{#if filter === 'all'}No problems found in the log.{:else}Nothing in this category.{/if}
					</p>
				</div>
			{:else}
				<ul class="entries">
					{#each list as e, i (i)}
						<li class={`entry ${e.level}`}>
							<div class="entry-head">
								<button class="expand" aria-expanded={expanded.has(i)} onclick={() => toggle(i)}>
									<Icon name={expanded.has(i) ? 'chevron-down' : 'chevron-right'} size={14} />
									<Icon name={levelIcon(e.level)} size={15} class="lvl" />
									<span class="msg">
										<span class="title">{e.message}</span>
										{#if where(e)}<span class="where">{where(e)}</span>{/if}
									</span>
								</button>
								{#if e.line}
									<button class="icon-btn" title="Go to line in source" aria-label={`Go to ${where(e)}`} onclick={() => onJump(e.file, e.line ?? 1)}>
										<Icon name="target" />
									</button>
								{/if}
							</div>
							{#if expanded.has(i)}
								<pre class="excerpt">{e.content}</pre>
							{/if}
						</li>
					{/each}
				</ul>
			{/if}

			<div class="raw">
				<button class="expand raw-toggle" aria-expanded={showRaw} onclick={() => (showRaw = !showRaw)}>
					<Icon name={showRaw ? 'chevron-down' : 'chevron-right'} size={14} />
					Raw logs
				</button>
				{#if showRaw}
					<pre class="raw-log">{build.log ?? 'No build log was returned.'}</pre>
				{/if}
			</div>
		{/if}
	</div>
</div>

<style>
	.ai {
		margin-bottom: 12px;
		padding: 10px 12px;
		border: 1px solid var(--c-border);
		border-left: 3px solid var(--c-accent);
		border-radius: 8px;
		background: var(--c-panel);
		display: grid;
		gap: 8px;
	}
	.ai .btn {
		justify-self: start;
	}
	.ai-summary {
		margin: 0;
		white-space: pre-wrap;
	}
	.ai-fix {
		display: grid;
		gap: 4px;
		padding-top: 8px;
		border-top: 1px solid var(--c-border);
	}
	.ai-where {
		font-size: 12px;
		color: var(--c-muted);
	}
	.ai-diff {
		font-family: var(--font-mono);
		font-size: 12.5px;
		overflow-wrap: anywhere;
	}
	.ai-diff del {
		color: var(--c-error);
	}
	.ai-diff ins {
		color: var(--c-success);
		text-decoration: none;
	}
	.ai-why {
		margin: 0;
		font-size: 13px;
	}
	.ai-err {
		margin: 0;
		color: var(--c-error);
	}
	.logs {
		display: flex;
		flex-direction: column;
		height: 100%;
		min-height: 0;
		background: var(--c-bg);
	}
	.tabs {
		display: flex;
		align-items: center;
		gap: 2px;
		padding: var(--space-1) var(--space-2);
		border-bottom: 1px solid var(--c-border);
		background: var(--c-surface);
		overflow-x: auto;
	}
	.tab {
		display: inline-flex;
		align-items: center;
		gap: 6px;
		height: 30px;
		padding: 0 var(--space-3);
		border: none;
		border-radius: var(--radius-md);
		background: none;
		color: var(--c-muted);
		font-size: 13px;
		font-weight: 500;
		white-space: nowrap;
	}
	.tab:hover {
		color: var(--c-fg);
		background: var(--c-raised);
	}
	.tab.active {
		color: var(--c-fg);
		background: var(--c-panel);
		box-shadow: var(--shadow-sm);
	}
	.count {
		min-width: 18px;
		padding: 0 5px;
		border-radius: var(--radius-full);
		background: var(--c-raised);
		font-size: 11px;
		text-align: center;
	}
	.tab.has-errors .count {
		background: var(--c-error);
		color: var(--c-bg);
	}
	.spacer {
		flex: 1;
	}
	.body {
		flex: 1;
		overflow-y: auto;
		padding: var(--space-3);
	}
	.meta {
		display: flex;
		flex-wrap: wrap;
		align-items: center;
		gap: var(--space-2);
		margin-bottom: var(--space-3);
		font-size: 12px;
		color: var(--c-muted);
	}
	.code {
		font-family: var(--font-mono);
		color: var(--c-error);
	}
	.empty {
		display: flex;
		flex-direction: column;
		align-items: center;
		gap: var(--space-2);
		padding: var(--space-6);
		color: var(--c-muted);
		text-align: center;
	}
	.empty p {
		margin: 0;
	}
	.entries {
		list-style: none;
		margin: 0;
		padding: 0;
		display: flex;
		flex-direction: column;
		gap: var(--space-2);
	}
	.entry {
		border: 1px solid var(--c-border);
		border-left: 3px solid var(--c-info);
		border-radius: var(--radius-md);
		background: var(--c-panel);
	}
	.entry.error {
		border-left-color: var(--c-error);
	}
	.entry.warning {
		border-left-color: var(--c-warning);
	}
	.entry-head {
		display: flex;
		align-items: flex-start;
		gap: var(--space-1);
		padding-right: var(--space-1);
	}
	.expand {
		flex: 1;
		min-width: 0;
		display: flex;
		align-items: flex-start;
		gap: 6px;
		padding: var(--space-2);
		border: none;
		background: none;
		text-align: left;
	}
	.expand :global(.icon) {
		margin-top: 2px;
	}
	.entry.error :global(.lvl) {
		color: var(--c-error);
	}
	.entry.warning :global(.lvl) {
		color: var(--c-warning);
	}
	.entry.info :global(.lvl) {
		color: var(--c-info);
	}
	.msg {
		display: flex;
		flex-direction: column;
		min-width: 0;
	}
	.title {
		font-weight: 600;
		font-size: 13px;
		word-break: break-word;
	}
	.entry.error .title {
		color: var(--c-error);
	}
	.where {
		font-family: var(--font-mono);
		font-size: 11.5px;
		color: var(--c-muted);
	}
	.entry-head .icon-btn {
		margin-top: 4px;
	}
	pre {
		margin: 0;
		white-space: pre-wrap;
		word-break: break-word;
		font-size: 11.5px;
		line-height: 1.5;
	}
	.excerpt {
		margin: 0 var(--space-2) var(--space-2);
		padding: var(--space-2) var(--space-3);
		border-radius: var(--radius-sm);
		background: var(--c-surface);
	}
	.raw {
		margin-top: var(--space-3);
		border: 1px solid var(--c-border);
		border-radius: var(--radius-md);
		background: var(--c-panel);
	}
	.raw-toggle {
		font-weight: 600;
		font-size: 13px;
	}
	.raw-log {
		max-height: 50vh;
		overflow: auto;
		padding: var(--space-3);
		border-top: 1px solid var(--c-border);
		background: var(--c-surface);
	}
</style>
