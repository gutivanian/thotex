/**
 * Line diff (Myers O(ND)) for the history view. Returns the old and new
 * documents as a single sequence of equal / added / removed lines.
 */

export type DiffKind = 'equal' | 'add' | 'del';

export interface DiffLine {
	kind: DiffKind;
	text: string;
	/** 1-based line number in the old text (equal / del). */
	oldNo: number | null;
	/** 1-based line number in the new text (equal / add). */
	newNo: number | null;
}

/** Above this many edits the diff gives up and reports a full replacement. */
const MAX_EDITS = 4000;

export function diffLines(oldText: string, newText: string): DiffLine[] {
	const a = oldText.split('\n');
	const b = newText.split('\n');
	const n = a.length;
	const m = b.length;
	const max = Math.min(n + m, MAX_EDITS);
	const offset = max + 1;
	const v = new Int32Array(2 * max + 3);
	const trace: Int32Array[] = [];

	let found = false;
	outer: for (let d = 0; d <= max; d++) {
		trace.push(v.slice());
		for (let k = -d; k <= d; k += 2) {
			let x =
				k === -d || (k !== d && v[offset + k - 1] < v[offset + k + 1])
					? v[offset + k + 1]
					: v[offset + k - 1] + 1;
			let y = x - k;
			while (x < n && y < m && a[x] === b[y]) {
				x++;
				y++;
			}
			v[offset + k] = x;
			if (x >= n && y >= m) {
				found = true;
				break outer;
			}
		}
	}

	if (!found) {
		// Too different: show everything removed then everything added.
		return [
			...a.map((text, i) => ({ kind: 'del' as const, text, oldNo: i + 1, newNo: null })),
			...b.map((text, i) => ({ kind: 'add' as const, text, oldNo: null, newNo: i + 1 }))
		];
	}

	// Backtrack through the saved frontiers.
	const out: DiffLine[] = [];
	let x = n;
	let y = m;
	for (let d = trace.length - 1; d >= 0; d--) {
		const vd = trace[d];
		const k = x - y;
		const prevK =
			k === -d || (k !== d && vd[offset + k - 1] < vd[offset + k + 1]) ? k + 1 : k - 1;
		const prevX = vd[offset + prevK];
		const prevY = prevX - prevK;
		while (x > prevX && y > prevY) {
			out.push({ kind: 'equal', text: a[x - 1], oldNo: x, newNo: y });
			x--;
			y--;
		}
		if (d > 0) {
			if (x === prevX) out.push({ kind: 'add', text: b[y - 1], oldNo: null, newNo: y });
			else out.push({ kind: 'del', text: a[x - 1], oldNo: x, newNo: null });
		}
		x = prevX;
		y = prevY;
	}
	return out.reverse();
}

/** Count added / removed lines. */
export function diffStats(lines: DiffLine[]): { added: number; removed: number } {
	let added = 0;
	let removed = 0;
	for (const l of lines) {
		if (l.kind === 'add') added++;
		else if (l.kind === 'del') removed++;
	}
	return { added, removed };
}
