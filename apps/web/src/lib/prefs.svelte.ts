/**
 * Per-viewer UI preferences (theme, editor and compile settings, layout),
 * persisted in localStorage. Exposed as a single reactive object.
 */

export type ThemeChoice = 'system' | 'light' | 'dark';
export type LayoutMode = 'split' | 'editor' | 'pdf';
export type SpellLanguage = 'off' | 'en_US' | 'id_ID';

export interface Prefs {
	theme: ThemeChoice;
	fontSize: number;
	lineWrapping: boolean;
	autoComplete: boolean;
	closeBrackets: boolean;
	codeCheck: boolean;
	autoCompile: boolean;
	layout: LayoutMode;
	fileTreeWidth: number;
	pdfWidthPct: number;
	pdfInvert: boolean;
	/** Spell check dictionary for prose (LaTeX markup and math are skipped). */
	spellLanguage: SpellLanguage;
	/** Visual editor: render LaTeX markup and math in the editor. */
	visualMode: boolean;
	/** Draft compiles: images drawn as boxes (faster). */
	draftMode: boolean;
	/** ChkTeX style check in the editor (server-side). */
	chktex: boolean;
	/** Overfull / underfull boxes marked in the PDF. */
	badBoxes: boolean;
	/** Typeset the equation, TikZ picture or table at the cursor. */
	livePreview: boolean;
	/** Editor colour theme (lib/editorThemes.ts); 'thotex' follows the app. */
	editorTheme: string;
	/** Claude panel on the right of the editor. */
	agentOpen: boolean;
	agentWidth: number;
}

const KEY = 'thotex_prefs';

const DEFAULTS: Prefs = {
	theme: 'system',
	fontSize: 14,
	lineWrapping: true,
	autoComplete: true,
	closeBrackets: true,
	codeCheck: false,
	autoCompile: false,
	layout: 'split',
	fileTreeWidth: 240,
	pdfWidthPct: 46,
	pdfInvert: false,
	spellLanguage: 'en_US',
	visualMode: false,
	draftMode: false,
	chktex: true,
	badBoxes: false,
	livePreview: false,
	editorTheme: 'thotex',
	agentOpen: false,
	agentWidth: 400
};

function load(): Prefs {
	try {
		const raw = localStorage.getItem(KEY);
		if (raw) return { ...DEFAULTS, ...(JSON.parse(raw) as Partial<Prefs>) };
	} catch {
		/* storage unavailable or corrupt — use defaults */
	}
	return { ...DEFAULTS };
}

export const prefs = $state<Prefs>(load());

export function savePrefs(): void {
	try {
		localStorage.setItem(KEY, JSON.stringify(prefs));
	} catch {
		/* ignore */
	}
}

export function applyTheme(): void {
	document.documentElement.dataset.theme = prefs.theme;
}

export function setTheme(t: ThemeChoice): void {
	prefs.theme = t;
	applyTheme();
	savePrefs();
}

/** Whether the effective theme (after resolving "system") is dark. */
export function isDark(): boolean {
	if (prefs.theme === 'dark') return true;
	if (prefs.theme === 'light') return false;
	return typeof matchMedia !== 'undefined' && matchMedia('(prefers-color-scheme: dark)').matches;
}

export function cycleTheme(): void {
	setTheme(prefs.theme === 'system' ? 'light' : prefs.theme === 'light' ? 'dark' : 'system');
}
