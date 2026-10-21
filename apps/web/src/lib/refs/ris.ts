// RIS (ReadCube Papers, EndNote, Mendeley, Zotero exports) to BibTeX.

const TYPES: Record<string, string> = {
	JOUR: 'article',
	JFULL: 'article',
	MGZN: 'article',
	BOOK: 'book',
	EBOOK: 'book',
	CHAP: 'incollection',
	ECHAP: 'incollection',
	CONF: 'inproceedings',
	CPAPER: 'inproceedings',
	THES: 'phdthesis',
	RPRT: 'techreport',
	ELEC: 'misc',
	WEB: 'misc'
};

function escape(s: string): string {
	return s.replace(/[{}&%$#_]/g, (c) => `\\${c}`);
}

function keyFor(author: string, year: string, title: string, taken: Set<string>): string {
	const last = (author.split(',')[0] || author.split(' ').pop() || 'ref').toLowerCase().replace(/[^a-z0-9]/g, '');
	const word = (title.toLowerCase().split(/\s+/).map((w) => w.replace(/[^a-z0-9]/g, '')).find((w) => w.length > 3) ?? '').slice(0, 20);
	let key = `${last || 'ref'}${year}${word}`;
	let n = 1;
	while (taken.has(key)) key = `${last}${year}${word}${String.fromCharCode(97 + n++)}`;
	taken.add(key);
	return key;
}

/** Convert RIS text to BibTeX entries. */
export function risToBibtex(ris: string): string {
	const out: string[] = [];
	const taken = new Set<string>();
	let rec: Record<string, string[]> = {};
	const flush = () => {
		if (!rec.TY) return;
		const get = (...tags: string[]) => tags.flatMap((t) => rec[t] ?? []);
		const type = TYPES[(rec.TY[0] ?? '').toUpperCase()] ?? 'misc';
		const authors = get('AU', 'A1');
		const title = get('TI', 'T1')[0] ?? '';
		const year = (get('PY', 'Y1', 'DA')[0] ?? '').match(/\d{4}/)?.[0] ?? '';
		const fields: [string, string][] = [['title', `{${escape(title)}}`]];
		if (authors.length) fields.push(['author', escape(authors.join(' and '))]);
		if (year) fields.push(['year', year]);
		const venue = get('JO', 'JF', 'T2', 'BT')[0];
		if (venue) fields.push([type === 'article' ? 'journal' : 'booktitle', escape(venue)]);
		const pages = [get('SP')[0], get('EP')[0]].filter(Boolean).join('--');
		for (const [k, v] of [
			['volume', get('VL')[0]],
			['number', get('IS')[0]],
			['pages', pages],
			['publisher', get('PB')[0] ? escape(get('PB')[0]) : ''],
			['doi', get('DO')[0]],
			['url', get('UR')[0]],
			['abstract', get('AB')[0] ? escape(get('AB')[0]) : '']
		] as [string, string | undefined][]) {
			if (v) fields.push([k, v]);
		}
		const key = keyFor(authors[0] ?? '', year, title, taken);
		out.push(`@${type}{${key},\n${fields.map(([k, v]) => `  ${k} = {${v}}`).join(',\n')}\n}\n`);
		rec = {};
	};
	for (const raw of ris.split(/\r?\n/)) {
		const m = /^([A-Z][A-Z0-9])  - ?(.*)$/.exec(raw);
		if (!m) continue;
		const [, tag, value] = m;
		if (tag === 'ER') {
			flush();
			continue;
		}
		(rec[tag] ??= []).push(value.trim());
	}
	flush();
	return out.join('\n');
}
