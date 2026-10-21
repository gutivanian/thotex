// Tracked changes (suggestions) for a live document.
//
// They live in the shared Y.Doc next to the text (Y.Map "suggestions", the
// same contract as services/collab/src/suggestions.ts), so every
// collaborator sees them at once; the collaboration service saves them with
// the file. Anchors are Yjs relative positions (base64), which follow the
// text through concurrent edits.
//
// While the author is "suggesting", the editor's own edits are recorded:
// typed text becomes an insertion suggestion (shown highlighted), removed
// text a deletion suggestion (gone from the text, shown struck through
// where it was). The document therefore always reads as if every pending
// suggestion were accepted — which is also what compiles. Accepting an
// insertion or a deletion only drops the record; rejecting undoes it.

import * as Y from 'yjs';
import { ySyncAnnotation } from 'y-codemirror.next';
import { Decoration, EditorView, ViewPlugin, WidgetType, type DecorationSet, type ViewUpdate } from '@codemirror/view';
import { StateEffect, type Extension, type Range, type Transaction } from '@codemirror/state';

export const SUGGESTIONS_MAP = 'suggestions';

/** Y transaction origin of suggestion bookkeeping. */
export const SUGGEST_ORIGIN = { name: 'thotex-suggest' };

export interface SuggestionEntry {
	kind: 'insert' | 'delete';
	from: string;
	to: string | null;
	/** Removed text (delete); empty for insert (the text is in the document). */
	text: string;
	author_id: string | null;
	author_name: string;
	created_at: string;
}

/** A suggestion resolved against the current document. */
export interface Suggestion {
	id: string;
	kind: 'insert' | 'delete';
	from: number;
	/** insert: end of the added text; delete: = from. */
	to: number;
	/** Added text (insert) or removed text (delete). */
	text: string;
	author_id: string | null;
	author_name: string;
	created_at: string;
}

function b64(bytes: Uint8Array): string {
	let s = '';
	for (const b of bytes) s += String.fromCharCode(b);
	return btoa(s);
}

function unb64(s: string): Uint8Array {
	const bin = atob(s);
	const out = new Uint8Array(bin.length);
	for (let i = 0; i < bin.length; i++) out[i] = bin.charCodeAt(i);
	return out;
}

function newId(): string {
	if (typeof crypto !== 'undefined' && 'randomUUID' in crypto) return crypto.randomUUID();
	// RFC 4122 v4 from getRandomValues.
	const b = crypto.getRandomValues(new Uint8Array(16));
	b[6] = (b[6] & 0x0f) | 0x40;
	b[8] = (b[8] & 0x3f) | 0x80;
	const h = [...b].map((x) => x.toString(16).padStart(2, '0')).join('');
	return `${h.slice(0, 8)}-${h.slice(8, 12)}-${h.slice(12, 16)}-${h.slice(16, 20)}-${h.slice(20)}`;
}

export class SuggestionStore {
	readonly ymap: Y.Map<SuggestionEntry>;

	constructor(
		readonly ydoc: Y.Doc,
		readonly ytext: Y.Text
	) {
		this.ymap = ydoc.getMap<SuggestionEntry>(SUGGESTIONS_MAP);
	}

	/** Relative position at `index`: assoc 0 sticks to the next character, -1 to the previous one. */
	rel(index: number, assoc: number): string {
		return b64(Y.encodeRelativePosition(Y.createRelativePositionFromTypeIndex(this.ytext, index, assoc)));
	}

	abs(enc: string | null): number | null {
		if (!enc) return null;
		try {
			const p = Y.createAbsolutePositionFromRelativePosition(Y.decodeRelativePosition(unb64(enc)), this.ydoc);
			return p && p.type === this.ytext ? p.index : null;
		} catch {
			return null;
		}
	}

	/** Every suggestion resolved against the current text, in document order. */
	list(): Suggestion[] {
		const out: Suggestion[] = [];
		const text = this.ytext.toString();
		this.ymap.forEach((e, id) => {
			const from = this.abs(e.from);
			if (from === null) return;
			if (e.kind === 'insert') {
				const to = this.abs(e.to);
				if (to === null || to <= from) return;
				out.push({ id, kind: 'insert', from, to, text: text.slice(from, to), author_id: e.author_id, author_name: e.author_name, created_at: e.created_at });
			} else if (e.kind === 'delete' && e.text) {
				out.push({ id, kind: 'delete', from, to: from, text: e.text, author_id: e.author_id, author_name: e.author_name, created_at: e.created_at });
			}
		});
		return out.sort((a, b) => a.from - b.from || (a.kind === 'delete' ? -1 : 1));
	}

	/** Keep the suggestion's text as it stands. */
	accept(ids: string[]): void {
		this.ydoc.transact(() => {
			for (const id of ids) this.ymap.delete(id);
		}, SUGGEST_ORIGIN);
	}

	/** Undo the suggested change: remove added text, restore removed text. */
	reject(ids: string[]): void {
		const wanted = new Set(ids);
		// Back to front, so earlier offsets stay valid while editing.
		const list = this.list()
			.filter((s) => wanted.has(s.id))
			.sort((a, b) => b.from - a.from);
		this.ydoc.transact(() => {
			for (const s of list) {
				if (s.kind === 'insert') this.ytext.delete(s.from, s.to - s.from);
				else this.ytext.insert(s.from, s.text);
				this.ymap.delete(s.id);
			}
			for (const id of ids) this.ymap.delete(id);
		}, SUGGEST_ORIGIN);
	}

	/** Drop insertions whose text is all gone and empty deletions. */
	cleanup(): void {
		this.ymap.forEach((e, id) => {
			if (e.kind === 'insert') {
				const from = this.abs(e.from);
				const to = this.abs(e.to);
				if (from === null || to === null || to <= from) this.ymap.delete(id);
			} else if (!e.text) {
				this.ymap.delete(id);
			}
		});
	}

	/** Call `fn` (batched to one per frame) whenever text or suggestions change. */
	subscribe(fn: () => void): () => void {
		let queued = false;
		const kick = () => {
			if (queued) return;
			queued = true;
			requestAnimationFrame(() => {
				queued = false;
				fn();
			});
		};
		this.ymap.observe(kick);
		this.ytext.observe(kick);
		kick();
		return () => {
			this.ymap.unobserve(kick);
			this.ytext.unobserve(kick);
		};
	}
}

// ---- editor extension ----

const refresh = StateEffect.define<null>();

class DeletedText extends WidgetType {
	constructor(
		readonly id: string,
		readonly text: string,
		readonly color: string,
		readonly title: string
	) {
		super();
	}
	eq(other: DeletedText) {
		return other.id === this.id && other.text === this.text && other.color === this.color;
	}
	toDOM() {
		const el = document.createElement('span');
		el.className = 'cm-sg-del';
		el.dataset.sg = this.id;
		el.title = this.title;
		el.style.setProperty('--sg', this.color);
		el.textContent = this.text.length > 300 ? `${this.text.slice(0, 300)}…` : this.text;
		return el;
	}
	ignoreEvent() {
		return false;
	}
}

export interface SuggestOptions {
	/** Whether this user's edits are recorded as suggestions right now. */
	enabled: () => boolean;
	author: () => { id: string | null; name: string };
	color: (authorId: string | null) => string;
	/** A suggestion was clicked in the text. */
	onSelect?: (id: string) => void;
}

/** Ranges of `[from, to)` not covered by any of `covers`. */
function uncovered(from: number, to: number, covers: { from: number; to: number }[]): [number, number][] {
	let parts: [number, number][] = [[from, to]];
	for (const c of covers) {
		const next: [number, number][] = [];
		for (const [a, b] of parts) {
			if (c.to <= a || c.from >= b) {
				next.push([a, b]);
				continue;
			}
			if (a < c.from) next.push([a, c.from]);
			if (c.to < b) next.push([c.to, b]);
		}
		parts = next;
	}
	return parts;
}

export function suggestionExtension(store: SuggestionStore, opts: SuggestOptions): Extension {
	const plugin = ViewPlugin.fromClass(
		class {
			decorations: DecorationSet;
			/** Suggestions in the coordinates of the current editor state. */
			last: Suggestion[] = [];
			destroyed = false;
			unobserve: () => void;

			constructor(readonly view: EditorView) {
				this.decorations = this.build();
				// A collaborator added, accepted or rejected something: redraw.
				// Never dispatch from inside an update.
				const kick = () =>
					queueMicrotask(() => {
						if (!this.destroyed) this.view.dispatch({ effects: refresh.of(null) });
					});
				store.ymap.observe(kick);
				this.unobserve = () => store.ymap.unobserve(kick);
			}

			update(u: ViewUpdate) {
				if (u.docChanged && opts.enabled()) this.record(u);
				if (u.docChanged || u.transactions.some((t) => t.effects.some((e) => e.is(refresh)))) {
					this.decorations = this.build();
				}
			}

			destroy() {
				this.destroyed = true;
				this.unobserve();
			}

			build(): DecorationSet {
				const len = this.view.state.doc.length;
				// The shared text must match the editor to resolve positions.
				if (store.ytext.length !== len) return this.decorations ?? Decoration.none;
				const list = store.list();
				this.last = list;
				const decos: Range<Decoration>[] = [];
				for (const s of list) {
					const color = opts.color(s.author_id);
					if (s.kind === 'insert' && s.to <= len) {
						decos.push(
							Decoration.mark({
								class: 'cm-sg-ins',
								attributes: { 'data-sg': s.id, style: `--sg: ${color}`, title: `${s.author_name} added` }
							}).range(s.from, s.to)
						);
					} else if (s.kind === 'delete' && s.from <= len) {
						decos.push(
							Decoration.widget({ widget: new DeletedText(s.id, s.text, color, `${s.author_name} deleted`), side: -1 }).range(s.from)
						);
					}
				}
				return Decoration.set(decos, true);
			}

			/** Turn this user's edits in `u` into suggestions. */
			record(u: ViewUpdate) {
				// Edits that came from the shared document (collaborators,
				// accept/reject) are not ours to record.
				const local = u.transactions.filter((t) => t.docChanged && !t.annotation(ySyncAnnotation));
				if (local.length === 0 || store.ytext.length !== u.state.doc.length) return;
				const me = opts.author();
				const before = this.last;
				const mine = before.filter((s) => s.author_id === me.id);
				const now = new Date().toISOString();
				const entry = (kind: 'insert' | 'delete', from: string, to: string | null, text: string): SuggestionEntry => ({
					kind,
					from,
					to,
					text,
					author_id: me.id,
					author_name: me.name,
					created_at: now
				});
				// Positions of transaction `i` mapped into the final state.
				const toFinal = (pos: number, i: number, assoc: number) => {
					for (let k = i + 1; k < u.transactions.length; k++) pos = u.transactions[k].changes.mapPos(pos, assoc);
					return pos;
				};
				store.ydoc.transact(() => {
					u.transactions.forEach((tr: Transaction, i) => {
						if (!local.includes(tr)) return;
						tr.changes.iterChanges((fromA, toA, fromB, toB, inserted) => {
							const at = toFinal(fromB, i, -1);
							if (toA > fromA) {
								// Text this user added and now removes simply disappears.
								const removed = uncovered(fromA, toA, mine.filter((s) => s.kind === 'insert'))
									.map(([a, b]) => tr.startState.doc.sliceString(a, b))
									.join('');
								if (removed) {
									// Backspace / Delete next to an earlier deletion extends it.
									const prev = mine.find((s) => s.kind === 'delete' && (s.from === toA || s.from === fromA));
									if (prev) {
										const text = prev.from === toA ? removed + prev.text : prev.text + removed;
										store.ymap.set(prev.id, { ...entry('delete', store.rel(at, 0), null, text), created_at: prev.created_at });
									} else {
										store.ymap.set(newId(), entry('delete', store.rel(at, 0), null, removed));
									}
								}
							}
							if (toB > fromB) {
								const text = inserted.toString();
								const end = toFinal(toB, i, 1);
								// Typing back exactly what was just deleted cancels the deletion.
								const undone = mine.find((s) => s.kind === 'delete' && s.from === fromA && s.text === text);
								if (undone && toA === fromA) {
									store.ymap.delete(undone.id);
									return;
								}
								// Typing at the edge of one's own insertion grows it;
								// typing inside it is already covered.
								const inside = mine.find((s) => s.kind === 'insert' && s.from < fromA && fromA < s.to);
								if (inside) return;
								const after = mine.find((s) => s.kind === 'insert' && s.to === fromA);
								const beforeIt = mine.find((s) => s.kind === 'insert' && s.from === toA);
								if (after) {
									const e = store.ymap.get(after.id);
									if (e) store.ymap.set(after.id, { ...e, to: store.rel(end, -1) });
								} else if (beforeIt) {
									const e = store.ymap.get(beforeIt.id);
									if (e) store.ymap.set(beforeIt.id, { ...e, from: store.rel(at, 0) });
								} else {
									store.ymap.set(newId(), entry('insert', store.rel(at, 0), store.rel(end, -1), ''));
								}
							}
						});
					});
					store.cleanup();
				}, SUGGEST_ORIGIN);
			}
		},
		{ decorations: (v) => v.decorations }
	);

	const theme = EditorView.baseTheme({
		'.cm-sg-ins': {
			backgroundColor: 'color-mix(in oklch, var(--sg) 16%, transparent)',
			borderBottom: '2px solid var(--sg)',
			cursor: 'pointer'
		},
		'.cm-sg-del': {
			color: 'var(--sg)',
			textDecoration: 'line-through',
			textDecorationThickness: '2px',
			backgroundColor: 'color-mix(in oklch, var(--sg) 9%, transparent)',
			borderRadius: '2px',
			padding: '0 1px',
			cursor: 'pointer',
			opacity: '0.85'
		}
	});

	const clicks = EditorView.domEventHandlers({
		click: (e) => {
			const el = (e.target as HTMLElement | null)?.closest?.('[data-sg]');
			const id = el?.getAttribute('data-sg');
			if (id) opts.onSelect?.(id);
			return false;
		}
	});

	return [plugin, theme, clicks];
}
