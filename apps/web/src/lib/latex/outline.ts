/**
 * Document outline: sectioning commands in a LaTeX source, with 1-based line
 * numbers, for the file-outline panel. Commented-out lines are skipped.
 */

export interface OutlineItem {
	level: number;
	title: string;
	line: number;
	command: string;
}

const LEVELS: Record<string, number> = {
	part: 0,
	chapter: 1,
	section: 2,
	subsection: 3,
	subsubsection: 4,
	paragraph: 5,
	subparagraph: 6
};

const SECTION =
	/\\(part|chapter|section|subsection|subsubsection|paragraph|subparagraph)\*?\s*(?:\[[^\]]*\])?\s*\{/g;

/** Read a balanced {...} group starting right after the opening brace. */
function readGroup(src: string, start: number): string | null {
	let depth = 1;
	for (let i = start; i < src.length && i < start + 400; i++) {
		const c = src[i];
		if (c === '\\') {
			i++;
			continue;
		}
		if (c === '{') depth++;
		else if (c === '}' && --depth === 0) return src.slice(start, i);
	}
	return null;
}

function stripComment(line: string): string {
	for (let i = 0; i < line.length; i++) {
		if (line[i] === '\\') {
			i++;
			continue;
		}
		if (line[i] === '%') return line.slice(0, i);
	}
	return line;
}

export function buildOutline(src: string): OutlineItem[] {
	const items: OutlineItem[] = [];
	const lines = src.split('\n');
	lines.forEach((raw, idx) => {
		const line = stripComment(raw);
		if (!line.includes('\\')) return;
		SECTION.lastIndex = 0;
		let m: RegExpExecArray | null;
		while ((m = SECTION.exec(line))) {
			// Titles may wrap onto the next lines; a few lines is plenty.
			const rest = lines.slice(idx, idx + 5).join('\n');
			const offset = m.index + m[0].length;
			const title = readGroup(rest, offset) ?? line.slice(offset);
			items.push({
				level: LEVELS[m[1]],
				command: m[1],
				line: idx + 1,
				title: title.replace(/\s+/g, ' ').replace(/\\\w+\s*/g, '').replace(/[{}]/g, '').trim() || '(untitled)'
			});
		}
	});
	return items;
}

/** Word count of the prose in a LaTeX source (rough, Overleaf-style). */
export function countWords(src: string): { words: number; headers: number; mathInline: number; mathDisplay: number } {
	let body = src;
	const begin = body.indexOf('\\begin{document}');
	const end = body.lastIndexOf('\\end{document}');
	if (begin >= 0) body = body.slice(begin + 16, end > begin ? end : undefined);
	body = body
		.split('\n')
		.map(stripComment)
		.join('\n');
	const mathDisplay = (body.match(/\\\[|\$\$|\\begin\{(equation|align|gather|multline)\*?\}/g) ?? []).length;
	const headers = buildOutline(body).length;
	body = body
		.replace(/\\begin\{(equation|align|gather|multline)\*?\}[\s\S]*?\\end\{\1\*?\}/g, ' ')
		.replace(/\\\[[\s\S]*?\\\]/g, ' ')
		.replace(/\$\$[\s\S]*?\$\$/g, ' ');
	const mathInline = (body.match(/\$[^$]+\$|\\\([\s\S]*?\\\)/g) ?? []).length;
	body = body
		// Heading titles are counted as headers, not as words in the text.
		.replace(/\\(?:part|chapter|section|subsection|subsubsection|paragraph|subparagraph)\*?(?:\[[^\]]*\])?\{[^}]*\}/g, ' ')
		.replace(/\$[^$]+\$|\\\([\s\S]*?\\\)/g, ' ')
		.replace(/\\(?:begin|end|label|ref|cite\w*|includegraphics|input|include|usepackage)\*?(?:\[[^\]]*\])?\{[^}]*\}/g, ' ')
		.replace(/\\[a-zA-Z]+\*?/g, ' ')
		.replace(/[{}[\]~\\&_^#%]/g, ' ');
	const words = body.split(/\s+/).filter((w) => /[\p{L}\p{N}]/u.test(w)).length;
	return { words, headers, mathInline, mathDisplay };
}
