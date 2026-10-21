// Spell check for LaTeX prose in CodeMirror.
//
// Hunspell dictionaries (static/dict/<lang>.aff/.dic; English from
// dictionary-en, Indonesian from hunspell-id) are read with nspell. Only
// prose is checked: commands, the arguments of non-text commands, optional
// arguments, comments, math and verbatim blocks are skipped. Misspelt words
// get a wavy underline; right-click offers suggestions and "Add to dictionary"
// (a personal word list kept in this browser).

import nspell from 'nspell';
import { Decoration, EditorView, ViewPlugin, type DecorationSet, type ViewUpdate } from '@codemirror/view';
import { StateEffect, type Extension, type Range } from '@codemirror/state';
import { inRegions, matchBrace, scanRegions, type Region } from '$lib/latex/regions';

type Speller = ReturnType<typeof nspell>;

const spellers = new Map<string, Promise<Speller>>();

/** Load (once) the dictionary for `lang`. */
export function loadSpeller(lang: string): Promise<Speller> {
	let p = spellers.get(lang);
	if (!p) {
		p = Promise.all([fetch(`/dict/${lang}.aff`), fetch(`/dict/${lang}.dic`)])
			.then(async ([a, d]) => {
				if (!a.ok || !d.ok) throw new Error(`dictionary ${lang} not found`);
				return nspell(await a.text(), await d.text());
			});
		spellers.set(lang, p);
		p.catch(() => spellers.delete(lang));
	}
	return p;
}

// ---- personal dictionary ----

const DICT_KEY = 'thotex_dictionary';

function personal(): Set<string> {
	try {
		return new Set(JSON.parse(localStorage.getItem(DICT_KEY) ?? '[]') as string[]);
	} catch {
		return new Set();
	}
}

export function addToDictionary(word: string): void {
	const set = personal();
	set.add(word.toLowerCase());
	try {
		localStorage.setItem(DICT_KEY, JSON.stringify([...set].slice(-5000)));
	} catch {
		/* storage unavailable */
	}
}

// ---- what to check ----

/** Commands whose (first) argument is not prose. */
const NON_TEXT_ARG = new Set([
	'label', 'ref', 'eqref', 'pageref', 'autoref', 'cref', 'Cref', 'nameref', 'cite', 'citep', 'citet', 'citeauthor',
	'citeyear', 'parencite', 'textcite', 'autocite', 'nocite', 'input', 'include', 'includeonly', 'includegraphics',
	'usepackage', 'RequirePackage', 'documentclass', 'begin', 'end', 'url', 'href', 'bibliography', 'bibliographystyle',
	'addbibresource', 'newcommand', 'renewcommand', 'providecommand', 'newenvironment', 'renewenvironment', 'def',
	'setlength', 'addtolength', 'setcounter', 'addtocounter', 'graphicspath', 'hypersetup', 'lstinputlisting',
	'newtheorem', 'pagestyle', 'thispagestyle', 'pagenumbering', 'color', 'textcolor', 'definecolor', 'hspace',
	'vspace', 'linespread', 'fontsize', 'selectlanguage', 'setmainfont', 'setsansfont', 'setmonofont', 'geometry',
	'DeclareMathOperator', 'numberwithin', 'counterwithin', 'tikz', 'usetikzlibrary', 'pgfplotsset', 'input@path',
	'bibitem', 'cline', 'multicolumn'
]);

/** Ranges that are not prose: comments, math, verbatim, commands and their non-text arguments. */
export function skipRanges(text: string, regions: Region[] = scanRegions(text)): Region[] {
	const out: Region[] = [...regions];
	const re = /\\([a-zA-Z@]+)\*?|\\./g;
	let m: RegExpExecArray | null;
	while ((m = re.exec(text))) {
		const start = m.index;
		if (inRegions(regions, start, start + 1)) continue;
		let end = start + m[0].length;
		const name = m[1];
		// Optional arguments are options, not prose.
		while (text[end] === '[') {
			const close = text.indexOf(']', end);
			if (close < 0) break;
			end = close + 1;
		}
		if (name && NON_TEXT_ARG.has(name) && text[end] === '{') {
			const close = matchBrace(text, end);
			if (close > 0) end = close + 1;
			// \href{url}{text}: only the url; \newcommand{\x}[n]{body}: name only.
		}
		out.push({ kind: 'verbatim', from: start, to: end });
	}
	return out.sort((a, b) => a.from - b.from);
}

export interface Word {
	from: number;
	to: number;
	word: string;
}

const WORD = /\p{L}[\p{L}\p{M}'’]*\p{L}|\p{L}/gu;

/** Prose words of `text` (offsets relative to `base`) worth checking. */
export function proseWords(text: string, skip: Region[], base = 0): Word[] {
	const out: Word[] = [];
	WORD.lastIndex = 0;
	let m: RegExpExecArray | null;
	while ((m = WORD.exec(text))) {
		const word = m[0].replace(/['’]+$/, '');
		const from = base + m.index;
		const to = from + word.length;
		if (word.length < 2) continue;
		// ACRONYMS and camelCase identifiers are not prose.
		if (/\p{Lu}/u.test(word.slice(1))) continue;
		// Glued to a digit or underscore (labels, file names).
		const before = text[m.index - 1] ?? '';
		const after = text[m.index + m[0].length] ?? '';
		if (/[\d_@]/.test(before) || /[\d_@]/.test(after)) continue;
		if (inRegions(skip, from, to)) continue;
		out.push({ from, to, word });
	}
	return out;
}

function isCorrect(s: Speller, dict: Set<string>, word: string): boolean {
	if (dict.has(word.toLowerCase())) return true;
	if (s.correct(word)) return true;
	// Sentence-initial capital: check the lowercase form too.
	const lower = word.charAt(0).toLowerCase() + word.slice(1);
	return lower !== word && s.correct(lower);
}

// ---- editor extension ----

const misspelt = Decoration.mark({ class: 'cm-spell' });
/** Re-check now (after the personal dictionary changed). */
const recheck = StateEffect.define<null>();

/** Spell check extension for `lang` ('off' disables it). */
export function spellCheck(lang: string): Extension {
	if (lang === 'off') return [];
	let speller: Speller | null = null;
	const plugin = ViewPlugin.fromClass(
		class {
			decorations: DecorationSet = Decoration.none;
			timer: ReturnType<typeof setTimeout> | undefined;
			alive = true;
			constructor(readonly view: EditorView) {
				void loadSpeller(lang)
					.then((s) => {
						speller = s;
						if (this.alive) this.schedule(0);
					})
					.catch(() => {});
			}
			update(u: ViewUpdate) {
				if (u.docChanged) this.decorations = this.decorations.map(u.changes);
				if (u.docChanged || u.viewportChanged) this.schedule(250);
				if (u.transactions.some((t) => t.effects.some((e) => e.is(recheck)))) this.schedule(0);
			}
			schedule(ms: number) {
				clearTimeout(this.timer);
				this.timer = setTimeout(() => {
					if (!this.alive || !speller) return;
					this.decorations = this.compute(speller);
					this.view.dispatch({ effects: [] });
				}, ms);
			}
			compute(s: Speller): DecorationSet {
				const doc = this.view.state.doc.toString();
				const skip = skipRanges(doc);
				const dict = personal();
				const marks: Range<Decoration>[] = [];
				for (const { from, to } of this.view.visibleRanges) {
					for (const w of proseWords(doc.slice(from, to), skip, from)) {
						if (!isCorrect(s, dict, w.word)) marks.push(misspelt.range(w.from, w.to));
					}
				}
				return Decoration.set(marks, true);
			}
			destroy() {
				this.alive = false;
				clearTimeout(this.timer);
				closeMenu();
			}
		},
		{
			decorations: (v) => v.decorations,
			eventHandlers: {
				contextmenu(e, view) {
					const el = (e.target as HTMLElement | null)?.closest?.('.cm-spell');
					if (!el || !speller) return false;
					e.preventDefault();
					const from = view.posAtDOM(el, 0);
					const word = el.textContent ?? '';
					openMenu(view, speller, from, word, e.clientX, e.clientY);
					return true;
				}
			}
		}
	);
	const theme = EditorView.baseTheme({
		'.cm-spell': {
			textDecoration: 'underline wavy',
			textDecorationColor: 'var(--c-error, #c0392b)',
			textDecorationSkipInk: 'none',
			textUnderlineOffset: '3px'
		}
	});
	return [plugin, theme];
}

// ---- suggestions menu ----

let menu: HTMLDivElement | null = null;

function closeMenu() {
	menu?.remove();
	menu = null;
	document.removeEventListener('pointerdown', onOutside, true);
	document.removeEventListener('keydown', onKey, true);
}

function onOutside(e: Event) {
	if (menu && !menu.contains(e.target as Node)) closeMenu();
}

function onKey(e: KeyboardEvent) {
	if (e.key === 'Escape') closeMenu();
}

function openMenu(view: EditorView, s: Speller, from: number, word: string, x: number, y: number) {
	closeMenu();
	const el = document.createElement('div');
	el.className = 'spell-menu';
	el.setAttribute('role', 'menu');
	el.setAttribute('aria-label', `Spelling suggestions for ${word}`);
	const item = (label: string, run: () => void) => {
		const b = document.createElement('button');
		b.type = 'button';
		b.setAttribute('role', 'menuitem');
		b.textContent = label;
		b.addEventListener('click', () => {
			run();
			closeMenu();
			view.focus();
		});
		el.appendChild(b);
		return b;
	};
	const suggestions = s.suggest(word).slice(0, 6);
	if (suggestions.length === 0) {
		const none = document.createElement('div');
		none.className = 'spell-none';
		none.textContent = 'No suggestions';
		el.appendChild(none);
	}
	for (const sug of suggestions) {
		item(sug, () => {
			if (view.state.sliceDoc(from, from + word.length) === word) {
				view.dispatch({ changes: { from, to: from + word.length, insert: sug }, userEvent: 'input.spell' });
			}
		});
	}
	const sep = document.createElement('hr');
	el.appendChild(sep);
	item('Add to dictionary', () => {
		addToDictionary(word);
		view.dispatch({ effects: recheck.of(null) });
	});
	Object.assign(el.style, {
		position: 'fixed',
		left: `${Math.min(x, window.innerWidth - 220)}px`,
		top: `${Math.min(y, window.innerHeight - 260)}px`,
		zIndex: '1000'
	});
	document.body.appendChild(el);
	menu = el;
	(el.querySelector('button') as HTMLButtonElement | null)?.focus();
	document.addEventListener('pointerdown', onOutside, true);
	document.addEventListener('keydown', onKey, true);
}
