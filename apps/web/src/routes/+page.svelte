<script lang="ts">
	import { onMount } from 'svelte';
	import { goto } from '$app/navigation';
	import { getToken } from '$lib/auth';

	onMount(() => {
		goto(getToken() ? '/projects' : '/login', { replaceState: true });
	});
</script>

<svelte:head>
	<title>ThoTeX</title>
</svelte:head>

<p>Loading ThoTeX…</p>
