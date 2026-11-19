// Line-based three-way merge (diff3-style) for reconciling a live Yjs
// document with a file that was changed outside the live session (an API
// save, a history restore). No dependencies.
//
// merge3(base, ours, theirs): `ours` and `theirs` both derive from `base`.
// Non-overlapping changes from both sides are kept. Where both sides changed
// the same base lines, `theirs` wins — an explicit save or restore beats
// in-flight typing (every saved version stays in the file history).

type Hunk = { start: number; end: number; lines: string[] };

/** Edit hunks turning `a` into `b`, in `a` line coordinates (Myers O((N+M)D)). */
export function diffLines(a: string[], b: string[], maxD = 4000): Hunk[] | null {
	// Trim the common prefix / suffix: most edits are local.
	let pre = 0;
	while (pre < a.length && pre < b.length && a[pre] === b[pre]) pre++;
	let suf = 0;
	while (suf < a.length - pre && suf < b.length - pre && a[a.length - 1 - suf] === b[b.length - 1 - suf]) suf++;
	const A = a.slice(pre, a.length - suf);
	const Bs = b.slice(pre, b.length - suf);
	const n = A.length;
	const m = Bs.length;
	if (n === 0 && m === 0) return [];
	if (n === 0 || m === 0) return [{ start: pre, end: pre + n, lines: Bs }];

	const max = n + m;
	const off = max;
	let v = new Int32Array(2 * max + 2);
	const trace: Int32Array[] = [];
	let found = false;
	for (let d = 0; d <= max && d <= maxD; d++) {
		trace.push(v.slice());
		for (let k = -d; k <= d; k += 2) {
			let x = k === -d || (k !== d && v[off + k - 1] < v[off + k + 1]) ? v[off + k + 1] : v[off + k - 1] + 1;
			let y = x - k;
			while (x < n && y < m && A[x] === Bs[y]) {
				x++;
				y++;
			}
			v[off + k] = x;
			if (x >= n && y >= m) {
				found = true;
				break;
			}
		}
		if (found) break;
	}
	if (!found) return null; // too different: caller falls back

	// Backtrack into a list of matched (x, y) pairs.
	const matches: [number, number][] = [];
	let x = n;
	let y = m;
	for (let d = trace.length - 1; d >= 0 && (x > 0 || y > 0); d--) {
		const vv = trace[d];
		const k = x - y;
		const prevK = k === -d || (k !== d && vv[off + k - 1] < vv[off + k + 1]) ? k + 1 : k - 1;
		const prevX = d === 0 ? 0 : vv[off + prevK];
		const prevY = prevX - prevK;
		while (x > prevX && y > prevY) {
			x--;
			y--;
			matches.push([x, y]);
		}
		if (d > 0) {
			x = prevX;
			y = prevY;
		}
	}
	matches.reverse();

	// Gaps between matches are hunks.
	const hunks: Hunk[] = [];
	let ax = 0;
	let by = 0;
	for (const [mx, my] of [...matches, [n, m] as [number, number]]) {
		if (mx > ax || my > by) hunks.push({ start: pre + ax, end: pre + mx, lines: Bs.slice(by, my) });
		ax = mx + 1;
		by = my + 1;
	}
	return hunks;
}

const split = (s: string) => s.split('\n');

export function merge3(base: string, ours: string, theirs: string): string {
	if (ours === base) return theirs;
	if (theirs === base || theirs === ours) return ours;
	const b = split(base);
	const o = diffLines(b, split(ours));
	const t = diffLines(b, split(theirs));
	if (!o || !t) return theirs;

	const out: string[] = [];
	let pos = 0; // next base line to copy
	let i = 0;
	let j = 0;
	// Half-open line ranges conflict only when they really intersect; an
	// insertion conflicts only strictly inside a replaced range or with
	// another insertion at the same spot. Adjacent edits are independent.
	const conflict = (h1: Hunk, h2: Hunk) => {
		const e1 = h1.start === h1.end;
		const e2 = h2.start === h2.end;
		if (e1 && e2) return h1.start === h2.start;
		if (e1) return h2.start < h1.start && h1.start < h2.end;
		if (e2) return h1.start < h2.start && h2.start < h1.end;
		return h1.start < h2.end && h2.start < h1.end;
	};
	while (i < o.length || j < t.length) {
		const ho = o[i];
		const ht = t[j];
		let take: Hunk;
		if (ho && ht && ho.start === ho.end && ht.start === ht.end && ho.start === ht.start) {
			// Both inserted at the same spot: keep both (theirs first).
			take = { start: ho.start, end: ho.start, lines: [...ht.lines, ...ho.lines] };
			i++;
			j++;
		} else if (ho && ht && conflict(ho, ht)) {
			// Conflict: grow the region over every hunk it intersects, then let theirs win.
			const start = Math.min(ho.start, ht.start);
			let end = Math.max(ho.end, ht.end);
			const tl: Hunk[] = [ht];
			i++;
			j++;
			for (;;) {
				if (i < o.length && o[i].start < end) {
					end = Math.max(end, o[i].end);
					i++;
				} else if (j < t.length && t[j].start < end) {
					end = Math.max(end, t[j].end);
					tl.push(t[j]);
					j++;
				} else break;
			}
			// Theirs over [start, end): base lines outside their hunks stay.
			const lines: string[] = [];
			let p = start;
			for (const h of tl) {
				lines.push(...b.slice(p, h.start), ...h.lines);
				p = h.end;
			}
			lines.push(...b.slice(p, end));
			take = { start, end, lines };
		} else if (ho && (!ht || ho.start < ht.start || (ho.start === ht.start && ho.start === ho.end))) {
			take = ho;
			i++;
		} else {
			take = ht;
			j++;
		}
		out.push(...b.slice(pos, take.start), ...take.lines);
		pos = take.end;
	}
	out.push(...b.slice(pos));
	return out.join('\n');
}

/** Minimal single-span edit turning `from` into `to` (common prefix/suffix). */
export function spanEdit(from: string, to: string): { index: number; remove: number; insert: string } | null {
	if (from === to) return null;
	let p = 0;
	while (p < from.length && p < to.length && from[p] === to[p]) p++;
	let s = 0;
	while (s < from.length - p && s < to.length - p && from[from.length - 1 - s] === to[to.length - 1 - s]) s++;
	return { index: p, remove: from.length - p - s, insert: to.slice(p, to.length - s) };
}

/**
 * A browser that kept its document across a server restart syncs its old
 * copy into the freshly seeded one, and the text comes out twice: the seed
 * and the browser's copy (the seed may have been doubled before). Returns
 * the browser's copy when `content` is that, else null.
 */
export function undouble(seed: string, content: string): string | null {
  if (!seed || content.length < seed.length * 1.5) return null;
  const similar = (s: string) => {
    if (Math.abs(s.length - seed.length) > seed.length * 0.2) return false;
    const e = spanEdit(seed, s);
    return !e || Math.max(e.remove, e.insert.length) <= seed.length * 0.5;
  };
  // Yjs orders the two root inserts by client id: seed first or last.
  if (content.startsWith(seed)) {
    const rest = content.slice(seed.length);
    if (similar(rest)) return rest;
  }
  if (content.endsWith(seed)) {
    const rest = content.slice(0, content.length - seed.length);
    if (similar(rest)) return rest;
  }
  return null;
}
