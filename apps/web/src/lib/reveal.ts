/**
 * Svelte action: fade and rise an element the first time it scrolls into view,
 * then mark it `seen`. Content already on screen, and everything under
 * "reduce motion", is shown at once.
 */
export function reveal(node: HTMLElement, { delay = 0 }: { delay?: number } = {}) {
	const still = matchMedia('(prefers-reduced-motion: reduce)').matches;
	if (still || !('IntersectionObserver' in window)) {
		node.classList.add('seen');
		return;
	}
	const hidden = node.getBoundingClientRect().top > innerHeight;
	if (hidden) node.style.opacity = '0';
	const io = new IntersectionObserver(
		(entries) => {
			if (!entries.some((e) => e.isIntersecting)) return;
			io.disconnect();
			node.classList.add('seen');
			if (!hidden) return;
			node.style.opacity = '';
			node.animate(
				[
					{ opacity: 0, transform: 'translateY(16px)' },
					{ opacity: 1, transform: 'none' }
				],
				{ duration: 500, delay, easing: 'cubic-bezier(0.2, 0, 0, 1)', fill: 'backwards' }
			);
		},
		{ threshold: 0.15 }
	);
	io.observe(node);
	return { destroy: () => io.disconnect() };
}
