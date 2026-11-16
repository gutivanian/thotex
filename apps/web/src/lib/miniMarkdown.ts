/**
 * Small, safe Markdown for Claude's replies: paragraphs, headings, lists,
 * fenced and inline code, bold, and `file.tex:12` references turned into
 * links (data-path / data-line) the panel opens in the editor. Everything
 * is escaped first, so no HTML from the reply reaches the page.
 */

function esc(s: string): string {
	return s.replace(/&/g, '&amp;').replace(/</g, '&lt;').replace(/>/g, '&gt;').replace(/"/g, '&quot;');
}

const FILE_REF = /\b([\w./-]+\.(?:tex|bib|sty|cls|bst|txt|md|dtx|ins|cfg|def|lua)):(\d+)(?:[-–](\d+))?\b/g;

function inline(raw: string): string {
	// Split out inline code first so nothing inside it is formatted.
	return raw
		.split(/(`[^`\n]+`)/g)
		.map((part, i) => {
			if (i % 2 === 1) {
				const code = part.slice(1, -1);
				const m = /^([\w./-]+\.(?:tex|bib|sty|cls)):(\d+)$/.exec(code);
				if (m) return `<a href="#" class="ref" data-path="${esc(m[1])}" data-line="${m[2]}"><code>${esc(code)}</code></a>`;
				return `<code>${esc(code)}</code>`;
			}
			return esc(part)
				.replace(/\*\*([^*\n]+)\*\*/g, '<strong>$1</strong>')
				.replace(FILE_REF, (all, path: string, line: string) => `<a href="#" class="ref" data-path="${path}" data-line="${line}">${all}</a>`);
		})
		.join('');
}

export function miniMarkdown(text: string): string {
	const out: string[] = [];
	const lines = text.replace(/\r\n/g, '\n').split('\n');
	let para: string[] = [];
	let list: { tag: 'ul' | 'ol'; items: string[] } | null = null;

	const flushPara = () => {
		if (para.length) out.push(`<p>${para.map(inline).join('<br>')}</p>`);
		para = [];
	};
	const flushList = () => {
		if (list) out.push(`<${list.tag}>${list.items.map((x) => `<li>${inline(x)}</li>`).join('')}</${list.tag}>`);
		list = null;
	};

	for (let i = 0; i < lines.length; i++) {
		const line = lines[i];
		const fence = /^\s*```(\S*)\s*$/.exec(line);
		if (fence) {
			flushPara();
			flushList();
			const body: string[] = [];
			i++;
			while (i < lines.length && !/^\s*```\s*$/.test(lines[i])) body.push(lines[i++]);
			out.push(`<pre><code>${esc(body.join('\n'))}</code></pre>`);
			continue;
		}
		const h = /^(#{1,4})\s+(.*)$/.exec(line);
		if (h) {
			flushPara();
			flushList();
			out.push(`<h4>${inline(h[2])}</h4>`);
			continue;
		}
		const ul = /^\s*[-*]\s+(.*)$/.exec(line);
		const ol = /^\s*\d+[.)]\s+(.*)$/.exec(line);
		if (ul || ol) {
			flushPara();
			const tag = ul ? 'ul' : 'ol';
			if (list && list.tag !== tag) flushList();
			list ??= { tag, items: [] };
			list.items.push((ul ?? ol)![1]);
			continue;
		}
		if (!line.trim()) {
			flushPara();
			flushList();
			continue;
		}
		if (list) {
			// A continuation line of the last item.
			if (/^\s+/.test(line)) {
				list.items[list.items.length - 1] += ` ${line.trim()}`;
				continue;
			}
			flushList();
		}
		para.push(line);
	}
	flushPara();
	flushList();
	return out.join('');
}
