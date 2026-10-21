// The typesettable block around the cursor, for the live preview: display
// math, a TikZ picture, a tabular, or a whole figure / table (without its
// caption and label, which need a float).

const MATH = new Set(['equation', 'equation*', 'align', 'align*', 'gather', 'gather*', 'multline', 'multline*', 'flalign', 'flalign*', 'alignat', 'alignat*', 'displaymath', 'math']);
const PICTURE = new Set(['tikzpicture', 'tikzcd', 'circuitikz', 'pgfpicture', 'forest', 'tabular', 'tabular*', 'tabularx', 'longtable', 'array']);
const FLOAT = new Set(['figure', 'figure*', 'table', 'table*', 'wrapfigure', 'subfigure']);

export interface Snippet {
	/** What goes inside the preview environment. */
	body: string;
	/** Environment name, or "\\[" for display math. */
	env: string;
	from: number;
	to: number;
}

const MAX = 60_000;

/** Remove \caption{…} / \label{…} (balanced braces) from a float's content. */
function stripFloatOnly(s: string): string {
	let out = '';
	let i = 0;
	const re = /\\(caption|label|captionof)\*?(\[[^\]]*\])?\{/g;
	for (let m; (m = re.exec(s)); ) {
		out += s.slice(i, m.index);
		let depth = 1;
		let j = m.index + m[0].length;
		while (j < s.length && depth > 0) {
			if (s[j] === '\\') j++;
			else if (s[j] === '{') depth++;
			else if (s[j] === '}') depth--;
			j++;
		}
		i = j;
		re.lastIndex = j;
	}
	return out + s.slice(i);
}

/** Strip comments, keeping escaped percent signs. */
function uncomment(s: string): string {
	return s.replace(/(^|[^\\])%.*$/gm, '$1');
}

export function snippetAt(doc: string, pos: number): Snippet | null {
	// Environments containing the cursor, outermost first.
	const re = /\\(begin|end)\{([^}]+)\}/g;
	const stack: { env: string; start: number; inner: number }[] = [];
	let found: Snippet | null = null;
	for (let m; (m = re.exec(doc)); ) {
		// Skip commented-out markers.
		const lineStart = doc.lastIndexOf('\n', m.index) + 1;
		if (/(^|[^\\])%/.test(doc.slice(lineStart, m.index))) continue;
		if (m[1] === 'begin') {
			stack.push({ env: m[2], start: m.index, inner: m.index + m[0].length });
			continue;
		}
		const open = stack.pop();
		if (!open || open.env !== m[2]) continue;
		const end = m.index + m[0].length;
		if (open.start > pos || end < pos) continue;
		const env = open.env;
		if (!(MATH.has(env) || PICTURE.has(env) || FLOAT.has(env))) continue;
		// Keep the outermost interesting block (a figure over its tikzpicture).
		if (found && found.from <= open.start && found.to >= end) continue;
		let body: string;
		if (FLOAT.has(env)) {
			const inner = stripFloatOnly(uncomment(doc.slice(open.inner, m.index))).replace(/^\s*\[[^\]]*\]/, '');
			body = `\\begin{minipage}{\\linewidth}\\centering\n${inner.trim()}\n\\end{minipage}`;
		} else if (MATH.has(env)) {
			body = `\\begin{minipage}{\\linewidth}\n${uncomment(doc.slice(open.start, end))}\n\\end{minipage}`;
		} else {
			body = uncomment(doc.slice(open.start, end));
		}
		found = { body, env, from: open.start, to: end };
	}
	if (!found) {
		// \[ … \] around the cursor.
		const a = doc.lastIndexOf('\\[', pos);
		const close = doc.lastIndexOf('\\]', pos - 1);
		const b = doc.indexOf('\\]', Math.max(pos - 1, 0));
		if (a >= 0 && (close < a || close < 0) && b > a) {
			found = {
				body: `\\begin{minipage}{\\linewidth}\n${uncomment(doc.slice(a, b + 2))}\n\\end{minipage}`,
				env: '\\[',
				from: a,
				to: b + 2
			};
		}
	}
	if (!found || found.body.length > MAX || !found.body.replace(/\\(begin|end)\{[^}]*\}|\\centering|\\linewidth|\s/g, '')) return null;
	return found;
}

/** The preamble of a main document: everything before \begin{document}. */
export function preambleOf(root: string): string | null {
	const i = root.indexOf('\\begin{document}');
	if (i < 0 || !/\\documentclass/.test(root.slice(0, i))) return null;
	return root.slice(0, i);
}
