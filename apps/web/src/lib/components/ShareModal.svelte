<!-- ShareModal — invite people by email, manage roles, and link sharing. -->
<script lang="ts">
	import Modal from './Modal.svelte';
	import Icon from './Icon.svelte';
	import {
		ApiError,
		listMembers,
		inviteMember,
		changeMemberRole,
		removeMember,
		setShareLink
	} from '$lib/api';
	import type { Member, ProjectRole, ShareLink } from '$lib/types';
	import { toast } from '$lib/toast.svelte';

	interface Props {
		open: boolean;
		projectId: string;
		projectName: string;
		myRole: ProjectRole;
		myUserId: string | null;
		onClose: () => void;
		/** Called after the current user leaves the project. */
		onLeft: () => void;
	}

	let { open, projectId, projectName, myRole, myUserId, onClose, onLeft }: Props = $props();

	let members = $state<Member[]>([]);
	let link = $state<ShareLink>({ token: null, role: null });
	let loading = $state(false);
	let error = $state<string | null>(null);
	let email = $state('');
	let role = $state<'editor' | 'viewer'>('editor');
	let busy = $state(false);
	const isOwner = $derived(myRole === 'owner');
	const linkUrl = $derived(link.token ? `${location.origin}/join/${link.token}` : '');

	function msg(e: unknown): string {
		return e instanceof ApiError ? e.message : e instanceof Error ? e.message : String(e);
	}

	async function load() {
		loading = true;
		error = null;
		try {
			const r = await listMembers(projectId);
			members = r.members;
			link = r.link;
		} catch (e) {
			error = msg(e);
		} finally {
			loading = false;
		}
	}

	$effect(() => {
		if (open) void load();
	});

	async function invite() {
		const em = email.trim();
		if (!em) return;
		busy = true;
		try {
			await inviteMember(projectId, em, role);
			email = '';
			toast(`Shared with ${em}`, 'success');
			await load();
		} catch (e) {
			toast(msg(e), 'error');
		} finally {
			busy = false;
		}
	}

	async function setRole(m: Member, r: string) {
		try {
			await changeMemberRole(projectId, m.user_id, r);
			await load();
		} catch (e) {
			toast(msg(e), 'error');
		}
	}

	async function remove(m: Member) {
		const self = m.user_id === myUserId;
		if (!confirm(self ? `Leave “${projectName}”?` : `Remove ${m.email} from this project?`)) return;
		try {
			await removeMember(projectId, m.user_id);
			if (self) {
				onLeft();
				return;
			}
			await load();
		} catch (e) {
			toast(msg(e), 'error');
		}
	}

	async function changeLink(r: 'viewer' | 'editor' | null, regenerate = false) {
		try {
			link = await setShareLink(projectId, r, regenerate);
			if (regenerate) toast('New link created — the old one no longer works.', 'success');
		} catch (e) {
			toast(msg(e), 'error');
		}
	}

	async function copyLink() {
		try {
			await navigator.clipboard.writeText(linkUrl);
			toast('Link copied', 'success');
		} catch {
			toast('Copy failed — select the link and copy it manually.', 'error');
		}
	}

	function initials(m: Member): string {
		return (m.display_name || m.email).slice(0, 1).toUpperCase();
	}
</script>

<Modal {open} title={`Share “${projectName}”`} {onClose} width="560px">
	{#if isOwner}
		<form
			class="invite"
			onsubmit={(e) => {
				e.preventDefault();
				void invite();
			}}
		>
			<input class="field" type="email" bind:value={email} placeholder="Add people by email" aria-label="Email address" autocomplete="off" />
			<select class="field role" bind:value={role} aria-label="Role">
				<option value="editor">Can edit</option>
				<option value="viewer">Can view</option>
			</select>
			<button class="btn primary" type="submit" disabled={busy || !email.trim()}>Invite</button>
		</form>
		<p class="hint">They need a ThoTeX account with this email. No account yet? Send them a link instead.</p>
	{/if}

	<section>
		<h3>People with access</h3>
		{#if loading && members.length === 0}
			<p class="hint">Loading…</p>
		{:else if error}
			<p class="err">{error}</p>
		{:else}
			<ul class="members">
				{#each members as m (m.user_id)}
					<li>
						<span class="avatar" aria-hidden="true">{initials(m)}</span>
						<span class="who">
							<span class="name">{m.display_name || m.email}{#if m.user_id === myUserId}<span class="you"> (you)</span>{/if}</span>
							{#if m.display_name}<span class="mail">{m.email}</span>{/if}
						</span>
						{#if m.role === 'owner'}
							<span class="static">Owner</span>
						{:else if isOwner}
							<select class="field mini" value={m.role} onchange={(e) => void setRole(m, (e.currentTarget as HTMLSelectElement).value)} aria-label={`Role for ${m.email}`}>
								<option value="editor">Can edit</option>
								<option value="viewer">Can view</option>
							</select>
							<button class="icon-btn" title="Remove" aria-label={`Remove ${m.email}`} onclick={() => void remove(m)}><Icon name="x" size={14} /></button>
						{:else}
							<span class="static">{m.role === 'editor' ? 'Can edit' : 'Can view'}</span>
							{#if m.user_id === myUserId}
								<button class="btn ghost leave" onclick={() => void remove(m)}>Leave</button>
							{/if}
						{/if}
					</li>
				{/each}
			</ul>
		{/if}
	</section>

	<section>
		<h3>Link sharing</h3>
		{#if isOwner}
			<div class="link-row">
				<Icon name="link" />
				<select
					class="field"
					value={link.role ?? 'off'}
					aria-label="Link sharing"
					onchange={(e) => {
						const v = (e.currentTarget as HTMLSelectElement).value;
						void changeLink(v === 'off' ? null : (v as 'viewer' | 'editor'));
					}}
				>
					<option value="off">Off — only people added above</option>
					<option value="viewer">Anyone with the link can view</option>
					<option value="editor">Anyone with the link can edit</option>
				</select>
			</div>
			{#if link.token}
				<div class="link-box">
					<input class="field mono" readonly value={linkUrl} aria-label="Share link" onfocus={(e) => (e.currentTarget as HTMLInputElement).select()} />
					<button class="btn" onclick={() => void copyLink()}><Icon name="copy" size={14} /> Copy</button>
				</div>
				<button class="btn ghost small" onclick={() => void changeLink(link.role, true)}><Icon name="refresh" size={13} /> Reset link</button>
				<p class="hint">Anyone signed in to ThoTeX who opens this link joins the project.</p>
			{/if}
		{:else}
			<p class="hint">
				{link.role ? `Link sharing is on (${link.role === 'editor' ? 'can edit' : 'can view'}). Only the owner can see or change the link.` : 'Link sharing is off.'}
			</p>
		{/if}
	</section>
</Modal>

<style>
	.invite {
		display: flex;
		gap: var(--space-2);
	}
	.invite .field {
		height: 36px;
		min-width: 0;
	}
	.role {
		flex: none;
		width: 120px;
	}
	.hint {
		margin: var(--space-2) 0 0;
		font-size: 12px;
		color: var(--c-muted);
	}
	.err {
		color: var(--c-error);
		font-size: 13px;
	}
	section {
		margin-top: var(--space-5);
	}
	h3 {
		margin: 0 0 var(--space-2);
		font-size: 15px;
	}
	.members {
		list-style: none;
		margin: 0;
		padding: 0;
		border: 1px solid var(--c-border);
		border-radius: var(--radius-md);
	}
	.members li {
		display: flex;
		align-items: center;
		gap: var(--space-3);
		padding: var(--space-2) var(--space-3);
		border-top: 1px solid var(--c-border);
	}
	.members li:first-child {
		border-top: none;
	}
	.avatar {
		flex: none;
		display: grid;
		place-items: center;
		width: 30px;
		height: 30px;
		border-radius: 50%;
		background: var(--c-accent-soft);
		color: var(--c-accent-text);
		font-weight: 600;
		font-size: 13px;
	}
	.who {
		flex: 1;
		min-width: 0;
		display: flex;
		flex-direction: column;
	}
	.name {
		font-weight: 500;
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	.you {
		color: var(--c-muted);
		font-weight: 400;
	}
	.mail {
		font-size: 12px;
		color: var(--c-muted);
	}
	.static {
		font-size: 12.5px;
		color: var(--c-muted);
	}
	.mini {
		width: 110px;
		height: 30px;
		font-size: 12.5px;
	}
	.leave {
		height: 28px;
	}
	.link-row {
		display: flex;
		align-items: center;
		gap: var(--space-2);
		color: var(--c-muted);
	}
	.link-row .field {
		height: 36px;
	}
	.link-box {
		display: flex;
		gap: var(--space-2);
		margin-top: var(--space-2);
	}
	.link-box .field {
		height: 34px;
		font-size: 12px;
	}
	.small {
		height: 28px;
		margin-top: var(--space-1);
		font-size: 12px;
	}
</style>
