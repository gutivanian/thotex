<!-- SettingsModal — editor, compiler and appearance preferences (saved per browser). -->
<script lang="ts">
	import Modal from './Modal.svelte';
	import Icon, { type IconName } from './Icon.svelte';
	import { prefs, savePrefs, setTheme, type ThemeChoice } from '$lib/prefs.svelte';
	import type { ProjectSettings, TexEngine } from '$lib/types';
	import { EDITOR_THEMES } from '$lib/editorThemes';

	interface Props {
		open: boolean;
		onClose: () => void;
		rootFile: string;
		texFiles: string[];
		onRootFile: (p: string) => void;
		/** Project compile settings; null while unknown. */
		settings?: ProjectSettings | null;
		/** Owner only; omit to show the values read-only. */
		onSettings?: (patch: Partial<ProjectSettings>) => void;
	}

	let { open, onClose, rootFile, texFiles, onRootFile, settings = null, onSettings }: Props = $props();

	const ENGINES: { id: TexEngine; label: string }[] = [
		{ id: 'xelatex', label: 'XeLaTeX' },
		{ id: 'pdflatex', label: 'pdfLaTeX' },
		{ id: 'lualatex', label: 'LuaLaTeX' }
	];
	type NumKey = 'pdf_retention' | 'compile_timeout_secs' | 'max_active_builds';
	const LIMITS: Record<NumKey, [number, number]> = {
		pdf_retention: [0, 1000],
		compile_timeout_secs: [10, 600],
		max_active_builds: [1, 5]
	};
	const NUM_FIELDS: { key: NumKey; id: string; label: string; desc: string }[] = [
		{ key: 'compile_timeout_secs', id: 'compile-timeout', label: 'Compile timeout', desc: 'Seconds, 10–600' },
		{ key: 'max_active_builds', id: 'max-active', label: 'Queued compiles', desc: 'At once, 1–5' },
		{ key: 'pdf_retention', id: 'pdf-retention', label: 'Keep compiled PDFs', desc: 'Most recent; 0 = all' }
	];

	/** Commit a number field; out-of-range or non-integer input snaps back. */
	function commitNumber(key: NumKey, e: Event) {
		const input = e.currentTarget as HTMLInputElement;
		const n = Number(input.value);
		const [lo, hi] = LIMITS[key];
		if (!settings || !onSettings || !Number.isInteger(n) || n < lo || n > hi) {
			input.value = settings ? String(settings[key]) : '';
			return;
		}
		if (n !== settings[key]) onSettings({ [key]: n });
	}

	let section = $state<'editor' | 'compiler' | 'appearance'>('editor');
	const sections: { id: typeof section; label: string; icon: IconName }[] = [
		{ id: 'editor', label: 'Editor', icon: 'edit' },
		{ id: 'compiler', label: 'Compiler', icon: 'file-text' },
		{ id: 'appearance', label: 'Appearance', icon: 'contrast' }
	];

	type BoolKey = 'autoComplete' | 'closeBrackets' | 'lineWrapping' | 'codeCheck' | 'chktex' | 'autoCompile';

	function toggle(key: BoolKey) {
		prefs[key] = !prefs[key];
		savePrefs();
	}

	const editorToggles: { key: BoolKey; title: string; desc: string }[] = [
		{ key: 'autoComplete', title: 'Auto-complete', desc: 'Suggest LaTeX commands, environments and snippets while typing' },
		{ key: 'closeBrackets', title: 'Auto-close brackets', desc: 'Insert closing brackets and \\end{…} automatically' },
		{ key: 'lineWrapping', title: 'Wrap long lines', desc: 'Soft-wrap lines to the editor width' },
		{ key: 'codeCheck', title: 'Code check', desc: 'Underline unmatched environments, braces and duplicate labels as you type' },
		{ key: 'chktex', title: 'Style check (ChkTeX)', desc: 'Typographic warnings: spacing, dashes, quotes, ellipses' }
	];

	const themes: { id: ThemeChoice; label: string; icon: IconName }[] = [
		{ id: 'system', label: 'System', icon: 'monitor' },
		{ id: 'light', label: 'Light', icon: 'sun' },
		{ id: 'dark', label: 'Dark', icon: 'moon' }
	];
</script>

<Modal {open} title="Settings" {onClose} width="760px" flush>
	<div class="layout">
		<nav aria-label="Settings sections">
			{#each sections as s (s.id)}
				<button class:active={section === s.id} aria-current={section === s.id ? 'page' : undefined} onclick={() => (section = s.id)}>
					<Icon name={s.icon} /> {s.label}
				</button>
			{/each}
		</nav>
		<div class="panel">
			{#if section === 'editor'}
				{#each editorToggles as tg (tg.key)}
					<div class="setting">
						<div class="text">
							<span class="st">{tg.title}</span>
							<span class="sd">{tg.desc}</span>
						</div>
						<button class="switch" role="switch" aria-checked={prefs[tg.key]} aria-label={tg.title} onclick={() => toggle(tg.key)}><span></span></button>
					</div>
				{/each}
				<div class="setting">
					<div class="text">
						<label class="st" for="font-size">Font size</label>
						<span class="sd">Editor text size in pixels</span>
					</div>
					<select
						id="font-size"
						class="field narrow"
						value={prefs.fontSize}
						onchange={(e) => {
							prefs.fontSize = Number((e.currentTarget as HTMLSelectElement).value);
							savePrefs();
						}}
					>
						{#each [11, 12, 13, 14, 15, 16, 18, 20, 22] as n (n)}
							<option value={n}>{n}px</option>
						{/each}
					</select>
				</div>
				<div class="setting">
					<div class="text">
						<label class="st" for="editor-theme">Editor theme</label>
						<span class="sd">Colours of the code editor</span>
					</div>
					<select
						id="editor-theme"
						class="field narrow"
						value={prefs.editorTheme}
						onchange={(e) => {
							prefs.editorTheme = (e.currentTarget as HTMLSelectElement).value;
							savePrefs();
						}}
					>
						{#each EDITOR_THEMES as et (et.id)}
							<option value={et.id}>{et.label}</option>
						{/each}
					</select>
				</div>
				<div class="setting">
					<div class="text">
						<label class="st" for="spell-lang">Spell check</label>
						<span class="sd">Dictionary for prose; commands and math are skipped</span>
					</div>
					<select
						id="spell-lang"
						class="field narrow"
						value={prefs.spellLanguage}
						onchange={(e) => {
							prefs.spellLanguage = (e.currentTarget as HTMLSelectElement).value as typeof prefs.spellLanguage;
							savePrefs();
						}}
					>
						<option value="off">Off</option>
						<option value="en_US">English (US)</option>
						<option value="id_ID">Bahasa Indonesia</option>
					</select>
				</div>
			{:else if section === 'compiler'}
				<div class="setting">
					<div class="text">
						<label class="st" for="root-file">Main document</label>
						<span class="sd">The .tex file compiled into the PDF</span>
					</div>
					<select id="root-file" class="field narrow" value={rootFile} onchange={(e) => onRootFile((e.currentTarget as HTMLSelectElement).value)}>
						{#each texFiles.includes(rootFile) ? texFiles : [rootFile, ...texFiles] as f (f)}
							<option value={f}>{f}</option>
						{/each}
					</select>
				</div>
				<div class="setting">
					<div class="text">
						<label class="st" for="engine">Compiler</label>
						<span class="sd">TeX engine for this project</span>
					</div>
					<select
						id="engine"
						class="field narrow"
						disabled={!onSettings || !settings}
						value={settings?.engine ?? 'xelatex'}
						onchange={(e) => onSettings?.({ engine: (e.currentTarget as HTMLSelectElement).value as TexEngine })}
					>
						{#each ENGINES as en (en.id)}
							<option value={en.id}>{en.label}</option>
						{/each}
					</select>
				</div>
				{#each NUM_FIELDS as f (f.key)}
					<div class="setting">
						<div class="text">
							<label class="st" for={f.id}>{f.label}</label>
							<span class="sd">{f.desc}</span>
						</div>
						<input
							id={f.id}
							class="field narrow"
							type="number"
							step="1"
							min={LIMITS[f.key][0]}
							max={LIMITS[f.key][1]}
							disabled={!onSettings || !settings}
							value={settings ? settings[f.key] : ''}
							onchange={(e) => commitNumber(f.key, e)}
						/>
					</div>
				{/each}
				<div class="setting">
					<div class="text">
						<span class="st">Auto compile</span>
						<span class="sd">Recompile a couple of seconds after you stop typing</span>
					</div>
					<button class="switch" role="switch" aria-checked={prefs.autoCompile} aria-label="Auto compile" onclick={() => toggle('autoCompile')}><span></span></button>
				</div>
			{:else}
				<div class="setting column">
					<div class="text">
						<span class="st">Theme</span>
						<span class="sd">Applies to the whole app; “System” follows your OS</span>
					</div>
					<div class="seg" role="radiogroup" aria-label="Theme">
						{#each themes as th (th.id)}
							<button role="radio" aria-checked={prefs.theme === th.id} class:active={prefs.theme === th.id} onclick={() => setTheme(th.id)}>
								<Icon name={th.icon} /> {th.label}
							</button>
						{/each}
					</div>
				</div>
				<div class="setting">
					<div class="text">
						<span class="st">Dark PDF preview</span>
						<span class="sd">Invert page colours for reading at night (the compiled PDF is unchanged)</span>
					</div>
					<button
						class="switch"
						role="switch"
						aria-checked={prefs.pdfInvert}
						aria-label="Dark PDF preview"
						onclick={() => {
							prefs.pdfInvert = !prefs.pdfInvert;
							savePrefs();
						}}><span></span></button
					>
				</div>
			{/if}
		</div>
	</div>
</Modal>

<style>
	.layout {
		display: flex;
		width: 100%;
		min-height: 380px;
	}
	nav {
		flex: none;
		width: 200px;
		padding: var(--space-3) var(--space-2);
		border-right: 1px solid var(--c-border);
		background: var(--c-surface);
		display: flex;
		flex-direction: column;
		gap: 2px;
	}
	nav button {
		display: flex;
		align-items: center;
		gap: var(--space-2);
		height: 34px;
		padding: 0 var(--space-3);
		border: none;
		border-radius: var(--radius-md);
		background: none;
		text-align: left;
		color: var(--c-muted);
		font-weight: 500;
	}
	nav button:hover {
		background: var(--c-raised);
		color: var(--c-fg);
	}
	nav button.active {
		background: var(--c-primary-soft);
		color: var(--c-primary-text);
	}
	.panel {
		flex: 1;
		min-width: 0;
		padding: var(--space-2) var(--space-5);
		overflow-y: auto;
	}
	.setting {
		display: flex;
		align-items: center;
		gap: var(--space-4);
		padding: var(--space-4) 0;
		border-bottom: 1px solid var(--c-border);
	}
	.setting:last-child {
		border-bottom: none;
	}
	.setting.column {
		flex-direction: column;
		align-items: stretch;
	}
	.text {
		flex: 1;
		display: flex;
		flex-direction: column;
		gap: 2px;
	}
	.st {
		font-weight: 600;
	}
	.sd {
		font-size: 12.5px;
		color: var(--c-muted);
	}
	.narrow {
		width: 180px;
		height: 32px;
	}
	.static {
		font-size: 12.5px;
		color: var(--c-muted);
	}
	.switch {
		flex: none;
		position: relative;
		width: 38px;
		height: 22px;
		padding: 0;
		border: none;
		border-radius: var(--radius-full);
		background: var(--c-border-strong);
	}
	.switch span {
		position: absolute;
		top: 3px;
		left: 3px;
		width: 16px;
		height: 16px;
		border-radius: 50%;
		background: var(--c-panel);
		box-shadow: var(--shadow-sm);
		transition: transform var(--duration-fast) var(--ease-out);
	}
	.switch[aria-checked='true'] {
		background: var(--c-primary-solid);
	}
	.switch[aria-checked='true'] span {
		transform: translateX(16px);
	}
	.switch:not(:disabled):active {
		transform: none;
	}
	.seg {
		display: inline-flex;
		align-self: flex-start;
		padding: 3px;
		gap: 2px;
		border-radius: var(--radius-md);
		background: var(--c-surface);
		border: 1px solid var(--c-border);
	}
	.seg button {
		display: inline-flex;
		align-items: center;
		gap: 6px;
		height: 30px;
		padding: 0 var(--space-3);
		border: none;
		border-radius: var(--radius-sm);
		background: none;
		color: var(--c-muted);
		font-weight: 500;
	}
	.seg button.active {
		background: var(--c-panel);
		color: var(--c-fg);
		box-shadow: var(--shadow-sm);
	}
	@media (max-width: 640px) {
		.layout {
			flex-direction: column;
		}
		nav {
			width: auto;
			flex-direction: row;
			border-right: none;
			border-bottom: 1px solid var(--c-border);
			overflow-x: auto;
		}
	}
</style>
