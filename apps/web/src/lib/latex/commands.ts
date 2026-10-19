/**
 * Editor formatting/insert commands for the LaTeX toolbar and menus.
 * Each command acts on a CodeMirror EditorView and keeps focus in the editor.
 */
import { EditorSelection } from '@codemirror/state';
import type { EditorView } from '@codemirror/view';

/** Wrap every selection in `before`/`after`; with an empty selection, place the cursor inside. */
export function wrap(view: EditorView, before: string, after: string, placeholder = ''): void {
	const tr = view.state.changeByRange((range) => {
		const text = view.state.sliceDoc(range.from, range.to) || placeholder;
		const insert = before + text + after;
		const start = range.from + before.length;
		return {
			changes: { from: range.from, to: range.to, insert },
			range: EditorSelection.range(start, start + text.length)
		};
	});
	view.dispatch(view.state.update(tr, { scrollIntoView: true, userEvent: 'input' }));
	view.focus();
}

/** Insert a snippet at the main cursor. `|` marks where the cursor lands (first occurrence). */
export function insertSnippet(view: EditorView, snippet: string): void {
	const { from, to } = view.state.selection.main;
	const selected = view.state.sliceDoc(from, to);
	// Locate the caret marker before splicing in the selection (which may contain "|").
	const bar = snippet.indexOf('|');
	const head = bar >= 0 ? snippet.slice(0, bar).replace('$SEL', selected) : snippet.replace('$SEL', selected);
	const tail = bar >= 0 ? snippet.slice(bar + 1).replace(snippet.slice(0, bar).includes('$SEL') ? '\u0000' : '$SEL', selected) : '';
	const text = head + tail;
	const caret = bar >= 0 ? head.length : -1;
	// Block snippets start on their own line.
	const lineStart = view.state.doc.lineAt(from);
	const needsNewline = snippet.startsWith('\n') ? false : /^\\begin/.test(snippet) && from > lineStart.from;
	const prefix = needsNewline ? '\n' : '';
	view.dispatch({
		changes: { from, to, insert: prefix + text },
		selection: { anchor: from + prefix.length + (caret >= 0 ? caret : text.length) },
		scrollIntoView: true,
		userEvent: 'input'
	});
	view.focus();
}

const SECTION_CMDS = ['part', 'chapter', 'section', 'subsection', 'subsubsection', 'paragraph', 'subparagraph'];

/** Set the current line's heading level (`null` → plain paragraph). */
export function setHeading(view: EditorView, cmd: string | null): void {
	const line = view.state.doc.lineAt(view.state.selection.main.head);
	const m = new RegExp(`^(\\s*)\\\\(${SECTION_CMDS.join('|')})\\*?\\{(.*)\\}\\s*$`).exec(line.text);
	const inner = m ? m[3] : line.text.trim();
	const indent = m ? m[1] : (/^\s*/.exec(line.text)?.[0] ?? '');
	const insert = cmd ? `${indent}\\${cmd}{${inner}}` : `${indent}${inner}`;
	const cursor = line.from + insert.length - (cmd ? 1 : 0);
	view.dispatch({
		changes: { from: line.from, to: line.to, insert },
		selection: { anchor: cursor },
		userEvent: 'input'
	});
	view.focus();
}

/** Current line's heading command, if any (for the toolbar's paragraph-style label). */
export function currentHeading(view: EditorView): string | null {
	const line = view.state.doc.lineAt(view.state.selection.main.head);
	return new RegExp(`^\\s*\\\\(${SECTION_CMDS.join('|')})\\*?\\{`).exec(line.text)?.[1] ?? null;
}

/** Turn the selected lines into an itemize/enumerate list. */
export function insertList(view: EditorView, env: 'itemize' | 'enumerate'): void {
	const { from, to } = view.state.selection.main;
	const first = view.state.doc.lineAt(from);
	const last = view.state.doc.lineAt(to);
	const body = view.state.sliceDoc(first.from, last.to);
	const items = body.trim()
		? body
				.split('\n')
				.map((l) => `  \\item ${l.trim()}`)
				.join('\n')
		: '  \\item ';
	const insert = `\\begin{${env}}\n${items}\n\\end{${env}}`;
	const caret = first.from + insert.length - `\n\\end{${env}}`.length;
	view.dispatch({
		changes: { from: first.from, to: last.to, insert },
		selection: { anchor: caret },
		userEvent: 'input'
	});
	view.focus();
}

/** Toggle a "% " comment prefix on the selected lines. */
export function toggleComment(view: EditorView): void {
	const { from, to } = view.state.selection.main;
	const doc = view.state.doc;
	const lines = [];
	for (let n = doc.lineAt(from).number; n <= doc.lineAt(to).number; n++) lines.push(doc.line(n));
	const allCommented = lines.every((l) => /^\s*%/.test(l.text) || !l.text.trim());
	view.dispatch({
		changes: lines.map((l) => {
			if (allCommented) {
				const m = /^(\s*)% ?/.exec(l.text);
				return m ? { from: l.from + m[1].length, to: l.from + m[0].length, insert: '' } : { from: l.from };
			}
			return { from: l.from, insert: '% ' };
		}),
		userEvent: 'input'
	});
	view.focus();
}

/** Move the cursor to a 1-based line and centre it. */
export function gotoLine(view: EditorView, line: number): void {
	const n = Math.max(1, Math.min(line, view.state.doc.lines));
	const pos = view.state.doc.line(n).from;
	view.dispatch({ selection: { anchor: pos }, scrollIntoView: true });
	view.focus();
}

export const SNIPPETS = {
	inlineMath: '\\($SEL|\\)',
	displayMath: '\\[\n  $SEL|\n\\]',
	equation: '\\begin{equation}\n  $SEL|\n  \\label{eq:}\n\\end{equation}',
	align: '\\begin{align}\n  $SEL|\n\\end{align}',
	figure:
		'\\begin{figure}[htbp]\n  \\centering\n  \\includegraphics[width=0.8\\linewidth]{|}\n  \\caption{Caption}\n  \\label{fig:}\n\\end{figure}',
	table:
		'\\begin{table}[htbp]\n  \\centering\n  \\begin{tabular}{lll}\n    \\hline\n    | &  &  \\\\\n    \\hline\n     &  &  \\\\\n    \\hline\n  \\end{tabular}\n  \\caption{Caption}\n  \\label{tab:}\n\\end{table}',
	link: '\\href{|}{$SEL}',
	ref: '\\ref{|}',
	cite: '\\cite{|}',
	footnote: '\\footnote{$SEL|}',
	abstract: '\\begin{abstract}\n  $SEL|\n\\end{abstract}',
	title: '\\title{|}\n\\author{}\n\\date{\\today}\n\\maketitle'
} as const;

export const SYMBOLS: { label: string; tex: string }[] = [
	{ label: 'α', tex: '\\alpha' },
	{ label: 'β', tex: '\\beta' },
	{ label: 'γ', tex: '\\gamma' },
	{ label: 'δ', tex: '\\delta' },
	{ label: 'ε', tex: '\\epsilon' },
	{ label: 'θ', tex: '\\theta' },
	{ label: 'λ', tex: '\\lambda' },
	{ label: 'μ', tex: '\\mu' },
	{ label: 'π', tex: '\\pi' },
	{ label: 'σ', tex: '\\sigma' },
	{ label: 'φ', tex: '\\phi' },
	{ label: 'ω', tex: '\\omega' },
	{ label: 'Σ', tex: '\\Sigma' },
	{ label: 'Δ', tex: '\\Delta' },
	{ label: 'Ω', tex: '\\Omega' },
	{ label: '∞', tex: '\\infty' },
	{ label: '∂', tex: '\\partial' },
	{ label: '∇', tex: '\\nabla' },
	{ label: '∫', tex: '\\int' },
	{ label: '∑', tex: '\\sum' },
	{ label: '∏', tex: '\\prod' },
	{ label: '√', tex: '\\sqrt{}' },
	{ label: '≤', tex: '\\leq' },
	{ label: '≥', tex: '\\geq' },
	{ label: '≠', tex: '\\neq' },
	{ label: '≈', tex: '\\approx' },
	{ label: '±', tex: '\\pm' },
	{ label: '×', tex: '\\times' },
	{ label: '÷', tex: '\\div' },
	{ label: '→', tex: '\\rightarrow' },
	{ label: '⇒', tex: '\\Rightarrow' },
	{ label: '⇔', tex: '\\Leftrightarrow' },
	{ label: '∈', tex: '\\in' },
	{ label: '∉', tex: '\\notin' },
	{ label: '⊂', tex: '\\subset' },
	{ label: '∪', tex: '\\cup' },
	{ label: '∩', tex: '\\cap' },
	{ label: '∀', tex: '\\forall' },
	{ label: '∃', tex: '\\exists' },
	{ label: 'ℝ', tex: '\\mathbb{R}' }
];
