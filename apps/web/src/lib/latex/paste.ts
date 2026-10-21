// Paste rich text (Word, Google Docs, web pages) as LaTeX.
//
// The clipboard's HTML is converted: headings → \section…, bold/italic/
// underline → \textbf/\emph/\underline, lists → itemize/enumerate, links →
// \href, tables → tabular, code → \texttt / verbatim, and prose special
// characters are escaped. Plain-text pastes, and text that already looks
// like LaTeX source, are left alone (Ctrl+Shift+V always pastes plain text).

import { EditorView } from '@codemirror/view';
import type { Extension } from '@codemirror/state';

const SPECIAL: Record<string, string> = {
	'\\': '\\textbackslash{}',
	'{': '\\{',
	'}': '\\}',
	$: '\\$',
	'&': '\\&',
	'%': '\\%',
	'#': '\\#',
	_: '\\_',
	'~': '\\textasciitilde{}',
	'^': '\\textasciicircum{}'
};

export function escapeLatex(s: string): string {
	return s
		.replace(/[\\{}$&%#_~^]/g, (c) => SPECIAL[c])
		.replace(/[“”]/g, (c) => (c === '“' ? '``' : "''"))
		.replace(/[‘’]/g, (c) => (c === '‘' ? '`' : "'"))
		.replace(/\u00a0/g, '~')
		.replace(/—/g, '---')
		.replace(/–/g, '--')
		.replace(/…/g, '\\ldots{}');
}

const HEADINGS: Record<string, string> = { H1: 'section', H2: 'section', H3: 'subsection', H4: 'subsubsection', H5: 'paragraph', H6: 'paragraph' };

function inline(node: Node): string {
	if (node.nodeType === Node.TEXT_NODE) return escapeLatex((node.textContent ?? '').replace(/\s+/g, ' '));
	if (node.nodeType !== Node.ELEMENT_NODE) return '';
	const el = node as HTMLElement;
	const inner = () => Array.from(el.childNodes).map(inline).join('');
	const style = (el.getAttribute('style') ?? '').toLowerCase();
	switch (el.tagName) {
		case 'B':
		case 'STRONG':
			return wrap('\\textbf', inner());
		case 'I':
		case 'EM':
		case 'CITE':
			return wrap('\\emph', inner());
		case 'U':
			return wrap('\\underline', inner());
		case 'S':
		case 'DEL':
		case 'STRIKE':
			return inner();
		case 'SUP':
			return `\\textsuperscript{${inner()}}`;
		case 'SUB':
			return `\\textsubscript{${inner()}}`;
		case 'CODE':
		case 'KBD':
		case 'SAMP':
			return `\\texttt{${escapeLatex(el.textContent ?? '')}}`;
		case 'BR':
			return '\\\\\n';
		case 'A': {
			const href = el.getAttribute('href') ?? '';
			const text = inner();
			if (!/^(https?:|mailto:)/i.test(href)) return text;
			return text && text !== escapeLatex(href) ? `\\href{${href.replace(/[%#\\{}]/g, (c) => `\\${c}`)}}{${text}}` : `\\url{${href}}`;
		}
		case 'IMG':
			return '';
		default: {
			let t = inner();
			// Google Docs marks bold/italic with inline styles on spans.
			if (/font-weight:\s*(bold|[6-9]00)/.test(style)) t = wrap('\\textbf', t);
			if (/font-style:\s*italic/.test(style)) t = wrap('\\emph', t);
			if (/text-decoration:[^;]*underline/.test(style)) t = wrap('\\underline', t);
			return t;
		}
	}
}

function wrap(cmd: string, s: string): string {
	const t = s.trim();
	if (!t) return s;
	const lead = s.match(/^\s*/)?.[0] ?? '';
	const trail = s.match(/\s*$/)?.[0] ?? '';
	return `${lead}${cmd}{${t}}${trail}`;
}

function block(node: Node, out: string[], depth = 0): void {
	if (node.nodeType === Node.TEXT_NODE) {
		const t = inline(node).trim();
		if (t) out.push(t);
		return;
	}
	if (node.nodeType !== Node.ELEMENT_NODE) return;
	const el = node as HTMLElement;
	const tag = el.tagName;
	if (tag === 'SCRIPT' || tag === 'STYLE' || tag === 'META' || tag === 'TITLE') return;
	if (HEADINGS[tag]) {
		out.push(`\\${HEADINGS[tag]}{${Array.from(el.childNodes).map(inline).join('').trim()}}`);
		return;
	}
	if (tag === 'P' || tag === 'BLOCKQUOTE' || tag === 'FIGCAPTION') {
		const t = Array.from(el.childNodes).map(inline).join('').trim();
		if (t) out.push(tag === 'BLOCKQUOTE' ? `\\begin{quote}\n${t}\n\\end{quote}` : t);
		return;
	}
	if (tag === 'PRE') {
		out.push(`\\begin{verbatim}\n${el.textContent ?? ''}\n\\end{verbatim}`);
		return;
	}
	if (tag === 'UL' || tag === 'OL') {
		const env = tag === 'OL' ? 'enumerate' : 'itemize';
		const pad = '  '.repeat(depth);
		const items: string[] = [];
		for (const li of Array.from(el.children)) {
			if (li.tagName !== 'LI') continue;
			const nested: string[] = [];
			const text = Array.from(li.childNodes)
				.filter((c) => {
					const isList = c.nodeType === Node.ELEMENT_NODE && ['UL', 'OL'].includes((c as HTMLElement).tagName);
					if (isList) block(c, nested, depth + 1);
					return !isList;
				})
				.map(inline)
				.join('')
				.trim();
			items.push(`${pad}  \\item ${text}${nested.length ? `\n${nested.join('\n')}` : ''}`);
		}
		out.push(`${pad}\\begin{${env}}\n${items.join('\n')}\n${pad}\\end{${env}}`);
		return;
	}
	if (tag === 'TABLE') {
		const rows = Array.from(el.querySelectorAll('tr')).map((tr) =>
			Array.from(tr.querySelectorAll('th,td')).map((c) => Array.from(c.childNodes).map(inline).join('').trim())
		);
		const cols = Math.max(0, ...rows.map((r) => r.length));
		if (cols === 0) return;
		const body = rows.map((r) => `  ${[...r, ...Array(cols - r.length).fill('')].join(' & ')} \\\\`).join('\n');
		out.push(`\\begin{tabular}{${'l'.repeat(cols)}}\n  \\hline\n${body}\n  \\hline\n\\end{tabular}`);
		return;
	}
	if (tag === 'HR') {
		out.push('\\noindent\\rule{\\linewidth}{0.4pt}');
		return;
	}
	const blockKids = Array.from(el.childNodes).some(
		(c) => c.nodeType === Node.ELEMENT_NODE && /^(P|DIV|H[1-6]|UL|OL|TABLE|PRE|BLOCKQUOTE|SECTION|ARTICLE|HR)$/.test((c as HTMLElement).tagName)
	);
	if (blockKids) {
		for (const c of Array.from(el.childNodes)) block(c, out, depth);
	} else {
		const t = inline(el).trim();
		if (t) out.push(t);
	}
}

/** LaTeX for an HTML fragment (paragraphs separated by blank lines). */
export function htmlToLatex(html: string): string {
	const doc = new DOMParser().parseFromString(html, 'text/html');
	const out: string[] = [];
	for (const c of Array.from(doc.body.childNodes)) block(c, out);
	return out.join('\n\n').replace(/\n{3,}/g, '\n\n');
}

const RICH = /<(b|strong|i|em|u|h[1-6]|ul|ol|li|table|a\s|sup|sub|blockquote|span[^>]*font-(weight|style))/i;

/** Paste handler for .tex files. */
export function richPaste(): Extension {
	return EditorView.domEventHandlers({
		paste(e, view) {
			const html = e.clipboardData?.getData('text/html') ?? '';
			const plain = e.clipboardData?.getData('text/plain') ?? '';
			if (!html || !RICH.test(html)) return false;
			// Already LaTeX (copied from a web page showing source): keep it.
			if (/\\[a-zA-Z]+\{/.test(plain) || /\\(begin|end)\{/.test(plain)) return false;
			const latex = htmlToLatex(html).trim();
			if (!latex) return false;
			e.preventDefault();
			view.dispatch(view.state.replaceSelection(latex), { userEvent: 'input.paste', scrollIntoView: true });
			return true;
		}
	});
}
