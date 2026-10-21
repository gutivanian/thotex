// A light LaTeX scanner shared by spell check and the visual editor: finds
// comments, math and verbatim blocks, and matching braces. It does not
// expand macros; it only has to be right for ordinary documents.

export type RegionKind = 'comment' | 'math' | 'verbatim';

export interface Region {
	kind: RegionKind;
	from: number;
	to: number;
	/** Math: rendered on its own line (\[ \], $$ $$, equation-like envs). */
	display?: boolean;
	/** Math: the source between the delimiters (or the whole environment). */
	src?: string;
}

const MATH_ENVS = new Set([
	'equation', 'equation*', 'align', 'align*', 'gather', 'gather*', 'multline', 'multline*',
	'flalign', 'flalign*', 'alignat', 'alignat*', 'displaymath', 'math', 'eqnarray', 'eqnarray*'
]);
const VERBATIM_ENVS = new Set(['verbatim', 'verbatim*', 'lstlisting', 'minted', 'comment', 'Verbatim']);

function escaped(text: string, i: number): boolean {
	let n = 0;
	for (let j = i - 1; j >= 0 && text[j] === '\\'; j--) n++;
	return n % 2 === 1;
}

/** Index of the `}` matching the `{` at `open`, or -1. */
export function matchBrace(text: string, open: number): number {
	let depth = 0;
	for (let i = open; i < text.length; i++) {
		const c = text[i];
		if (c === '\\') {
			i++;
			continue;
		}
		if (c === '%') {
			const nl = text.indexOf('\n', i);
			if (nl < 0) return -1;
			i = nl;
			continue;
		}
		if (c === '{') depth++;
		else if (c === '}') {
			depth--;
			if (depth === 0) return i;
		}
	}
	return -1;
}

/** Comments, math and verbatim blocks, in document order. */
export function scanRegions(text: string): Region[] {
	const out: Region[] = [];
	const n = text.length;
	let i = 0;
	while (i < n) {
		const c = text[i];
		if (c === '%' && !escaped(text, i)) {
			const nl = text.indexOf('\n', i);
			const end = nl < 0 ? n : nl;
			out.push({ kind: 'comment', from: i, to: end });
			i = end;
			continue;
		}
		if (c === '\\') {
			const next = text[i + 1];
			if (next === '[' || next === '(') {
				const close = next === '[' ? '\\]' : '\\)';
				let j = text.indexOf(close, i + 2);
				while (j >= 0 && escaped(text, j)) j = text.indexOf(close, j + 1);
				if (j >= 0) {
					out.push({ kind: 'math', from: i, to: j + 2, display: next === '[', src: text.slice(i + 2, j) });
					i = j + 2;
					continue;
				}
			}
			if (text.startsWith('\\begin{', i)) {
				const close = text.indexOf('}', i + 7);
				const env = close > 0 ? text.slice(i + 7, close) : '';
				if (MATH_ENVS.has(env) || VERBATIM_ENVS.has(env)) {
					const endTag = `\\end{${env}}`;
					const j = text.indexOf(endTag, close);
					if (j >= 0) {
						const to = j + endTag.length;
						if (VERBATIM_ENVS.has(env)) out.push({ kind: 'verbatim', from: i, to });
						else out.push({ kind: 'math', from: i, to, display: env !== 'math', src: text.slice(i, to) });
						i = to;
						continue;
					}
				}
			}
			if (text.startsWith('\\verb', i) && !/[a-zA-Z]/.test(text[i + 5] ?? '')) {
				const delimAt = text[i + 5] === '*' ? i + 6 : i + 5;
				const d = text[delimAt];
				const j = d ? text.indexOf(d, delimAt + 1) : -1;
				if (j > 0) {
					out.push({ kind: 'verbatim', from: i, to: j + 1 });
					i = j + 1;
					continue;
				}
			}
			i += 2;
			continue;
		}
		if (c === '$' && !escaped(text, i)) {
			const display = text[i + 1] === '$';
			const open = display ? 2 : 1;
			let j = i + open;
			let found = -1;
			while (j < n) {
				if (text[j] === '\\') {
					j += 2;
					continue;
				}
				if (text[j] === '$') {
					if (!display || text[j + 1] === '$') {
						found = j;
						break;
					}
				}
				// Inline math never spans a blank line.
				if (!display && text[j] === '\n' && text[j + 1] === '\n') break;
				j++;
			}
			if (found >= 0) {
				out.push({ kind: 'math', from: i, to: found + open, display, src: text.slice(i + open, found) });
				i = found + open;
				continue;
			}
		}
		i++;
	}
	return out;
}

/** Whether [from, to) overlaps any region. Regions are sorted. */
export function inRegions(regions: Region[], from: number, to: number): boolean {
	let lo = 0;
	let hi = regions.length - 1;
	while (lo <= hi) {
		const mid = (lo + hi) >> 1;
		const r = regions[mid];
		if (r.to <= from) lo = mid + 1;
		else if (r.from >= to) hi = mid - 1;
		else return true;
	}
	return false;
}
