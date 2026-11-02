<script lang="ts">
	import { onMount } from 'svelte';
	import { goto } from '$app/navigation';
	import { clearSession, getEmail } from '$lib/auth';
	import {
		ApiError,
		listProjects,
		createProject,
		saveFileContent,
		renameProject,
		deleteProject,
		removeMember,
		getMe,
		updateMe,
		downloadProjectZip,
		importProjectZip,
		githubImport,
		githubRepos,
		getGithubToken,
		listTags,
		createTag,
		updateTag,
		deleteTag,
		setProjectTag,
		archiveProject,
		trashProject,
		copyProject,
		type Tag,
		logout as apiLogout
	} from '$lib/api';
	import type { Me, Project } from '$lib/types';
	import { TEMPLATES, type ProjectTemplate } from '$lib/templates';
	import { prefs, cycleTheme } from '$lib/prefs.svelte';
	import Icon from '$lib/components/Icon.svelte';
	import Menu, { type MenuItem } from '$lib/components/Menu.svelte';
	import Modal from '$lib/components/Modal.svelte';
	import GithubToken from '$lib/components/GithubToken.svelte';
	import RepoPicker from '$lib/components/RepoPicker.svelte';
	import McpDialog from '$lib/components/McpDialog.svelte';
	import type { GithubRepo } from '$lib/types';

	let projects = $state<Project[]>([]);
	let loading = $state(true);
	/** A fresh list is on its way (the cached one may be shown meanwhile). */
	let refreshing = $state(false);
	let error = $state<string | null>(null);
	let query = $state('');
	let sortKey = $state<'name' | 'updated_at'>('updated_at');
	let view = $state<string>('all');
	let tags = $state<Tag[]>([]);
	let tagDialog = $state<{ tag: Tag | null; name: string; color: string } | null>(null);
	let copying = $state<Project | null>(null);
	let copyName = $state('');
	const TAG_COLORS = ['#1f53aa', '#1d6a00', '#912964', '#8b7b00', '#008d87', '#6b6cd0', '#c14d66', '#b26bb1'];
	let me = $state<Me | null>(null);

	// Rename / delete / profile dialogs
	let renaming = $state<Project | null>(null);
	let renameValue = $state('');
	let deleting = $state<Project | null>(null);
	let showProfile = $state(false);
	let showMcp = $state(false);
	let profileName = $state('');
	let sortDir = $state<'asc' | 'desc'>('desc');
	const email = getEmail();

	// New-project dialog
	let template = $state<ProjectTemplate | null>(null);
	let newName = $state('');
	let creating = $state(false);
	let createError = $state<string | null>(null);

	// Import from a ZIP file
	let zipOpen = $state(false);
	let zipFile = $state<File | null>(null);
	let zipName = $state('');
	let zipBusy = $state(false);
	let zipError = $state<string | null>(null);
	let zipDrag = $state(false);

	function openZip() {
		zipOpen = true;
		zipFile = null;
		zipName = '';
		zipError = null;
	}

	function pickZip(f: File | null | undefined) {
		if (!f) return;
		if (!/\.zip$/i.test(f.name)) {
			zipError = 'Choose a .zip file.';
			return;
		}
		if (f.size > 50 * 1024 * 1024) {
			zipError = 'The ZIP is larger than 50 MB.';
			return;
		}
		zipError = null;
		zipFile = f;
		if (!zipName.trim()) zipName = f.name.replace(/\.zip$/i, '');
	}

	async function doImportZip() {
		if (!zipFile) return;
		zipBusy = true;
		zipError = null;
		try {
			const r = await importProjectZip(zipFile, zipName.trim() || zipFile.name.replace(/\.zip$/i, ''));
			goto(`/projects/${encodeURIComponent(r.project_id)}`);
		} catch (e) {
			if (!sessionExpired(e)) zipError = errMsg(e);
		} finally {
			zipBusy = false;
		}
	}

	// Import from GitHub
	let ghOpen = $state(false);
	let ghToken = $state<string | null>(null);
	let ghRepos = $state<GithubRepo[]>([]);
	let ghReposLoading = $state(false);
	let ghRepo = $state('');
	let ghBranch = $state('');
	let ghName = $state('');
	let ghBusy = $state(false);
	let ghError = $state<string | null>(null);

	async function loadRepos() {
		ghRepos = [];
		if (!getGithubToken()) return;
		ghReposLoading = true;
		try {
			ghRepos = (await githubRepos()).repos;
		} catch (e) {
			if (!sessionExpired(e)) ghError = errMsg(e);
		} finally {
			ghReposLoading = false;
		}
	}

	function openGithub() {
		ghOpen = true;
		ghError = null;
		ghRepo = '';
		ghBranch = '';
		ghName = '';
		ghToken = getGithubToken();
		void loadRepos();
	}

	async function doImportGithub() {
		if (!ghRepo.trim()) return;
		ghBusy = true;
		ghError = null;
		try {
			const r = await githubImport({
				repo: ghRepo.trim(),
				branch: ghBranch.trim() || undefined,
				name: ghName.trim() || undefined
			});
			goto(`/projects/${encodeURIComponent(r.project_id)}`);
		} catch (e) {
			if (!sessionExpired(e)) ghError = errMsg(e);
		} finally {
			ghBusy = false;
		}
	}

	function sessionExpired(e: unknown): boolean {
		if (e instanceof ApiError && e.status === 401) {
			clearSession();
			goto('/login');
			return true;
		}
		return false;
	}

	function errMsg(e: unknown): string {
		return e instanceof ApiError
			? `${e.message}${e.code ? ` (${e.code})` : ''}`
			: e instanceof Error
				? e.message
				: String(e);
	}

	/** The last list, shown at once on return; per tab, so nothing outlives the session. */
	const cacheKey = `thotex_projects_${email ?? ''}`;

	async function load() {
		error = null;
		if (projects.length === 0) {
			try {
				const cached = JSON.parse(sessionStorage.getItem(cacheKey) ?? 'null');
				if (cached) {
					projects = cached.projects ?? [];
					tags = cached.tags ?? [];
				}
			} catch {
				/* storage unavailable */
			}
		}
		loading = projects.length === 0;
		refreshing = true;
		try {
			// In parallel: one round trip instead of three.
			const [p, m, t] = await Promise.all([listProjects(), getMe().catch(() => null), listTags().catch(() => [])]);
			projects = p;
			me = m;
			tags = t;
			try {
				sessionStorage.setItem(cacheKey, JSON.stringify({ projects: p, tags: t }));
			} catch {
				/* storage unavailable */
			}
		} catch (e) {
			if (!sessionExpired(e)) error = errMsg(e);
		} finally {
			loading = false;
			refreshing = false;
		}
	}

	function startNew(t: ProjectTemplate) {
		template = t;
		newName = t.id === 'example' ? 'Example project' : '';
		createError = null;
	}

	async function create() {
		const name = newName.trim();
		if (!name) {
			createError = 'Project name is required.';
			return;
		}
		if (!template) return;
		creating = true;
		createError = null;
		try {
			const p = await createProject(name);
			for (const [path, content] of Object.entries(template.files)) {
				await saveFileContent(p.id, path, content);
			}
			goto(`/projects/${encodeURIComponent(p.id)}`);
		} catch (e) {
			if (!sessionExpired(e)) createError = errMsg(e);
		} finally {
			creating = false;
		}
	}

	async function logout() {
		try {
			sessionStorage.removeItem(cacheKey);
		} catch {
			/* storage unavailable */
		}
		await apiLogout();
		clearSession();
		goto('/login');
	}

	async function doRename() {
		const p = renaming;
		const name = renameValue.trim();
		if (!p || !name) return;
		try {
			await renameProject(p.id, name);
			renaming = null;
			await load();
		} catch (e) {
			if (!sessionExpired(e)) error = errMsg(e);
		}
	}

	async function doDelete() {
		const p = deleting;
		if (!p) return;
		try {
			if (p.role === 'owner') await deleteProject(p.id);
			else if (me) await removeMember(p.id, me.user_id);
			deleting = null;
			await load();
		} catch (e) {
			if (!sessionExpired(e)) error = errMsg(e);
		}
	}

	async function saveProfile() {
		try {
			me = await updateMe(profileName.trim());
			showProfile = false;
		} catch (e) {
			if (!sessionExpired(e)) error = errMsg(e);
		}
	}

	async function run(fn: () => Promise<unknown>) {
		try {
			await fn();
			await load();
		} catch (e) {
			if (!sessionExpired(e)) error = errMsg(e);
		}
	}

	async function saveTag() {
		const d = tagDialog;
		if (!d || !d.name.trim()) return;
		await run(() => (d.tag ? updateTag(d.tag.id, { name: d.name.trim(), color: d.color }) : createTag(d.name.trim(), d.color)));
		tagDialog = null;
	}

	async function doCopy() {
		const p = copying;
		if (!p) return;
		try {
			const c = await copyProject(p.id, copyName.trim() || undefined);
			copying = null;
			goto(`/projects/${encodeURIComponent(c.id)}`);
		} catch (e) {
			if (!sessionExpired(e)) error = errMsg(e);
		}
	}

	function tagMenu(p: Project): MenuItem[] {
		const items: MenuItem[] = tags.map((t) => ({
			label: t.name,
			checked: (p.tags ?? []).includes(t.id),
			onSelect: () => void run(() => setProjectTag(t.id, p.id, !(p.tags ?? []).includes(t.id)))
		}));
		return [...items, ...(items.length ? [{ kind: 'separator' } as MenuItem] : []), { label: 'New tag…', onSelect: () => (tagDialog = { tag: null, name: '', color: TAG_COLORS[tags.length % TAG_COLORS.length] }) }];
	}

	function downloadZip(p: Project) {
		void downloadProjectZip(p.id, p.name).catch((e) => {
			if (!sessionExpired(e)) error = errMsg(e);
		});
	}

	function rowMenu(p: Project): MenuItem[] {
		const zip: MenuItem = { label: 'Download ZIP', icon: 'download', onSelect: () => downloadZip(p) };
		const copy: MenuItem = { label: 'Make a copy', icon: 'copy', onSelect: () => ((copying = p), (copyName = `${p.name} (Copy)`)) };
		const organize: MenuItem[] = p.trashed
			? [{ label: 'Restore', icon: 'refresh', onSelect: () => void run(() => trashProject(p.id, false)) }]
			: [
					{ label: 'Tags', icon: 'hash', submenu: tagMenu(p) },
					p.archived
						? { label: 'Unarchive', icon: 'archive', onSelect: () => void run(() => archiveProject(p.id, false)) }
						: { label: 'Archive', icon: 'archive', onSelect: () => void run(() => archiveProject(p.id, true)) },
					{ label: 'Move to trash', icon: 'trash', onSelect: () => void run(() => trashProject(p.id, true)) }
				];
		if (p.role === 'owner') {
			return [
				{ label: 'Rename', icon: 'edit', onSelect: () => ((renaming = p), (renameValue = p.name)) },
				copy,
				zip,
				{ kind: 'separator' },
				...organize,
				{ kind: 'separator' },
				{ label: p.trashed ? 'Delete forever' : 'Delete', icon: 'trash', onSelect: () => (deleting = p) }
			];
		}
		return [copy, zip, { kind: 'separator' }, ...organize, { kind: 'separator' }, { label: 'Leave project', icon: 'logout', onSelect: () => (deleting = p) }];
	}

	function tagItems(t: Tag): MenuItem[] {
		return [
			{ label: 'Rename / color', icon: 'edit', onSelect: () => (tagDialog = { tag: t, name: t.name, color: t.color || TAG_COLORS[0] }) },
			{ label: 'Delete tag', icon: 'trash', onSelect: () => void run(() => deleteTag(t.id)) }
		];
	}

	function owner(p: Project): string {
		if (p.role === 'owner' || !p.role) return 'You';
		return p.owner_name || p.owner_email || '—';
	}

	function toggleSort(k: typeof sortKey) {
		if (sortKey === k) sortDir = sortDir === 'asc' ? 'desc' : 'asc';
		else {
			sortKey = k;
			sortDir = k === 'name' ? 'asc' : 'desc';
		}
	}

	function created(p: Project): string {
		const iso = p.updated_at ?? p.created_at;
		if (!iso) return '—';
		const d = new Date(iso);
		if (Number.isNaN(d.getTime())) return '—';
		const days = Math.floor((Date.now() - d.getTime()) / 86400000);
		if (days < 1) return d.toLocaleTimeString(undefined, { hour: '2-digit', minute: '2-digit' });
		if (days < 2) return 'Yesterday';
		if (days < 30) return `${days} days ago`;
		return d.toLocaleDateString(undefined, { dateStyle: 'medium' });
	}

	const visible = $derived.by(() => {
		const q = query.trim().toLowerCase();
		const scoped = projects.filter((p) => {
			if (view === 'trash') return !!p.trashed;
			if (p.trashed) return false;
			if (view === 'archived') return !!p.archived;
			if (view.startsWith('tag:')) return (p.tags ?? []).includes(view.slice(4));
			if (p.archived) return false;
			return view === 'mine' ? (p.role ?? 'owner') === 'owner' : view === 'shared' ? !!p.role && p.role !== 'owner' : true;
		});
		const list = q ? scoped.filter((p) => p.name.toLowerCase().includes(q)) : [...scoped];
		list.sort((a, b) => {
			const av = sortKey === 'name' ? a.name.toLowerCase() : (a.updated_at ?? a.created_at ?? '');
			const bv = sortKey === 'name' ? b.name.toLowerCase() : (b.updated_at ?? b.created_at ?? '');
			const c = av < bv ? -1 : av > bv ? 1 : 0;
			return sortDir === 'asc' ? c : -c;
		});
		return list;
	});

	const newItems: MenuItem[] = [
		...TEMPLATES.map(
			(t): MenuItem => ({
				label: t.label,
				hint: t.description,
				icon: t.id === 'blank' ? 'file-plus' : 'sparkle',
				onSelect: () => startNew(t)
			})
		),
		{ kind: 'separator' },
		{ label: 'Import ZIP', icon: 'upload', onSelect: openZip },
		{ label: 'Import from GitHub', icon: 'git-branch', onSelect: openGithub }
	];

	const active = $derived(projects.filter((p) => !p.trashed && !p.archived));
	const sharedCount = $derived(active.filter((p) => p.role && p.role !== 'owner').length);
	const archivedCount = $derived(projects.filter((p) => p.archived && !p.trashed).length);
	/** Heading of the current list (the sidebar's selection). */
	const viewTitle = $derived.by(() => {
		if (view === 'shared') return ['Shared with ', 'you'];
		if (view === 'mine') return ['Your ', 'projects'];
		if (view === 'archived') return ['Archived ', 'projects'];
		if (view === 'trash') return ['', 'Trash'];
		const tag = view.startsWith('tag:') ? tags.find((t) => `tag:${t.id}` === view) : undefined;
		return tag ? ['Tag ', tag.name] : ['All ', 'projects'];
	});
	const trashCount = $derived(projects.filter((p) => p.trashed).length);

	const accountItems = $derived<MenuItem[]>([
		{ kind: 'heading', label: me?.display_name ? `${me.display_name} · ${email ?? ''}` : (email ?? 'Signed in') },
		{
			label: 'Edit profile',
			icon: 'edit',
			onSelect: () => {
				profileName = me?.display_name ?? '';
				showProfile = true;
			}
		},
		{ label: 'Connect AI assistant (MCP)', icon: 'sparkle', onSelect: () => (showMcp = true) },
		{ label: 'Settings', icon: 'settings', onSelect: () => goto('/settings') },
		{ label: 'Sign out', icon: 'logout', onSelect: () => void logout() }
	]);

	onMount(load);
</script>

<svelte:head>
	<title>Projects — ThoTeX</title>
</svelte:head>

<div class="shell">
	<aside class="sidebar">
		<a class="brand" href="/projects"><span class="mark" aria-hidden="true">T</span><span class="word">ThoTeX</span></a>
		<Menu items={newItems} label="New project" triggerClass="btn primary lg new-btn">
			{#snippet trigger()}<Icon name="plus" /> New project{/snippet}
		</Menu>
		<nav aria-label="Project lists">
			<button class="nav-item" class:active={view === 'all'} aria-current={view === 'all' ? 'page' : undefined} onclick={() => (view = 'all')}><Icon name="grid" /> All projects <span class="n">{active.length}</span></button>
			<button class="nav-item" class:active={view === 'mine'} aria-current={view === 'mine' ? 'page' : undefined} onclick={() => (view = 'mine')}><Icon name="file-text" /> Your projects <span class="n">{active.length - sharedCount}</span></button>
			<button class="nav-item" class:active={view === 'shared'} aria-current={view === 'shared' ? 'page' : undefined} onclick={() => (view = 'shared')}><Icon name="users" /> Shared with you <span class="n">{sharedCount}</span></button>
			<button class="nav-item" class:active={view === 'archived'} aria-current={view === 'archived' ? 'page' : undefined} onclick={() => (view = 'archived')}><Icon name="archive" /> Archived <span class="n">{archivedCount}</span></button>
			<button class="nav-item" class:active={view === 'trash'} aria-current={view === 'trash' ? 'page' : undefined} onclick={() => (view = 'trash')}><Icon name="trash" /> Trash <span class="n">{trashCount}</span></button>
			<div class="tags-head">
				<span>Tags</span>
				<button class="icon-btn" aria-label="New tag" title="New tag" onclick={() => (tagDialog = { tag: null, name: '', color: TAG_COLORS[tags.length % TAG_COLORS.length] })}><Icon name="plus" size={14} /></button>
			</div>
			{#each tags as tg (tg.id)}
				<div class="tag-row">
					<button class="nav-item tag-item" class:active={view === `tag:${tg.id}`} aria-current={view === `tag:${tg.id}` ? 'page' : undefined} onclick={() => (view = `tag:${tg.id}`)}>
						<span class="dot" style:background={tg.color || 'var(--c-muted)'} aria-hidden="true"></span>
						<span class="tname">{tg.name}</span>
						<span class="n">{projects.filter((p) => !p.trashed && (p.tags ?? []).includes(tg.id)).length}</span>
					</button>
					<Menu items={tagItems(tg)} label={`Tag ${tg.name} options`} align="end" triggerClass="icon-btn">
						{#snippet trigger()}<Icon name="more" size={13} />{/snippet}
					</Menu>
				</div>
			{/each}
		</nav>
		<span class="grow"></span>
		<div class="side-foot">
			<button class="btn ghost theme-btn" onclick={cycleTheme} title="Theme: {prefs.theme}">
				<Icon name={prefs.theme === 'dark' ? 'moon' : prefs.theme === 'light' ? 'sun' : 'monitor'} />
				<span>Theme: {prefs.theme}</span>
			</button>
			<Menu items={accountItems} label="Account" triggerClass="btn ghost account-btn">
				{#snippet trigger()}
					<span class="avatar" aria-hidden="true">{(email ?? '?').slice(0, 1).toUpperCase()}</span>
					<span class="email">{email}</span>
				{/snippet}
			</Menu>
		</div>
	</aside>

	<main>
		<header class="page-head">
			<div>
				<p class="eyebrow">Your workspace</p>
				<h1>{viewTitle[0]}<span class="ink">{viewTitle[1]}</span></h1>
			</div>
			<div class="mobile-only">
				<Menu items={newItems} label="New project" triggerClass="btn primary" align="end">
					{#snippet trigger()}<Icon name="plus" /> New{/snippet}
				</Menu>
				<button class="icon-btn" onclick={cycleTheme} aria-label={`Theme: ${prefs.theme}`} title={`Theme: ${prefs.theme}`}>
					<Icon name={prefs.theme === 'dark' ? 'moon' : prefs.theme === 'light' ? 'sun' : 'monitor'} />
				</button>
				<Menu items={accountItems} label="Account" triggerClass="icon-btn" align="end">
					{#snippet trigger()}<span class="avatar" aria-hidden="true">{(email ?? '?').slice(0, 1).toUpperCase()}</span>{/snippet}
				</Menu>
			</div>
		</header>

		<div class="search">
			<Icon name="search" />
			<input class="field" type="search" bind:value={query} placeholder="Search in all projects…" aria-label="Search projects" />
		</div>

		<!-- Phones: the sidebar's lists as a row of chips. -->
		<nav class="chips" aria-label="Project views">
			{#each [['all', 'All', active.length], ['mine', 'Yours', active.length - sharedCount], ['shared', 'Shared', sharedCount], ['archived', 'Archived', archivedCount], ['trash', 'Trash', trashCount]] as [id, label, n] (id)}
				<button class="chip" class:on={view === id} aria-current={view === id ? 'page' : undefined} onclick={() => (view = String(id))}>{label} <span class="n">{n}</span></button>
			{/each}
			{#each tags as tg (tg.id)}
				<button class="chip" class:on={view === `tag:${tg.id}`} aria-current={view === `tag:${tg.id}` ? 'page' : undefined} onclick={() => (view = `tag:${tg.id}`)}>
					<span class="dot" style:background={tg.color || 'var(--c-muted)'} aria-hidden="true"></span>{tg.name}
				</button>
			{/each}
		</nav>

		{#if loading}
			<div class="table skeleton" aria-busy="true">
				{#each [1, 2, 3, 4] as i (i)}<div class="sk-row"><span></span><span></span></div>{/each}
			</div>
		{:else if error}
			<div class="state">
				<Icon name="alert-circle" size={28} />
				<p class="err">{error}</p>
				<button class="btn" onclick={load}>Retry</button>
			</div>
		{:else if projects.length === 0}
			<div class="state hero">
				<h2>Start your first <span class="ink">document</span>.</h2>
				<p>Create a blank project, or open the example to see math, tables and cross references in action.</p>
				<div class="starters">
					{#each TEMPLATES as t (t.id)}
						<button class={`btn lg ${t.id === 'blank' ? 'primary' : ''}`} onclick={() => startNew(t)}>
							<Icon name={t.id === 'blank' ? 'file-plus' : 'sparkle'} />
							{t.label}
						</button>
					{/each}
				</div>
			</div>
		{:else}
			<div class="table" role="table" aria-label="Projects" aria-busy={refreshing}>
				<div class="tr th" role="row">
					<span class="sort" role="columnheader" aria-sort={sortKey === 'name' ? (sortDir === 'asc' ? 'ascending' : 'descending') : 'none'}>
						<button class="sort-btn" onclick={() => toggleSort('name')}>Title {#if sortKey === 'name'}<Icon name={sortDir === 'asc' ? 'sort-asc' : 'sort-desc'} size={13} />{/if}</button>
					</span>
					<span class="sort owner-col" role="columnheader">Owner</span>
					<span class="sort right" role="columnheader" aria-sort={sortKey === 'updated_at' ? (sortDir === 'asc' ? 'ascending' : 'descending') : 'none'}>
						<button class="sort-btn" onclick={() => toggleSort('updated_at')}>Last modified {#if sortKey === 'updated_at'}<Icon name={sortDir === 'asc' ? 'sort-asc' : 'sort-desc'} size={13} />{/if}</button>
					</span>
					<span></span>
				</div>
				{#each visible as p (p.id)}
					<div class="tr row" role="row">
						<span class="cell-title" role="cell">
							<a class="title" href={`/projects/${encodeURIComponent(p.id)}`}>
								<Icon name={p.role && p.role !== 'owner' ? 'users' : 'file-text'} class="ficon" />
								<span class="pmain">
									<span class="pname">{p.name}</span>
									<span class="psub">{created(p)}</span>
								</span>
								{#if p.role === 'viewer'}<span class="pill muted">view only</span>{/if}
								{#each tags.filter((t) => (p.tags ?? []).includes(t.id)) as t (t.id)}
									<span class="tag-chip" style:--tc={t.color || 'var(--c-muted)'}>{t.name}</span>
								{/each}
							</a>
						</span>
						<span class="owner owner-col" role="cell">{owner(p)}</span>
						<span class="date" role="cell">{created(p)}</span>
						<span class="actions" role="cell">
							<Menu items={rowMenu(p)} label={`Actions for ${p.name}`} align="end" triggerClass="icon-btn">
								{#snippet trigger()}<Icon name="more" size={15} />{/snippet}
							</Menu>
						</span>
					</div>
				{:else}
					<p class="none">{query ? `No projects match “${query}”.` : view === 'trash' ? 'Trash is empty.' : view === 'archived' ? 'No archived projects.' : 'No projects here.'}</p>
				{/each}
			</div>
			<p class="count">Showing {visible.length} of {projects.length} project{projects.length === 1 ? '' : 's'}</p>
		{/if}
	</main>
</div>

<Modal open={template !== null} title={template?.label ?? 'New project'} onClose={() => (template = null)} width="420px">
	<form
		onsubmit={(e) => {
			e.preventDefault();
			void create();
		}}
	>
		<label for="pname">Project name</label>
		<input id="pname" class="field" bind:value={newName} placeholder="My thesis" autocomplete="off" />
		{#if template}<p class="help">{template.description}.</p>{/if}
		{#if createError}<p class="err" role="alert">{createError}</p>{/if}
	</form>
	{#snippet footer()}
		<button class="btn" onclick={() => (template = null)}>Cancel</button>
		<button class="btn primary" disabled={creating} onclick={() => void create()}>{creating ? 'Creating…' : 'Create'}</button>
	{/snippet}
</Modal>

<Modal open={zipOpen} title="Import ZIP" onClose={() => (zipOpen = false)} width="440px">
	<form
		onsubmit={(e) => {
			e.preventDefault();
			void doImportZip();
		}}
	>
		<label
			class="drop"
			class:over={zipDrag}
			ondragover={(e) => {
				e.preventDefault();
				zipDrag = true;
			}}
			ondragleave={() => (zipDrag = false)}
			ondrop={(e) => {
				e.preventDefault();
				zipDrag = false;
				pickZip(e.dataTransfer?.files?.[0]);
			}}
		>
			<input
				type="file"
				accept=".zip,application/zip"
				class="sr-only"
				aria-label="ZIP file"
				onchange={(e) => pickZip((e.currentTarget as HTMLInputElement).files?.[0])}
			/>
			<Icon name="upload" />
			<span>{zipFile ? zipFile.name : 'Choose or drop a .zip'}</span>
		</label>
		<label for="zname">Project name</label>
		<input id="zname" class="field" bind:value={zipName} autocomplete="off" />
		{#if zipError}<p class="err" role="alert">{zipError}</p>{/if}
	</form>
	{#snippet footer()}
		<button class="btn" onclick={() => (zipOpen = false)}>Cancel</button>
		<button class="btn primary" disabled={!zipFile || zipBusy} onclick={() => void doImportZip()}>{zipBusy ? 'Importing…' : 'Import'}</button>
	{/snippet}
</Modal>

<Modal open={ghOpen} title="Import from GitHub" onClose={() => (ghOpen = false)} width="460px">
	<GithubToken
		onChange={(t) => {
			ghToken = t;
			ghError = null;
			void loadRepos();
		}}
	/>
	{#if ghToken}
		<form
			class="gh-form"
			onsubmit={(e) => {
				e.preventDefault();
				void doImportGithub();
			}}
		>
			<label for="grepo">Repository</label>
			<RepoPicker id="grepo" repos={ghRepos} bind:value={ghRepo} loading={ghReposLoading} />
			<label for="gbranch">Branch</label>
			<input id="gbranch" class="field" bind:value={ghBranch} placeholder={ghRepos.find((r) => r.full_name === ghRepo)?.default_branch ?? 'default'} autocomplete="off" />
			<label for="gname">Project name</label>
			<input id="gname" class="field" bind:value={ghName} placeholder={ghRepo.split('/')[1] ?? ''} autocomplete="off" />
		</form>
	{/if}
	{#if ghError}<p class="err" role="alert">{ghError}</p>{/if}
	{#snippet footer()}
		<button class="btn" onclick={() => (ghOpen = false)}>Cancel</button>
		<button class="btn primary" disabled={!ghToken || !ghRepo.trim() || ghBusy} onclick={() => void doImportGithub()}>{ghBusy ? 'Importing…' : 'Import'}</button>
	{/snippet}
</Modal>

<McpDialog open={showMcp} onClose={() => (showMcp = false)} onSessionError={sessionExpired} />

<Modal open={copying !== null} title="Make a copy" onClose={() => (copying = null)} width="420px">
	<form
		onsubmit={(e) => {
			e.preventDefault();
			void doCopy();
		}}
	>
		<label for="cname">New project name</label>
		<input id="cname" class="field" bind:value={copyName} autocomplete="off" maxlength="200" />
	</form>
	{#snippet footer()}
		<button class="btn" onclick={() => (copying = null)}>Cancel</button>
		<button class="btn primary" disabled={!copyName.trim()} onclick={() => void doCopy()}>Copy</button>
	{/snippet}
</Modal>

<Modal open={tagDialog !== null} title={tagDialog?.tag ? 'Edit tag' : 'New tag'} onClose={() => (tagDialog = null)} width="380px">
	{#if tagDialog}
		<form
			onsubmit={(e) => {
				e.preventDefault();
				void saveTag();
			}}
		>
			<label for="tname">Tag name</label>
			<input id="tname" class="field" bind:value={tagDialog.name} maxlength="50" autocomplete="off" />
			<div class="swatches" role="radiogroup" aria-label="Tag color">
				{#each TAG_COLORS as c (c)}
					<button type="button" role="radio" aria-checked={tagDialog.color === c} aria-label={c} class="swatch" class:on={tagDialog.color === c} style:background={c} onclick={() => tagDialog && (tagDialog.color = c)}></button>
				{/each}
			</div>
		</form>
	{/if}
	{#snippet footer()}
		<button class="btn" onclick={() => (tagDialog = null)}>Cancel</button>
		<button class="btn primary" disabled={!tagDialog?.name.trim()} onclick={() => void saveTag()}>Save</button>
	{/snippet}
</Modal>

<Modal open={renaming !== null} title="Rename project" onClose={() => (renaming = null)} width="420px">
	<form
		onsubmit={(e) => {
			e.preventDefault();
			void doRename();
		}}
	>
		<label for="rname">Project name</label>
		<input id="rname" class="field" bind:value={renameValue} autocomplete="off" />
	</form>
	{#snippet footer()}
		<button class="btn" onclick={() => (renaming = null)}>Cancel</button>
		<button class="btn primary" disabled={!renameValue.trim()} onclick={() => void doRename()}>Rename</button>
	{/snippet}
</Modal>

<Modal open={deleting !== null} title={deleting?.role === 'owner' ? 'Delete project' : 'Leave project'} onClose={() => (deleting = null)} width="420px">
	{#if deleting?.role === 'owner'}
		<p class="confirm">Delete <strong>{deleting?.name}</strong> with all its files, history, comments and chat? Collaborators lose access too. This can’t be undone.</p>
	{:else}
		<p class="confirm">Leave <strong>{deleting?.name}</strong>? You’ll need a new invite or link to get back in.</p>
	{/if}
	{#snippet footer()}
		<button class="btn" onclick={() => (deleting = null)}>Cancel</button>
		<button class="btn danger" onclick={() => void doDelete()}>{deleting?.role === 'owner' ? 'Delete' : 'Leave'}</button>
	{/snippet}
</Modal>

<Modal open={showProfile} title="Your profile" onClose={() => (showProfile = false)} width="420px">
	<form
		onsubmit={(e) => {
			e.preventDefault();
			void saveProfile();
		}}
	>
		<label for="dname">Display name</label>
		<input id="dname" class="field" bind:value={profileName} placeholder="Ada Lovelace" maxlength="80" autocomplete="name" />
		<p class="help">Shown to collaborators in chat, comments, history and live cursors.</p>
	</form>
	{#snippet footer()}
		<button class="btn" onclick={() => (showProfile = false)}>Cancel</button>
		<button class="btn primary" onclick={() => void saveProfile()}>Save</button>
	{/snippet}
</Modal>

<style>
	.tags-head {
		display: flex;
		align-items: center;
		justify-content: space-between;
		margin: 14px 4px 4px 10px;
		font-size: 11px;
		font-weight: 600;
		letter-spacing: 0.04em;
		text-transform: uppercase;
		color: var(--c-muted);
	}
	.tag-row {
		display: flex;
		align-items: center;
	}
	.tag-item {
		flex: 1;
		min-width: 0;
	}
	.tname {
		flex: 1;
		min-width: 0;
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
		text-align: left;
	}
	.dot {
		width: 9px;
		height: 9px;
		border-radius: 50%;
		flex: none;
	}
	.tag-chip {
		margin-left: 6px;
		padding: 0 7px;
		border-radius: 999px;
		font-size: 11px;
		line-height: 18px;
		color: var(--tc);
		border: 1px solid color-mix(in oklch, var(--tc) 50%, transparent);
		white-space: nowrap;
	}
	.swatches {
		display: flex;
		gap: 8px;
		margin-top: 12px;
		flex-wrap: wrap;
	}
	.swatch {
		width: 24px;
		height: 24px;
		border-radius: 50%;
		border: 2px solid transparent;
		cursor: pointer;
	}
	.swatch.on {
		border-color: var(--c-fg);
	}
	.drop {
		display: flex;
		align-items: center;
		justify-content: center;
		gap: 10px;
		min-height: 96px;
		margin-bottom: 14px;
		border: 1.5px dashed var(--c-border-strong);
		border-radius: 10px;
		color: var(--c-muted);
		cursor: pointer;
		text-align: center;
		padding: 12px;
	}
	.drop.over,
	.drop:hover,
	.drop:focus-within {
		border-color: var(--c-primary);
		color: var(--c-fg);
		background: var(--c-primary-soft);
	}
	.gh-form {
		margin-top: 14px;
		display: grid;
		gap: 6px;
	}
	.shell {
		min-height: 100vh;
		min-height: 100dvh;
		display: flex;
		background: var(--c-bg);
	}
	.sidebar {
		position: sticky;
		top: 0;
		flex: none;
		width: 248px;
		height: 100vh;
		height: 100dvh;
		display: flex;
		flex-direction: column;
		gap: var(--space-4);
		padding: var(--space-5) var(--space-4);
		background: var(--c-surface);
		border-right: 1px solid var(--c-border);
	}
	.brand {
		display: flex;
		align-items: center;
		gap: var(--space-2);
		text-decoration: none;
		color: var(--c-fg);
		padding: 0 var(--space-1);
	}
	.mark {
		display: grid;
		place-items: center;
		width: 30px;
		height: 30px;
		border-radius: 8px;
		background: var(--c-primary-solid);
		color: var(--c-primary-fg);
		font-family: var(--font-display);
		font-weight: 700;
		font-size: 18px;
		box-shadow: inset 0 -3px 0 var(--c-accent-solid);
	}
	.word {
		font-family: var(--font-display);
		font-weight: 600;
		font-size: 22px;
		letter-spacing: -0.02em;
	}
	.sidebar :global(.menu-root) {
		width: 100%;
	}
	.sidebar :global(.new-btn) {
		width: 100%;
	}
	nav {
		display: flex;
		flex-direction: column;
		gap: 2px;
	}
	.nav-item {
		display: flex;
		align-items: center;
		gap: var(--space-2);
		height: 36px;
		padding: 0 var(--space-3);
		border-radius: var(--radius-md);
		color: var(--c-muted);
		text-decoration: none;
		font-weight: 500;
	}
	.nav-item:hover {
		background: var(--c-raised);
		color: var(--c-fg);
	}
	.nav-item.active {
		background: var(--c-primary-soft);
		color: var(--c-primary-text);
	}
	.n {
		margin-left: auto;
		font-size: 12px;
	}
	.grow {
		flex: 1;
	}
	.side-foot {
		display: flex;
		flex-direction: column;
		gap: 2px;
		padding-top: var(--space-3);
		border-top: 1px solid var(--c-border);
	}
	.side-foot :global(.btn) {
		width: 100%;
		justify-content: flex-start;
	}
	.theme-btn span {
		text-transform: capitalize;
	}
	.side-foot :global(.account-btn) {
		height: 44px;
	}
	.avatar {
		flex: none;
		display: grid;
		place-items: center;
		width: 28px;
		height: 28px;
		border-radius: 50%;
		background: var(--c-accent-solid);
		color: var(--c-accent-fg);
		font-weight: 600;
	}
	.email {
		overflow: hidden;
		text-overflow: ellipsis;
		font-size: 12.5px;
	}

	main {
		flex: 1;
		min-width: 0;
		max-width: 1080px;
		padding: var(--space-12) var(--space-8) var(--space-8);
	}
	.page-head {
		display: flex;
		align-items: flex-end;
		justify-content: space-between;
		gap: var(--space-4);
		margin-bottom: var(--space-6);
	}
	.eyebrow {
		margin: 0 0 var(--space-1);
		font-size: 12px;
		font-weight: 600;
		letter-spacing: 0.08em;
		text-transform: uppercase;
		color: var(--c-muted);
	}
	h1 {
		margin: 0;
		font-size: clamp(2.2rem, 4vw, 3.2rem);
		letter-spacing: -0.03em;
	}
	.search {
		position: relative;
		margin-bottom: var(--space-4);
		max-width: 560px;
	}
	.search :global(.icon) {
		position: absolute;
		left: 12px;
		top: 50%;
		transform: translateY(-50%);
		color: var(--c-muted);
	}
	.search .field {
		height: 40px;
		padding-left: 36px;
	}
	.table {
		border: 1px solid var(--c-border);
		border-radius: var(--radius-lg);
		background: var(--c-panel);
		overflow: hidden;
	}
	.tr {
		display: grid;
		grid-template-columns: minmax(0, 1fr) 180px 140px 36px;
		align-items: center;
		gap: var(--space-4);
		min-height: 48px;
		padding: 0 var(--space-4);
		border-top: 1px solid var(--c-border);
		color: var(--c-fg);
		text-decoration: none;
	}
	.tr.th {
		min-height: 40px;
		border-top: none;
		background: var(--c-surface);
	}
	.tr.row:hover {
		background: var(--c-raised);
	}
	.tr.row:hover .title {
		color: var(--c-primary-text);
	}
	.cell-title {
		display: flex;
		align-self: stretch;
		min-width: 0;
	}
	.title {
		flex: 1;
		color: inherit;
		text-decoration: none;
		align-self: stretch;
	}
	.pname {
		overflow: hidden;
		text-overflow: ellipsis;
	}
	.pmain {
		display: flex;
		flex-direction: column;
		min-width: 0;
		overflow: hidden;
	}
	.psub {
		display: none;
		font-size: 12px;
		font-weight: 400;
		color: var(--c-muted);
	}
	.owner {
		font-size: 13px;
		color: var(--c-muted);
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	.actions {
		justify-self: end;
	}
	.nav-item {
		border: none;
		background: none;
		width: 100%;
		text-align: left;
		font: inherit;
	}
	.confirm {
		margin: 0;
	}
	.sort-btn {
		/* Fills the header cell, so a click anywhere in it sorts. */
		flex: 1;
		justify-content: inherit;
		min-height: 32px;
		display: inline-flex;
		align-items: center;
		gap: 4px;
		padding: 0;
		border: none;
		background: none;
		color: inherit;
		font: inherit;
		letter-spacing: inherit;
		text-transform: inherit;
		cursor: pointer;
	}
	.sort {
		display: inline-flex;
		align-items: center;
		gap: 4px;
		padding: 0;
		border: none;
		background: none;
		font-size: 12px;
		font-weight: 600;
		letter-spacing: 0.04em;
		text-transform: uppercase;
		color: var(--c-muted);
	}
	.sort.right,
	.date {
		justify-self: end;
	}
	.title {
		display: flex;
		align-items: center;
		gap: var(--space-2);
		min-width: 0;
		font-weight: 500;
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	.title :global(.ficon) {
		color: var(--c-secondary-text);
	}
	.date {
		font-size: 13px;
		color: var(--c-muted);
	}
	.none {
		margin: 0;
		padding: var(--space-6);
		text-align: center;
		color: var(--c-muted);
		border-top: 1px solid var(--c-border);
	}
	.count {
		margin: var(--space-3) var(--space-1) 0;
		font-size: 12px;
		color: var(--c-muted);
	}
	.skeleton .sk-row {
		display: flex;
		justify-content: space-between;
		padding: var(--space-4);
		border-top: 1px solid var(--c-border);
	}
	.skeleton .sk-row:first-child {
		border-top: none;
	}
	.sk-row span {
		height: 10px;
		width: 40%;
		border-radius: 5px;
		background: var(--c-raised);
		animation: shimmer 1.2s ease-in-out infinite alternate;
	}
	.sk-row span + span {
		width: 15%;
	}
	@keyframes shimmer {
		to {
			opacity: 0.45;
		}
	}
	.state {
		display: flex;
		flex-direction: column;
		align-items: center;
		gap: var(--space-3);
		padding: var(--space-12) var(--space-4);
		text-align: center;
		color: var(--c-muted);
		border: 1px dashed var(--c-border-strong);
		border-radius: var(--radius-xl);
	}
	.state.hero {
		align-items: flex-start;
		text-align: left;
		padding: var(--space-12) var(--space-8);
		border-style: solid;
		background: var(--c-panel);
	}
	.hero h2 {
		margin: 0;
		font-size: clamp(1.8rem, 3.5vw, 2.6rem);
		color: var(--c-fg);
		letter-spacing: -0.03em;
	}
	.hero p {
		margin: 0;
		max-width: 52ch;
		font-size: 15px;
	}
	.starters {
		display: flex;
		flex-wrap: wrap;
		gap: var(--space-2);
		margin-top: var(--space-2);
	}
	.err {
		color: var(--c-error);
	}
	label {
		display: block;
		margin-bottom: var(--space-2);
		font-size: 13px;
		font-weight: 500;
	}
	.help {
		margin: var(--space-2) 0 0;
		font-size: 12px;
		color: var(--c-muted);
	}
	.mobile-only {
		display: none;
	}
	.chips {
		display: none;
	}

	@media (max-width: 820px) {
		.sidebar {
			display: none;
		}
		.mobile-only {
			display: flex;
			align-items: center;
			gap: var(--space-1);
		}
		main {
			padding: var(--space-8) var(--space-4) var(--space-6);
		}
		.tr {
			grid-template-columns: minmax(0, 1fr) auto 44px;
		}
		/* Rows: name over date, the whole row opens the project. */
		.tr.row {
			grid-template-columns: minmax(0, 1fr) 44px;
			min-height: 60px;
		}
		.tr.row .date {
			display: none;
		}
		.psub {
			display: block;
		}
		.chips {
			display: flex;
			gap: 6px;
			overflow-x: auto;
			margin: 0 calc(-1 * var(--space-4)) var(--space-3);
			padding: 2px var(--space-4) 6px;
			scrollbar-width: none;
		}
		.chip {
			flex: none;
			display: inline-flex;
			align-items: center;
			gap: 6px;
			height: 36px;
			padding: 0 14px;
			border: 1px solid var(--c-border);
			border-radius: 999px;
			background: var(--c-panel);
			color: var(--c-secondary-text);
			font: inherit;
			font-size: 13px;
			font-weight: 500;
			cursor: pointer;
		}
		.chip.on {
			border-color: var(--c-primary);
			background: var(--c-primary-soft);
			color: var(--c-primary-text);
		}
		.chip .n {
			color: var(--c-muted);
			font-variant-numeric: tabular-nums;
		}
		.chip .dot {
			width: 8px;
			height: 8px;
			border-radius: 50%;
		}
		.owner-col {
			display: none;
		}
		.state.hero {
			padding: var(--space-8) var(--space-5);
		}
	}
</style>
