/**
 * Client-side validation for project-relative file paths.
 * Mirrors the server's confinement rules: relative paths only, no traversal.
 * Returns null when valid, otherwise a human-readable reason.
 */
export function validatePath(p: string): string | null {
	const t = p.trim();
	if (!t) return 'Path is required.';
	if (t.length > 200) return 'Path is too long (max 200 characters).';
	if (t.startsWith('/')) return 'Use a relative path (no leading "/").';
	if (t.includes('\\')) return 'Backslashes are not allowed; use "/".';
	const segments = t.split('/');
	for (const s of segments) {
		if (!s) return 'Empty path segment (check for "//" or a trailing "/").';
		if (s === '.' || s === '..') return '"." and ".." segments are not allowed.';
	}
	return null;
}
