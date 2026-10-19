/**
 * Re-locate a comment's quoted text in the current document. Comments store
 * the quote plus the offsets it had when created; edits shift text around, so
 * we pick the occurrence of the quote nearest the stored offset.
 */
export function locateQuote(doc: string, quote: string, hint: number): { from: number; to: number } | null {
	if (!quote) return null;
	let best = -1;
	let bestDist = Infinity;
	let i = doc.indexOf(quote);
	while (i !== -1) {
		const d = Math.abs(i - hint);
		if (d < bestDist) {
			best = i;
			bestDist = d;
		}
		i = doc.indexOf(quote, i + 1);
	}
	return best === -1 ? null : { from: best, to: best + quote.length };
}
