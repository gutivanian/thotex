// Minimal types for nspell (Hunspell-compatible spell checker, MIT).
declare module 'nspell' {
	interface NSpell {
		correct(word: string): boolean;
		suggest(word: string): string[];
		add(word: string): NSpell;
	}
	function nspell(aff: string | Uint8Array, dic?: string | Uint8Array): NSpell;
	export default nspell;
}
