// Tracked changes (suggestions) of a live document.
//
// In the live Y.Doc they sit in the Y.Map "suggestions", keyed by a UUID,
// each value a plain object anchored with Yjs relative positions (base64):
//   { kind: 'insert', from, to, text, author_id, author_name, created_at }
//     the text in [from, to) was added and awaits review;
//   { kind: 'delete', from, to: null, text, … }
//     `text` was removed at `from`.
// Relative positions survive concurrent edits. In the database
// (table suggestions) they are stored as offsets into files.content, written
// together with the text, and turned back into relative positions on load.

import * as Y from 'yjs';
import type { PoolClient } from 'pg';

export const SUGGESTIONS_MAP = 'suggestions';
export const COLLAB_TEXT = 'content';

const UUID_RE = /^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/i;
/** Per-file cap, and the longest text one suggestion may carry. */
const MAX_SUGGESTIONS = 2000;
const MAX_TEXT = 200_000;

export interface Entry {
	kind: 'insert' | 'delete';
	from: string;
	to: string | null;
	text: string;
	author_id: string | null;
	author_name: string;
	created_at: string;
}

interface Row {
	id: string;
	kind: 'insert' | 'delete';
	pos_from: number;
	pos_to: number;
	text: string;
	author_id: string | null;
	author_name: string | null;
	created_at: string;
}

const encode = (rp: Y.RelativePosition): string =>
	Buffer.from(Y.encodeRelativePosition(rp)).toString('base64');

function absolute(doc: Y.Doc, ytext: Y.Text, enc: string | null): number | null {
	if (!enc) return null;
	try {
		const rp = Y.decodeRelativePosition(new Uint8Array(Buffer.from(enc, 'base64')));
		const abs = Y.createAbsolutePositionFromRelativePosition(rp, doc);
		return abs && abs.type === ytext ? abs.index : null;
	} catch {
		return null;
	}
}

/**
 * Where a stored insertion sits now: its offsets when the text there still
 * matches, else the nearest place the same text occurs (the file was edited
 * outside a live session), else nowhere.
 */
function locateInsert(content: string, r: Row): [number, number] | null {
	if (content.slice(r.pos_from, r.pos_to) === r.text) return [r.pos_from, r.pos_to];
	if (!r.text) return null;
	let best = -1;
	let at = content.indexOf(r.text);
	while (at !== -1) {
		if (best === -1 || Math.abs(at - r.pos_from) < Math.abs(best - r.pos_from)) best = at;
		at = content.indexOf(r.text, at + 1);
	}
	return best === -1 ? null : [best, best + r.text.length];
}

/** Fill the document's suggestion map from the database (fresh load). */
export async function loadSuggestions(
	client: PoolClient,
	doc: Y.Doc,
	projectId: string,
	path: string,
): Promise<number> {
	const map = doc.getMap<Entry>(SUGGESTIONS_MAP);
	if (map.size > 0) return 0;
	const ytext = doc.getText(COLLAB_TEXT);
	const content = ytext.toString();
	const r = await client.query<Row>(
		`select s.id, s.kind, s.pos_from, s.pos_to, s.text, s.author_id,
		        coalesce(nullif(u.display_name, ''), u.email) as author_name,
		        s.created_at::text as created_at
		 from suggestions s
		 join files f on f.id = s.file_id
		 left join users u on u.id = s.author_id
		 where f.project_id = $1 and f.path = $2
		 order by s.created_at`,
		[projectId, path],
	);
	let n = 0;
	doc.transact(() => {
		for (const row of r.rows) {
			let from = row.pos_from;
			let to = row.pos_to;
			if (row.kind === 'insert') {
				const at = locateInsert(content, row);
				if (!at) continue;
				[from, to] = at;
			} else {
				from = Math.min(from, content.length);
				to = from;
			}
			map.set(row.id, {
				kind: row.kind,
				from: encode(Y.createRelativePositionFromTypeIndex(ytext, from, 0)),
				to: row.kind === 'insert' ? encode(Y.createRelativePositionFromTypeIndex(ytext, to, -1)) : null,
				text: row.kind === 'delete' ? row.text : '',
				author_id: row.author_id,
				author_name: row.author_name ?? 'Someone',
				created_at: row.created_at,
			});
			n++;
		}
	}, 'thotex-seed');
	return n;
}

/**
 * Replace the file's stored suggestions with the live ones, as offsets into
 * `content` (the text written in the same transaction). Malformed entries
 * are skipped.
 */
export async function storeSuggestions(
	client: PoolClient,
	doc: Y.Doc,
	projectId: string,
	fileId: string,
	content: string,
): Promise<number> {
	const ytext = doc.getText(COLLAB_TEXT);
	const map = doc.getMap<Entry>(SUGGESTIONS_MAP);
	const rows: [string, string, number, number, string, string | null, string][] = [];
	for (const [id, e] of map.entries()) {
		if (rows.length >= MAX_SUGGESTIONS) break;
		if (!UUID_RE.test(id) || !e || (e.kind !== 'insert' && e.kind !== 'delete')) continue;
		const from = absolute(doc, ytext, e.from);
		if (from === null || from > content.length) continue;
		let to = from;
		let text = typeof e.text === 'string' ? e.text : '';
		if (e.kind === 'insert') {
			const end = absolute(doc, ytext, e.to);
			if (end === null || end <= from || end > content.length) continue;
			to = end;
			text = content.slice(from, to);
		} else if (!text) {
			continue;
		}
		if (text.length > MAX_TEXT) continue;
		const author = typeof e.author_id === 'string' && UUID_RE.test(e.author_id) ? e.author_id : null;
		const created = typeof e.created_at === 'string' && !Number.isNaN(Date.parse(e.created_at)) ? e.created_at : new Date().toISOString();
		rows.push([id, e.kind, from, to, text, author, created]);
	}
	await client.query('delete from suggestions where file_id = $1', [fileId]);
	for (const [id, kind, from, to, text, author, created] of rows) {
		await client.query(
			`insert into suggestions (id, project_id, file_id, kind, pos_from, pos_to, text, author_id, created_at)
			 values ($1, $2, $3, $4, $5, $6, $7,
			         (select id from users where id = $8::uuid), $9::timestamptz)
			 on conflict (id) do nothing`,
			[id, projectId, fileId, kind, from, to, text, author, created],
		);
	}
	return rows.length;
}
