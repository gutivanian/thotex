// Visual editor: LaTeX shown as formatted text inside CodeMirror.
//
// The source stays the document: nothing is rewritten. Decorations hide
// markup and style what it means — headings, bold/italic, lists, rendered
// math (KaTeX), a folded preamble — and every construct the cursor or
// selection touches is shown as plain source again, so it can be edited.

import katex from 'katex';
import 'katex/dist/katex.min.css';
import { Decoration, EditorView, WidgetType, type DecorationSet } from '@codemirror/view';
import { EditorSelection, StateField, type EditorState, type Extension, type Range } from '@codemirror/state';
import { inRegions, matchBrace, scanRegions } from './regions';

// ---- widgets ----

class MathWidget extends WidgetType {
	constructor(
		readonly src: string,
		readonly display: boolean
	) {
		super();
	}
	eq(o: MathWidget) {
		return o.src === this.src && o.display === this.display;
	}
	toDOM() {
		const el = document.createElement(this.display ? 'div' : 'span');
		el.className = this.display ? 'cm-v-math cm-v-math-display' : 'cm-v-math';
		// \label has no meaning for the preview.
		const src = this.src.replace(/\\label\{[^}]*\}/g, '').replace(/\\(begin|end)\{(equation|displaymath|math)\*?\}/g, '');
		try {
			katex.render(src, el, { displayMode: this.display, throwOnError: false, strict: 'ignore', trust: false });
		} catch {
			el.textContent = this.src;
		}
		return el;
	}
	ignoreEvent() {
		return false;
	}
}

class LabelWidget extends WidgetType {
	constructor(
		readonly text: string,
		readonly cls: string,
		readonly block = false
	) {
		super();
	}
	eq(o: LabelWidget) {
		return o.text === this.text && o.cls === this.cls;
	}
	toDOM() {
		const el = document.createElement(this.block ? 'div' : 'span');
		el.className = this.cls;
		el.textContent = this.text;
		return el;
	}
	ignoreEvent() {
		return false;
	}
}

// ---- building decorations ----

const HEADINGS: Record<string, string> = {
	part: 'cm-v-h0',
	chapter: 'cm-v-h1',
	section: 'cm-v-h2',
	subsection: 'cm-v-h3',
	subsubsection: 'cm-v-h4',
	paragraph: 'cm-v-h5'
};
const INLINE: Record<string, string> = {
	textbf: 'cm-v-bold',
	textit: 'cm-v-italic',
	emph: 'cm-v-italic',
	textsl: 'cm-v-italic',
	underline: 'cm-v-underline',
	texttt: 'cm-v-mono',
	textsc: 'cm-v-smallcaps',
	footnote: 'cm-v-footnote'
};
const REFS = new Set(['cite', 'citep', 'citet', 'parencite', 'textcite', 'autocite', 'ref', 'eqref', 'autoref', 'cref', 'Cref', 'pageref', 'label']);
const hide = Decoration.replace({});

function touches(state: EditorState, from: number, to: number): boolean {
	return state.selection.ranges.some((r) => r.from <= to && r.to >= from);
}

/** Whether [from, to) covers whole lines (only whitespace around it on its lines). */
function wholeLines(state: EditorState, from: number, to: number): boolean {
	const a = state.doc.lineAt(from);
	const b = state.doc.lineAt(to);
	return state.sliceDoc(a.from, from).trim() === '' && state.sliceDoc(to, b.to).trim() === '';
}

function build(state: EditorState): DecorationSet {
	const text = state.doc.toString();
	const regions = scanRegions(text);
	const out: Range<Decoration>[] = [];
	const replaced: [number, number][] = [];
	const free = (from: number, to: number) => !replaced.some(([a, b]) => from < b && to > a);
	const replace = (from: number, to: number, deco: Decoration) => {
		if (from >= to || !free(from, to)) return false;
		replaced.push([from, to]);
		out.push(deco.range(from, to));
		return true;
	};

	// Preamble: folded to one line until the cursor enters it.
	const begin = text.indexOf('\\begin{document}');
	let bodyStart = 0;
	if (begin > 0) {
		const line = state.doc.lineAt(begin);
		bodyStart = line.to;
		if (!touches(state, 0, line.to)) {
			const n = line.number;
			replace(0, line.to, Decoration.replace({ widget: new LabelWidget(`Preamble · ${n} lines`, 'cm-v-preamble', true), block: true }));
		}
	}
	const end = text.lastIndexOf('\\end{document}');
	if (end > bodyStart && !touches(state, end, end + 14)) {
		replace(end, end + 14, Decoration.replace({ widget: new LabelWidget('End of document', 'cm-v-docend') }));
	}

	// Math rendered with KaTeX.
	for (const r of regions) {
		if (r.kind !== 'math' || r.from < bodyStart || touches(state, r.from, r.to) || r.src === undefined) continue;
		const block = !!r.display && wholeLines(state, r.from, r.to);
		const src = r.src;
		if (block) {
			const a = state.doc.lineAt(r.from).from;
			const b = state.doc.lineAt(r.to).to;
			replace(a, b, Decoration.replace({ widget: new MathWidget(src, true), block: true }));
		} else {
			replace(r.from, r.to, Decoration.replace({ widget: new MathWidget(src, !!r.display) }));
		}
	}
	const skip = (from: number, to: number) => from < bodyStart || inRegions(regions, from, to);

	// Commands with one braced argument: headings, inline styles, references.
	const cmd = /\\([a-zA-Z]+)(\*?)(?=\{)/g;
	let m: RegExpExecArray | null;
	while ((m = cmd.exec(text))) {
		const name = m[1];
		const start = m.index;
		const open = start + m[0].length;
		if (skip(start, open)) continue;
		const heading = HEADINGS[name];
		const inline = INLINE[name];
		const ref = REFS.has(name);
		if (!heading && !inline && !ref) continue;
		const close = matchBrace(text, open);
		if (close < 0) continue;
		if (touches(state, start, close + 1)) continue;
		if (ref) {
			out.push(Decoration.mark({ class: name === 'label' ? 'cm-v-label' : 'cm-v-ref' }).range(start, close + 1));
			continue;
		}
		if (!replace(start, open + 1, hide) || !replace(close, close + 1, hide)) continue;
		if (open + 1 < close) out.push(Decoration.mark({ class: heading ?? inline }).range(open + 1, close));
		if (heading) out.push(Decoration.line({ class: `${heading}-line` }).range(state.doc.lineAt(start).from));
	}

	// Lists: \item as a bullet or a number; environment lines dimmed.
	const env = /\\(begin|end)\{(itemize|enumerate|description)\}|\\item\b(\[[^\]]*\])?/g;
	const stack: { kind: string; n: number }[] = [];
	while ((m = env.exec(text))) {
		const start = m.index;
		if (skip(start, start + m[0].length)) continue;
		if (m[1] === 'begin') stack.push({ kind: m[2], n: 0 });
		else if (m[1] === 'end') stack.pop();
		if (m[1]) {
			if (!touches(state, start, start + m[0].length)) {
				out.push(Decoration.mark({ class: 'cm-v-env' }).range(start, start + m[0].length));
			}
			continue;
		}
		const top = stack[stack.length - 1];
		if (top) top.n++;
		const endAt = start + m[0].length + (text[start + m[0].length] === ' ' ? 1 : 0);
		if (touches(state, start, endAt)) continue;
		const opt = m[3];
		const label = opt ? opt.slice(1, -1) : top?.kind === 'enumerate' ? `${top.n}.` : '•';
		replace(start, endAt, Decoration.replace({ widget: new LabelWidget(label, opt ? 'cm-v-item cm-v-item-desc' : 'cm-v-item') }));
	}

	// Title and contents placeholders.
	for (const [needle, label] of [
		['\\maketitle', 'Title'],
		['\\tableofcontents', 'Table of contents']
	] as const) {
		let at = text.indexOf(needle, bodyStart);
		while (at >= 0) {
			const to = at + needle.length;
			if (!skip(at, to) && !touches(state, at, to)) {
				replace(at, to, Decoration.replace({ widget: new LabelWidget(label, 'cm-v-chip') }));
			}
			at = text.indexOf(needle, to);
		}
	}

	return Decoration.set(out, true);
}

const field = StateField.define<DecorationSet>({
	create: build,
	update(deco, tr) {
		return tr.docChanged || tr.selection ? build(tr.state) : deco;
	},
	provide: (f) => EditorView.decorations.from(f)
});

const theme = EditorView.baseTheme({
	'.cm-v-h0, .cm-v-h1': { fontSize: '1.6em', fontWeight: '700', fontFamily: 'var(--font-sans)' },
	'.cm-v-h2': { fontSize: '1.4em', fontWeight: '700', fontFamily: 'var(--font-sans)' },
	'.cm-v-h3': { fontSize: '1.2em', fontWeight: '650', fontFamily: 'var(--font-sans)' },
	'.cm-v-h4, .cm-v-h5': { fontSize: '1.05em', fontWeight: '650', fontFamily: 'var(--font-sans)' },
	'.cm-v-h1-line, .cm-v-h2-line': { paddingTop: '0.4em' },
	'.cm-v-bold': { fontWeight: '700' },
	'.cm-v-italic': { fontStyle: 'italic' },
	'.cm-v-underline': { textDecoration: 'underline' },
	'.cm-v-mono': { fontFamily: 'var(--font-mono)' },
	'.cm-v-smallcaps': { fontVariant: 'small-caps' },
	'.cm-v-footnote': { fontSize: '0.85em', color: 'var(--c-muted)' },
	'.cm-v-ref': { color: 'var(--c-primary-text)', borderBottom: '1px dotted currentColor' },
	'.cm-v-label': { color: 'var(--c-muted)', fontSize: '0.85em' },
	'.cm-v-env': { color: 'var(--c-muted)', fontSize: '0.85em' },
	'.cm-v-item': { display: 'inline-block', minWidth: '1.4em', color: 'var(--c-primary-text)', fontWeight: '600' },
	'.cm-v-item-desc': { fontWeight: '700', color: 'var(--c-fg)', paddingRight: '0.4em' },
	'.cm-v-math': { cursor: 'pointer', padding: '0 1px' },
	'.cm-v-math-display': { display: 'block', textAlign: 'center', padding: '6px 0' },
	'.cm-v-preamble, .cm-v-docend, .cm-v-chip': {
		display: 'inline-block',
		padding: '1px 8px',
		borderRadius: '999px',
		background: 'var(--c-raised)',
		color: 'var(--c-muted)',
		fontFamily: 'var(--font-sans)',
		fontSize: '12px',
		cursor: 'pointer'
	},
	'.cm-v-preamble': { margin: '4px 0' }
});

/** Clicking a folded preamble or a rendered formula puts the cursor in its source. */
const reveal = EditorView.domEventHandlers({
	mousedown(e, view) {
		const el = (e.target as HTMLElement | null)?.closest?.('.cm-v-preamble, .cm-v-math, .cm-v-chip, .cm-v-docend, .cm-v-item');
		if (!el) return false;
		const pos = view.posAtDOM(el);
		e.preventDefault();
		view.dispatch({ selection: EditorSelection.cursor(pos), scrollIntoView: true });
		view.focus();
		return true;
	}
});

export function visualMode(on: boolean): Extension {
	return on ? [field, theme, reveal, EditorView.lineWrapping] : [];
}
