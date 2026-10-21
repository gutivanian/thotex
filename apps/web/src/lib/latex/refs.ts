// Labels and bibliography keys of a project, and the CodeMirror completion
// that offers them inside \cite{…} and \ref{…} (and their variants).

import { EditorState, type Extension } from '@codemirror/state';
import type { Completion, CompletionContext, CompletionResult } from '@codemirror/autocomplete';

export interface LabelItem {
	key: string;
	file: string;
	line: number;
	context: string;
}

export interface CiteItem {
	key: string;
	file: string;
	type: string;
	title: string;
	author: string;
	year: string;
}

export interface RefIndex {
	labels: LabelItem[];
	cites: CiteItem[];
}

export const EMPTY_INDEX: RefIndex = { labels: [], cites: [] };

/** \label{…} in a .tex source (comments ignored). */
export function parseLabels(file: string, text: string): LabelItem[] {
	const out: LabelItem[] = [];
	text.split('\n').forEach((raw, i) => {
		const line = raw.replace(/(^|[^\\])%.*$/, '$1');
		const re = /\\label\{([^}]+)\}/g;
		let m: RegExpExecArray | null;
		while ((m = re.exec(line))) {
			out.push({ key: m[1].trim(), file, line: i + 1, context: raw.trim().slice(0, 120) });
		}
	});
	return out;
}

function field(entry: string, name: string): string {
	const m = new RegExp(`\\b${name}\\s*=\\s*(\\{((?:[^{}]|\\{[^{}]*\\})*)\\}|"([^"]*)"|(\\w+))`, 'i').exec(entry);
	const v = m ? (m[2] ?? m[3] ?? m[4] ?? '') : '';
	return v.replace(/[{}]/g, '').replace(/\s+/g, ' ').trim();
}

/** Entries of a .bib file. */
export function parseBib(file: string, text: string): CiteItem[] {
	const out: CiteItem[] = [];
	const re = /@(\w+)\s*[{(]\s*([^,\s]+)\s*,/g;
	const starts: { type: string; key: string; at: number }[] = [];
	let m: RegExpExecArray | null;
	while ((m = re.exec(text))) {
		const type = m[1].toLowerCase();
		if (type === 'comment' || type === 'string' || type === 'preamble') continue;
		starts.push({ type, key: m[2], at: m.index });
	}
	starts.forEach((s, i) => {
		const entry = text.slice(s.at, starts[i + 1]?.at ?? text.length);
		out.push({ key: s.key, file, type: s.type, title: field(entry, 'title'), author: field(entry, 'author'), year: field(entry, 'year') });
	});
	return out;
}

/** Keys already in a .bib text. */
export function bibKeys(text: string): Set<string> {
	return new Set(parseBib('', text).map((c) => c.key));
}

const CITE = /\\(?:[a-zA-Z]*cite[a-zA-Z]*|nocite)\*?(?:\[[^\]]*\]){0,2}\{([^}]*)$/;
const REF = /\\(?:ref|eqref|autoref|cref|Cref|pageref|nameref|vref|labelcref)\*?\{([^}]*)$/;

function shortAuthor(a: string): string {
	const first = a.split(/\s+and\s+/i)[0] ?? '';
	const last = first.includes(',') ? first.split(',')[0] : first.split(' ').pop() ?? '';
	return a.includes(' and ') ? `${last} et al.` : last;
}

/** Completion inside \cite{…} / \ref{…}; `index` is read on every request. */
export function refCompletion(index: () => RefIndex): Extension {
	const source = (ctx: CompletionContext): CompletionResult | null => {
		const line = ctx.state.doc.lineAt(ctx.pos);
		const before = line.text.slice(0, ctx.pos - line.from);
		const cite = CITE.exec(before);
		const ref = cite ? null : REF.exec(before);
		const inside = cite?.[1] ?? ref?.[1];
		if (inside === undefined) return null;
		// Several keys: complete the one after the last comma.
		const current = inside.slice(inside.lastIndexOf(',') + 1).trimStart();
		const from = ctx.pos - current.length;
		const idx = index();
		const options: Completion[] = cite
			? idx.cites.map((c) => ({
					label: c.key,
					type: 'text',
					detail: [shortAuthor(c.author), c.year].filter(Boolean).join(' '),
					info: c.title || undefined,
					boost: 0
				}))
			: idx.labels.map((l) => ({ label: l.key, type: 'variable', detail: `${l.file}:${l.line}`, info: l.context }));
		if (options.length === 0) return null;
		return { from, options, validFor: /^[^,}\s]*$/ };
	};
	return EditorState.languageData.of(() => [{ autocomplete: source }]);
}
