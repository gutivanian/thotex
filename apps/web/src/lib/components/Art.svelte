<!-- Art — decorative brand illustrations (generated, see src/lib/assets/brand). -->
<script lang="ts" module>
	import emptyProjects from '$lib/assets/brand/empty-projects.webp';
	import emptyEditor from '$lib/assets/brand/empty-editor.webp';
	import emptyPdf from '$lib/assets/brand/empty-pdf.webp';
	import emptyComments from '$lib/assets/brand/empty-comments.webp';
	import emptyChat from '$lib/assets/brand/empty-chat.webp';
	import emptyFiles from '$lib/assets/brand/empty-files.webp';
	import featureCompile from '$lib/assets/brand/feature-compile.webp';
	import featureCollab from '$lib/assets/brand/feature-collab.webp';
	import featureOutline from '$lib/assets/brand/feature-outline.webp';
	import featureCompare from '$lib/assets/brand/feature-compare.webp';
	import featureReferences from '$lib/assets/brand/feature-references.webp';
	import featureGit from '$lib/assets/brand/feature-git.webp';
	import featureAi from '$lib/assets/brand/feature-ai.webp';
	import featureExport from '$lib/assets/brand/feature-export.webp';
	import featureHost from '$lib/assets/brand/feature-host.webp';

	const ART = {
		'empty-projects': emptyProjects,
		'empty-editor': emptyEditor,
		'empty-pdf': emptyPdf,
		'empty-comments': emptyComments,
		'empty-chat': emptyChat,
		'empty-files': emptyFiles,
		'feature-compile': featureCompile,
		'feature-collab': featureCollab,
		'feature-outline': featureOutline,
		'feature-compare': featureCompare,
		'feature-references': featureReferences,
		'feature-git': featureGit,
		'feature-ai': featureAi,
		'feature-export': featureExport,
		'feature-host': featureHost
	} as const;

	export type ArtName = keyof typeof ART;
</script>

<script lang="ts">
	let { name, size = 96, class: cls = '' }: { name: ArtName; size?: number; class?: string } = $props();
</script>

<img
	class={`art ${cls}`}
	src={ART[name]}
	alt=""
	aria-hidden="true"
	width={size}
	height={size}
	loading="lazy"
	decoding="async"
	draggable="false"
/>

<style>
	.art {
		display: block;
		object-fit: contain;
		flex: none;
		user-select: none;
	}
</style>
