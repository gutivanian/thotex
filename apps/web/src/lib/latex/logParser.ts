/**
 * TeX log parser: turns a raw XeLaTeX log into structured entries
 * (errors / warnings / typesetting info) with file and line where known.
 *
 * The worker runs XeLaTeX without -file-line-error, so the current file is
 * tracked the way TeX prints it: "(./chapters/intro.tex" opens a file and a
 * matching ")" closes it. Errors start with "! " and carry their line on a
 * following "l.<n> ..." context line.
 */

export type LogLevel = 'error' | 'warning' | 'info';

export interface LogEntry {
	level: LogLevel;
	message: string;
	file: string | null;
	line: number | null;
	/** Raw log excerpt for the detail view. */
	content: string;
}

export interface ParsedLog {
	entries: LogEntry[];
	errors: LogEntry[];
	warnings: LogEntry[];
	info: LogEntry[];
}

// TeX hard-wraps log lines at 79 characters; rejoin before parsing.
const WRAP = 79;

function unwrap(raw: string): string[] {
	const out: string[] = [];
	let buf = '';
	for (const line of raw.replace(/\r\n?/g, '\n').split('\n')) {
		buf += line;
		if (line.length !== WRAP) {
			out.push(buf);
			buf = '';
		}
	}
	if (buf) out.push(buf);
	return out;
}

function normalizeFile(f: string): string {
	return f.replace(/^\.\//, '').trim();
}

const FILE_OPEN = /\((\.?\/?[^\s()"]+?\.(?:tex|sty|cls|bib|bbl|aux|toc|clo|cfg|def|fd|ltx))/g;

export function parseTexLog(raw: string | null | undefined): ParsedLog {
	const entries: LogEntry[] = [];
	if (!raw) return { entries, errors: [], warnings: [], info: [] };
	const lines = unwrap(raw);
	const fileStack: string[] = [];

	const currentFile = (): string | null => {
		for (let i = fileStack.length - 1; i >= 0; i--) {
			const f = fileStack[i];
			if (/\.(tex|bib)$/i.test(f) && !f.startsWith('/')) return f;
		}
		return null;
	};

	/** Update the file stack from the parentheses on a plain log line. */
	const track = (line: string) => {
		let i = 0;
		while (i < line.length) {
			const ch = line[i];
			if (ch === '(') {
				FILE_OPEN.lastIndex = i;
				const m = FILE_OPEN.exec(line);
				if (m && m.index === i) {
					fileStack.push(normalizeFile(m[1]));
					i += m[0].length;
					continue;
				}
				fileStack.push('');
			} else if (ch === ')') {
				fileStack.pop();
			}
			i++;
		}
	};

	for (let i = 0; i < lines.length; i++) {
		const line = lines[i];

		if (line.startsWith('! ')) {
			const message = line.slice(2).trim();
			const excerpt = [line];
			let lineNo: number | null = null;
			for (let j = i + 1; j < Math.min(lines.length, i + 12); j++) {
				excerpt.push(lines[j]);
				const m = /^l\.(\d+)/.exec(lines[j]);
				if (m) {
					lineNo = Number(m[1]);
					if (lines[j + 1] !== undefined) excerpt.push(lines[j + 1]);
					break;
				}
			}
			entries.push({
				level: 'error',
				message,
				file: currentFile(),
				line: lineNo,
				content: excerpt.join('\n').trim()
			});
			continue;
		}

		const warn = /^(LaTeX|Package\s+[\w-]+|Class\s+[\w-]+|LaTeX Font)\s+Warning:\s*(.*)$/.exec(line);
		if (warn) {
			const pkg = /^Package\s+([\w-]+)/.exec(warn[1])?.[1] ?? /^Class\s+([\w-]+)/.exec(warn[1])?.[1];
			const parts = [warn[2]];
			let j = i + 1;
			// Continuation lines are indented, or prefixed with "(pkg)".
			while (j < lines.length && lines[j].trim() && (/^\s{2,}/.test(lines[j]) || (pkg && lines[j].startsWith(`(${pkg})`)))) {
				parts.push(lines[j].replace(/^\([\w-]+\)\s*/, '').trim());
				j++;
			}
			const message = parts.join(' ').replace(/\s+/g, ' ').trim();
			const ln = /on input line (\d+)/.exec(message);
			entries.push({
				level: 'warning',
				message,
				file: currentFile(),
				line: ln ? Number(ln[1]) : null,
				content: lines.slice(i, j).join('\n')
			});
			i = j - 1;
			continue;
		}

		const box = /^(Overfull|Underfull) \\[hv]box .*?(?:at lines? (\d+)(?:--\d+)?|while \\output)/.exec(line);
		if (box) {
			entries.push({
				level: 'info',
				message: line.replace(/\s*\[\]\s*$/, '').trim(),
				file: currentFile(),
				line: box[2] ? Number(box[2]) : null,
				content: line
			});
			continue;
		}

		if (/^No file .+\.(?:aux|toc|bbl|lof|lot)\./.test(line)) {
			entries.push({ level: 'info', message: line.trim(), file: null, line: null, content: line });
			continue;
		}

		track(line);
	}

	// Collapse exact duplicates (TeX repeats some warnings on every pass).
	const seen = new Set<string>();
	const unique = entries.filter((e) => {
		const k = `${e.level}|${e.file}|${e.line}|${e.message}`;
		if (seen.has(k)) return false;
		seen.add(k);
		return true;
	});

	return {
		entries: unique,
		errors: unique.filter((e) => e.level === 'error'),
		warnings: unique.filter((e) => e.level === 'warning'),
		info: unique.filter((e) => e.level === 'info')
	};
}
