/**
 * Typed client for the ThoTeX REST API (contract: /api/v1/*).
 *
 * Response shapes are unwrapped defensively: the builds/files endpoints wrap
 * payloads in `{data: {...}}`, while auth and project-list endpoints return
 * their payloads at the top level. Both are accepted.
 */
import { getToken } from './auth';
import type {
	BuildRecord,
	ChatMessage,
	Comment,
	FileVersion,
	GithubRepo,
	GithubStatus,
	ImportResult,
	Me,
	PdfBox,
	Member,
	Project,
	ProjectFile,
	ProjectSettings,
	PullResult,
	ShareLink
} from './types';

const API_URL: string =
	import.meta.env.VITE_API_URL ?? (import.meta.env.DEV ? 'http://127.0.0.1:3001' : '');
// Empty string in a production build = relative URLs = same origin
// (the API serves the SPA itself at https://thotex.gutivanian.id/).

export class ApiError extends Error {
	status: number;
	code?: string;

	constructor(status: number, message: string, code?: string) {
		super(message);
		this.name = 'ApiError';
		this.status = status;
		this.code = code;
	}
}

function unwrap<T>(json: unknown): T {
	if (json !== null && typeof json === 'object' && 'data' in json) {
		const d = (json as Record<string, unknown>).data;
		if (d !== null && typeof d === 'object') return d as T;
	}
	return json as T;
}

interface RequestOptions {
	method?: string;
	body?: unknown;
	query?: Record<string, string>;
	headers?: Record<string, string>;
}

async function request<T>(path: string, opts: RequestOptions = {}): Promise<T> {
	let url = `${API_URL}${path}`;
	if (opts.query) {
		const qs = new URLSearchParams(opts.query).toString();
		if (qs) url += `?${qs}`;
	}
	const headers: Record<string, string> = { ...(opts.headers ?? {}) };
	const token = getToken();
	if (token) headers['Authorization'] = `Bearer ${token}`;
	let body: string | undefined;
	if (opts.body !== undefined) {
		headers['Content-Type'] = 'application/json';
		body = JSON.stringify(opts.body);
	}
	let res: Response;
	try {
		res = await fetch(url, { method: opts.method ?? 'GET', headers, body });
	} catch (e) {
		throw new ApiError(
			0,
			`Could not reach the API at ${API_URL}: ${e instanceof Error ? e.message : String(e)}`
		);
	}
	const text = await res.text();
	let json: unknown = null;
	if (text) {
		try {
			json = JSON.parse(text);
		} catch {
			/* non-JSON body */
		}
	}
	if (!res.ok) {
		const j = (json ?? {}) as Record<string, unknown>;
		const d = (j.data ?? {}) as Record<string, unknown>;
		const code = (j.code ?? d.code) as string | undefined;
		const rawMessage = (j.message ?? d.message ?? j.error ?? `HTTP ${res.status}`) as unknown;
		throw new ApiError(
			res.status,
			typeof rawMessage === 'string' ? rawMessage : `HTTP ${res.status}`,
			typeof code === 'string' ? code : undefined
		);
	}
	return unwrap<T>(json);
}

// ---- Auth ----

export interface Session {
	/** Present on login; some backends omit it on register (then we fall back to login). */
	token?: string;
	user_id: string;
}

export async function register(
	email: string,
	password: string,
	displayName: string
): Promise<Session> {
	return request<Session>('/api/v1/auth/register', {
		method: 'POST',
		body: { email, password, display_name: displayName }
	});
}

export async function login(email: string, password: string): Promise<Session> {
	return request<Session>('/api/v1/auth/login', {
		method: 'POST',
		body: { email, password }
	});
}

/** Revoke the current session on the server (best effort). */
export async function logout(): Promise<void> {
	await request<unknown>('/api/v1/auth/logout', { method: 'POST' }).catch(() => {});
}

// ---- Projects ----

export async function listProjects(): Promise<Project[]> {
	const r = await request<{ projects: Project[] } | Project[]>('/api/v1/projects');
	if (Array.isArray(r)) return r;
	return r.projects ?? [];
}

export async function createProject(name: string): Promise<Project> {
	return request<Project>('/api/v1/projects', { method: 'POST', body: { name } });
}

export async function getProject(id: string): Promise<Project> {
	return request<Project>(`/api/v1/projects/${encodeURIComponent(id)}`);
}

export async function renameProject(id: string, name: string): Promise<Project> {
	return request<Project>(`/api/v1/projects/${encodeURIComponent(id)}`, {
		method: 'PATCH',
		body: { name }
	});
}

/** Owner-only compile settings (retention 0 = keep every PDF). */
export async function updateProjectSettings(id: string, patch: Partial<ProjectSettings>): Promise<Project> {
	return request<Project>(`/api/v1/projects/${encodeURIComponent(id)}`, {
		method: 'PATCH',
		body: patch
	});
}

/** Shared main document (editors may change it); '' resets it. */
export async function setProjectRoot(id: string, root_file: string): Promise<Project> {
	return request<Project>(`/api/v1/projects/${encodeURIComponent(id)}`, {
		method: 'PATCH',
		body: { root_file }
	});
}

export async function deleteProject(id: string): Promise<void> {
	await request<unknown>(`/api/v1/projects/${encodeURIComponent(id)}`, { method: 'DELETE' });
}

// ---- Account ----

export async function getMe(): Promise<Me> {
	return request<Me>('/api/v1/auth/me');
}

export async function updateMe(display_name: string): Promise<Me> {
	return request<Me>('/api/v1/auth/me', { method: 'PATCH', body: { display_name } });
}

// ---- OAuth (MCP clients that sign in, e.g. Claude.ai connectors) ----

export async function oauthClient(client_id: string, redirect_uri: string): Promise<{ client_name: string | null; redirect_ok: boolean }> {
	return request('/api/v1/oauth/client', { query: { client_id, redirect_uri } });
}

export async function oauthApprove(body: {
	client_id: string;
	redirect_uri: string;
	code_challenge: string;
	code_challenge_method?: string;
	state?: string;
	scope?: string;
}): Promise<{ redirect: string }> {
	return request('/api/v1/oauth/approve', { method: 'POST', body });
}

export interface OauthConnection {
	client_id: string;
	client_name: string | null;
	last_authorized: string;
}

export async function oauthConnections(): Promise<OauthConnection[]> {
	return (await request<{ connections: OauthConnection[] }>('/api/v1/oauth/connections')).connections;
}

export async function oauthRevoke(client_id: string): Promise<void> {
	await request(`/api/v1/oauth/connections/${encodeURIComponent(client_id)}`, { method: 'DELETE' });
}

/** Change the password; other sessions are signed out. */
export async function changePassword(current_password: string, new_password: string): Promise<{ changed: boolean; signed_out_sessions: number }> {
	return request('/api/v1/auth/password', { method: 'POST', body: { current_password, new_password } });
}

// ---- Files ----

export async function listFiles(projectId: string): Promise<ProjectFile[]> {
	const r = await request<{ files: ProjectFile[] }>(
		`/api/v1/projects/${encodeURIComponent(projectId)}/files`
	);
	return r.files ?? [];
}

export async function getFileContent(projectId: string, path: string): Promise<string> {
	return (await getFileVersioned(projectId, path)).content;
}

/** File text plus the server timestamp used as the base for conflict-checked saves. */
export async function getFileVersioned(
	projectId: string,
	path: string
): Promise<{ content: string; updated_at: string | null }> {
	const r = await request<{ path: string; content: string; updated_at?: string }>(
		`/api/v1/projects/${encodeURIComponent(projectId)}/files/content`,
		{ query: { path } }
	);
	return { content: r.content ?? '', updated_at: r.updated_at ?? null };
}

/**
 * Create or overwrite a file. With `baseUpdatedAt`, the server refuses (409
 * STALE_WRITE) when someone else saved the file after that time.
 */
export async function saveFileContent(
	projectId: string,
	path: string,
	content: string,
	baseUpdatedAt?: string | null
): Promise<{ updated_at: string | null }> {
	const r = await request<{ updated_at?: string }>(
		`/api/v1/projects/${encodeURIComponent(projectId)}/files`,
		{
			method: 'PUT',
			body: baseUpdatedAt ? { path, content, base_updated_at: baseUpdatedAt } : { path, content }
		}
	);
	return { updated_at: r?.updated_at ?? null };
}

export async function deleteFile(projectId: string, path: string): Promise<void> {
	await request<unknown>(`/api/v1/projects/${encodeURIComponent(projectId)}/files`, {
		method: 'DELETE',
		query: { path }
	});
}

export async function renameFile(projectId: string, from: string, to: string): Promise<void> {
	await request<unknown>(`/api/v1/projects/${encodeURIComponent(projectId)}/files/rename`, {
		method: 'POST',
		body: { from, to }
	});
}

/** Upload raw bytes as a binary file (images, PDFs, fonts). */
export async function uploadBinary(projectId: string, path: string, data: Blob): Promise<void> {
	const qs = new URLSearchParams({ path }).toString();
	await rawFetch(`/api/v1/projects/${encodeURIComponent(projectId)}/files/raw?${qs}`, {
		method: 'PUT',
		body: data,
		headers: { 'Content-Type': 'application/octet-stream' }
	});
}

/** Download a file's bytes (binary or text). */
export async function fetchRawFile(projectId: string, path: string): Promise<Blob> {
	const qs = new URLSearchParams({ path }).toString();
	const res = await rawFetch(`/api/v1/projects/${encodeURIComponent(projectId)}/files/raw?${qs}`);
	return await res.blob();
}

// ---- Sharing ----

export async function listMembers(
	projectId: string
): Promise<{ members: Member[]; link: ShareLink; my_role: string }> {
	return request(`/api/v1/projects/${encodeURIComponent(projectId)}/members`);
}

export async function inviteMember(projectId: string, email: string, role: string): Promise<void> {
	await request<unknown>(`/api/v1/projects/${encodeURIComponent(projectId)}/members`, {
		method: 'POST',
		body: { email, role }
	});
}

export async function changeMemberRole(projectId: string, userId: string, role: string): Promise<void> {
	await request<unknown>(
		`/api/v1/projects/${encodeURIComponent(projectId)}/members/${encodeURIComponent(userId)}`,
		{ method: 'PATCH', body: { role } }
	);
}

export async function removeMember(projectId: string, userId: string): Promise<void> {
	await request<unknown>(
		`/api/v1/projects/${encodeURIComponent(projectId)}/members/${encodeURIComponent(userId)}`,
		{ method: 'DELETE' }
	);
}

export async function setShareLink(
	projectId: string,
	role: 'viewer' | 'editor' | null,
	regenerate = false
): Promise<ShareLink> {
	return request<ShareLink>(`/api/v1/projects/${encodeURIComponent(projectId)}/share-link`, {
		method: 'POST',
		body: { role, regenerate }
	});
}

export async function joinShareLink(
	token: string
): Promise<{ project_id: string; name: string; role: string }> {
	return request('/api/v1/share/join', { method: 'POST', body: { token } });
}

// ---- History ----

export async function listVersions(projectId: string, path?: string): Promise<FileVersion[]> {
	const r = await request<{ versions: FileVersion[] }>(
		`/api/v1/projects/${encodeURIComponent(projectId)}/history`,
		{ query: path ? { path, limit: '200' } : { limit: '200' } }
	);
	return r.versions ?? [];
}

export async function getVersion(
	projectId: string,
	versionId: string
): Promise<{ id: string; path: string; binary: boolean; content: string }> {
	return request(
		`/api/v1/projects/${encodeURIComponent(projectId)}/history/${encodeURIComponent(versionId)}`
	);
}

export async function labelVersion(
	projectId: string,
	versionId: string,
	label: string | null
): Promise<void> {
	await request<unknown>(
		`/api/v1/projects/${encodeURIComponent(projectId)}/history/${encodeURIComponent(versionId)}`,
		{ method: 'PATCH', body: { label } }
	);
}

export async function restoreVersion(projectId: string, versionId: string): Promise<{ path: string }> {
	return request(
		`/api/v1/projects/${encodeURIComponent(projectId)}/history/${encodeURIComponent(versionId)}/restore`,
		{ method: 'POST' }
	);
}

// ---- Review comments ----

export async function listComments(projectId: string, path?: string): Promise<Comment[]> {
	const r = await request<{ comments: Comment[] }>(
		`/api/v1/projects/${encodeURIComponent(projectId)}/comments`,
		{ query: path ? { path } : undefined }
	);
	return r.comments ?? [];
}

export interface NewComment {
	thread_id?: string;
	path?: string;
	quote?: string;
	anchor_from?: number;
	anchor_to?: number;
	body: string;
}

export async function createComment(projectId: string, c: NewComment): Promise<{ id: string }> {
	return request(`/api/v1/projects/${encodeURIComponent(projectId)}/comments`, {
		method: 'POST',
		body: c
	});
}

export async function updateComment(
	projectId: string,
	commentId: string,
	patch: { resolved?: boolean; body?: string }
): Promise<void> {
	await request<unknown>(
		`/api/v1/projects/${encodeURIComponent(projectId)}/comments/${encodeURIComponent(commentId)}`,
		{ method: 'PATCH', body: patch }
	);
}

export async function deleteComment(projectId: string, commentId: string): Promise<void> {
	await request<unknown>(
		`/api/v1/projects/${encodeURIComponent(projectId)}/comments/${encodeURIComponent(commentId)}`,
		{ method: 'DELETE' }
	);
}

// ---- Chat ----

export async function listChat(projectId: string, after?: string): Promise<ChatMessage[]> {
	const r = await request<{ messages: ChatMessage[] }>(
		`/api/v1/projects/${encodeURIComponent(projectId)}/chat`,
		{ query: after ? { after } : undefined }
	);
	return r.messages ?? [];
}

export async function postChat(projectId: string, body: string): Promise<void> {
	await request<unknown>(`/api/v1/projects/${encodeURIComponent(projectId)}/chat`, {
		method: 'POST',
		body: { body }
	});
}

// ---- Builds ----

export interface CreateBuildResult {
	build_id: string;
	status: string;
}

export async function createBuild(
	projectId: string,
	root_file: string,
	engine: string,
	clean = false,
	draft = false
): Promise<CreateBuildResult> {
	const body: Record<string, unknown> = { root_file, engine };
	if (clean) body.clean = true;
	if (draft) body.draft = true;
	return request<CreateBuildResult>(`/api/v1/projects/${encodeURIComponent(projectId)}/builds`, { method: 'POST', body });
}

// ---- SyncTeX ----

/** PDF rectangles typeset from a source line of a build. */
export async function synctexForward(
	buildId: string,
	file: string,
	line: number
): Promise<{ page: number; boxes: PdfBox[] }> {
	return request(`/api/v1/builds/${encodeURIComponent(buildId)}/synctex/forward`, {
		query: { file, line: String(line) }
	});
}

/** Source file and line of a point in a build's PDF (PDF points). */
export async function synctexInverse(
	buildId: string,
	page: number,
	x: number,
	y: number
): Promise<{ file: string; line: number }> {
	return request(`/api/v1/builds/${encodeURIComponent(buildId)}/synctex/inverse`, {
		query: { page: String(page), x: x.toFixed(2), y: y.toFixed(2) }
	});
}

export async function getBuild(buildId: string): Promise<BuildRecord> {
	return request<BuildRecord>(`/api/v1/builds/${encodeURIComponent(buildId)}`);
}

/**
 * Server-side build list for a project. Returns null when the endpoint is
 * not implemented (404/405) so callers can fall back to client-side history.
 */
export async function listBuilds(projectId: string): Promise<BuildRecord[] | null> {
	try {
		const r = await request<{ builds: BuildRecord[] } | BuildRecord[]>(
			`/api/v1/projects/${encodeURIComponent(projectId)}/builds`
		);
		if (Array.isArray(r)) return r;
		return r.builds ?? [];
	} catch (e) {
		if (e instanceof ApiError && (e.status === 404 || e.status === 405)) return null;
		throw e;
	}
}

export async function cancelBuild(buildId: string): Promise<void> {
	await request<unknown>(`/api/v1/builds/${encodeURIComponent(buildId)}/cancel`, {
		method: 'POST'
	});
}

/** Authorized fetch for non-JSON bodies (uploads, PDFs, raw files). */
async function rawFetch(
	path: string,
	init: { method?: string; body?: BodyInit; headers?: Record<string, string> } = {}
): Promise<Response> {
	const token = getToken();
	const headers: Record<string, string> = { ...(init.headers ?? {}) };
	if (token) headers['Authorization'] = `Bearer ${token}`;
	let res: Response;
	try {
		res = await fetch(`${API_URL}${path}`, { method: init.method ?? 'GET', headers, body: init.body });
	} catch (e) {
		throw new ApiError(
			0,
			`Could not reach the API at ${API_URL}: ${e instanceof Error ? e.message : String(e)}`
		);
	}
	if (!res.ok) {
		const text = await res.text().catch(() => '');
		let message = text.slice(0, 300) || `HTTP ${res.status}`;
		let code: string | undefined;
		try {
			const j = JSON.parse(text) as { message?: string; code?: string };
			message = j.message ?? message;
			code = j.code;
		} catch {
			/* not JSON */
		}
		throw new ApiError(res.status, message, code);
	}
	return res;
}

/** Download the build artifact as a Blob (Authorization header required). */
export async function fetchArtifactBlob(buildId: string): Promise<Blob> {
	try {
		const res = await rawFetch(`/api/v1/builds/${encodeURIComponent(buildId)}/artifact`);
		return await res.blob();
	} catch (e) {
		// A 401 here may come from the external CDN (via redirect), not from
		// our API. Don't let it trigger sessionExpired/logout — use 502 to
		// signal "artifact unavailable" instead.
		if (e instanceof ApiError && e.status === 401) {
			throw new ApiError(502, 'PDF unavailable from CDN (HTTP 401). Try downloading again.');
		}
		throw e;
	}
}

// ---- ZIP ----

/** The whole project as a ZIP; saves it in the browser. */
export async function downloadProjectZip(projectId: string, fallbackName: string): Promise<void> {
	const res = await rawFetch(`/api/v1/projects/${encodeURIComponent(projectId)}/export.zip`);
	const blob = await res.blob();
	const cd = res.headers.get('Content-Disposition') ?? '';
	const star = cd.match(/filename\*=UTF-8''([^;]+)/i);
	const plain = cd.match(/filename="([^"]+)"/i);
	const name = star ? decodeURIComponent(star[1]) : (plain?.[1] ?? `${fallbackName}.zip`);
	const url = URL.createObjectURL(blob);
	const a = document.createElement('a');
	a.href = url;
	a.download = name;
	document.body.appendChild(a);
	a.click();
	a.remove();
	setTimeout(() => URL.revokeObjectURL(url), 10_000);
}

/** A ZIP becomes a new project owned by the caller. */
export async function importProjectZip(file: Blob, name: string): Promise<ImportResult> {
	const qs = new URLSearchParams({ name }).toString();
	const res = await rawFetch(`/api/v1/projects/import?${qs}`, {
		method: 'POST',
		body: file,
		headers: { 'Content-Type': 'application/zip' }
	});
	return unwrap<ImportResult>(await res.json());
}

// ---- GitHub ----
// The access token stays in this browser; it is sent with each request and
// never stored by the server.

const GH_TOKEN_KEY = 'thotex_github_token';

export function getGithubToken(): string | null {
	try {
		return localStorage.getItem(GH_TOKEN_KEY);
	} catch {
		return null;
	}
}

const GH_LOGIN_KEY = 'thotex_github_login';
const GH_REFRESH_KEY = 'thotex_github_refresh';
const GH_EXPIRES_KEY = 'thotex_github_expires';

export function setGithubToken(token: string | null): void {
	try {
		if (token) localStorage.setItem(GH_TOKEN_KEY, token);
		else localStorage.removeItem(GH_TOKEN_KEY);
		// A pasted token or a disconnect: the sign-in details no longer apply.
		localStorage.removeItem(GH_LOGIN_KEY);
		localStorage.removeItem(GH_REFRESH_KEY);
		localStorage.removeItem(GH_EXPIRES_KEY);
	} catch {
		/* storage unavailable */
	}
}

/** GitHub account name after "Sign in with GitHub" (set by the OAuth callback page). */
export function getGithubLogin(): string | null {
	try {
		return localStorage.getItem(GH_LOGIN_KEY) || null;
	} catch {
		return null;
	}
}

export interface GithubOauthStatus {
	configured: boolean;
	/** Where users pick the repositories the GitHub App may use. */
	install_url: string | null;
	/** This user may create the server's GitHub App. */
	can_setup: boolean;
}

export async function githubOauthStatus(): Promise<GithubOauthStatus> {
	return request('/api/v1/github/oauth/status');
}

/** "Set up GitHub": the manifest form that creates the server's GitHub App. */
export async function githubAppManifest(): Promise<{ action: string; manifest: string }> {
	return request('/api/v1/github/app/manifest', { method: 'POST' });
}

export async function githubOauthUrl(): Promise<{ url: string }> {
	return request('/api/v1/github/oauth/authorize');
}

let ghRefreshing: Promise<void> | null = null;

/** A signed-in GitHub App token lasts 8 hours: renew it shortly before. */
async function freshGithubToken(): Promise<string | null> {
	let expires = 0;
	let refresh: string | null = null;
	try {
		expires = Number(localStorage.getItem(GH_EXPIRES_KEY) ?? 0);
		refresh = localStorage.getItem(GH_REFRESH_KEY);
	} catch {
		/* storage unavailable */
	}
	if (refresh && expires && Date.now() > expires - 5 * 60_000) {
		ghRefreshing ??= request<{ token: string; refresh_token: string | null; expires_at: number | null }>('/api/v1/github/oauth/refresh', {
			method: 'POST',
			body: { refresh_token: refresh }
		})
			.then((r) => {
				try {
					localStorage.setItem(GH_TOKEN_KEY, r.token);
					if (r.refresh_token) localStorage.setItem(GH_REFRESH_KEY, r.refresh_token);
					if (r.expires_at) localStorage.setItem(GH_EXPIRES_KEY, String(r.expires_at));
				} catch {
					/* storage unavailable */
				}
			})
			// Refused: stop renewing; GitHub's answer then asks to connect again.
			.catch(() => {
				try {
					localStorage.removeItem(GH_REFRESH_KEY);
					localStorage.removeItem(GH_EXPIRES_KEY);
				} catch {
					/* storage unavailable */
				}
			})
			.finally(() => (ghRefreshing = null));
		await ghRefreshing;
	}
	return getGithubToken();
}

async function ghHeaders(): Promise<Record<string, string>> {
	const t = await freshGithubToken();
	return t ? { 'X-GitHub-Token': t } : {};
}

export async function githubRepos(): Promise<{ login: string; repos: GithubRepo[] }> {
	return request('/api/v1/github/repos', { headers: await ghHeaders() });
}

export async function githubStatus(projectId: string): Promise<GithubStatus> {
	return request(`/api/v1/projects/${encodeURIComponent(projectId)}/github`, { headers: await ghHeaders() });
}

export async function githubLink(
	projectId: string,
	body: { repo: string; branch?: string; create?: boolean; private?: boolean }
): Promise<{ repo: string; branch: string; commit: string }> {
	return request(`/api/v1/projects/${encodeURIComponent(projectId)}/github`, {
		method: 'POST',
		body,
		headers: await ghHeaders()
	});
}

export async function githubUnlink(projectId: string): Promise<void> {
	await request(`/api/v1/projects/${encodeURIComponent(projectId)}/github`, { method: 'DELETE' });
}

export async function githubPush(
	projectId: string,
	message: string
): Promise<{ pushed: boolean; commit: string | null; changed?: string[]; deleted?: string[] }> {
	return request(`/api/v1/projects/${encodeURIComponent(projectId)}/github/push`, {
		method: 'POST',
		body: { message },
		headers: await ghHeaders()
	});
}

export async function githubPull(projectId: string): Promise<PullResult> {
	return request(`/api/v1/projects/${encodeURIComponent(projectId)}/github/pull`, {
		method: 'POST',
		headers: await ghHeaders()
	});
}

/** A commit in History → GitHub or History → Git. */
export interface CommitEntry {
	sha: string;
	message: string;
	author: string | null;
	date: string;
	/** GitHub: page of the commit. */
	url?: string;
	/** GitHub: the commit ThoTeX last synced with. */
	synced?: boolean;
	/** Git: a merge commit. */
	merge?: boolean;
}

export interface CommitFile {
	path: string;
	/** GitHub: added/modified/removed/renamed; Git: A/M/D/R. */
	status: string;
	additions?: number;
	deletions?: number;
}

export async function githubCommits(projectId: string): Promise<{ linked: boolean; repo?: string; branch?: string; commits: CommitEntry[] }> {
	return request(`/api/v1/projects/${encodeURIComponent(projectId)}/github/commits`, { headers: await ghHeaders() });
}

export async function githubCommitFiles(projectId: string, sha: string): Promise<{ sha: string; files: CommitFile[] }> {
	return request(`/api/v1/projects/${encodeURIComponent(projectId)}/github/commits/${encodeURIComponent(sha)}`, { headers: await ghHeaders() });
}

export async function githubBranches(projectId: string): Promise<{ current: string; branches: string[] }> {
	return request(`/api/v1/projects/${encodeURIComponent(projectId)}/github/branches`, { headers: await ghHeaders() });
}

export async function githubSwitch(projectId: string, branch: string, opts: { create?: boolean; discard?: boolean } = {}): Promise<SwitchResult> {
	return request(`/api/v1/projects/${encodeURIComponent(projectId)}/github/switch`, {
		method: 'POST',
		body: { branch, ...opts },
		headers: await ghHeaders()
	});
}

export async function githubRestore(projectId: string, sha: string): Promise<SwitchResult> {
	return request(`/api/v1/projects/${encodeURIComponent(projectId)}/github/restore`, {
		method: 'POST',
		body: { sha },
		headers: await ghHeaders()
	});
}

export async function gitCommits(projectId: string, branch?: string): Promise<{ branch: string; current?: string; commits: CommitEntry[] }> {
	return request(`/api/v1/projects/${encodeURIComponent(projectId)}/git/commits`, { query: branch ? { branch } : {} });
}

export async function gitCommitFiles(projectId: string, sha: string): Promise<{ sha: string; files: CommitFile[] }> {
	return request(`/api/v1/projects/${encodeURIComponent(projectId)}/git/commits/${encodeURIComponent(sha)}`);
}

export async function githubImport(body: {
	repo: string;
	branch?: string;
	name?: string;
}): Promise<ImportResult & { repo: string; branch: string }> {
	return request('/api/v1/projects/import/github', { method: 'POST', body, headers: await ghHeaders() });
}

// ---- Tracked changes ----

export interface StoredSuggestion {
	id: string;
	path: string;
	kind: 'insert' | 'delete';
	text: string;
	pos_from: number;
	pos_to: number;
	author_id: string | null;
	author_name: string | null;
	created_at: string;
}

/** Suggestions as last saved by the collaboration service. */
export async function listSuggestions(projectId: string): Promise<StoredSuggestion[]> {
	const r = await request<{ suggestions: StoredSuggestion[] }>(
		`/api/v1/projects/${encodeURIComponent(projectId)}/suggestions`
	);
	return r.suggestions ?? [];
}

// ---- AI help for failed compiles ----

export interface AiFix {
	file: string;
	line: number;
	find: string;
	replace: string;
	explanation: string;
	/** The text to replace was found on that line of the stored file. */
	applicable: boolean;
}

export interface AiExplanation {
	summary: string;
	fixes: AiFix[];
	model: string;
}

export async function aiStatus(): Promise<{ enabled: boolean }> {
	return request('/api/v1/ai/status');
}

export async function explainBuild(buildId: string, language: string): Promise<AiExplanation> {
	return request(`/api/v1/builds/${encodeURIComponent(buildId)}/explain`, {
		method: 'POST',
		body: { language }
	});
}

// ---- Git over HTTPS and branches ----

export interface GitToken {
	id: string;
	label: string;
	created_at: string;
	last_used_at: string | null;
}

export interface Branch {
	name: string;
	commit: string;
	date: string;
	subject: string;
	ahead: number;
	behind: number;
	/** The project is on this branch. */
	current?: boolean;
}

export async function listGitTokens(): Promise<GitToken[]> {
	return (await request<{ tokens: GitToken[] }>('/api/v1/git/tokens')).tokens;
}

export async function createGitToken(label: string): Promise<{ id: string; label: string; token: string }> {
	return request('/api/v1/git/tokens', { method: 'POST', body: { label } });
}

export async function deleteGitToken(id: string): Promise<void> {
	await request(`/api/v1/git/tokens/${encodeURIComponent(id)}`, { method: 'DELETE' });
}

export async function gitRepoInfo(projectId: string): Promise<{ path: string; available: boolean; can_push: boolean }> {
	return request(`/api/v1/projects/${encodeURIComponent(projectId)}/git`);
}

export async function listBranches(projectId: string): Promise<Branch[]> {
	return (await request<{ branches: Branch[] }>(`/api/v1/projects/${encodeURIComponent(projectId)}/branches`)).branches;
}

export async function createBranch(projectId: string, name: string): Promise<{ name: string; commit: string }> {
	return request(`/api/v1/projects/${encodeURIComponent(projectId)}/branches`, { method: 'POST', body: { name } });
}

export async function deleteBranch(projectId: string, name: string): Promise<void> {
	await request(`/api/v1/projects/${encodeURIComponent(projectId)}/branches`, { method: 'DELETE', query: { name } });
}

export async function compareBranch(projectId: string, name: string): Promise<{ changes: { status: string; path: string }[] }> {
	return request(`/api/v1/projects/${encodeURIComponent(projectId)}/branches/compare`, { query: { name } });
}

export async function mergeBranch(projectId: string, name: string): Promise<PullResult & { merged: boolean }> {
	return request(`/api/v1/projects/${encodeURIComponent(projectId)}/branches/merge`, { method: 'POST', body: { name } });
}

/** Result of switching branch or restoring a commit (files written / deleted). */
export interface SwitchResult {
	switched?: boolean;
	created?: boolean;
	branch?: string;
	from?: string;
	restored?: string;
	commit?: string | null;
	updated?: string[];
	deleted?: string[];
	skipped?: { path: string; reason: string }[];
}

export async function switchBranch(projectId: string, name: string): Promise<SwitchResult> {
	return request(`/api/v1/projects/${encodeURIComponent(projectId)}/branches/switch`, { method: 'POST', body: { name } });
}

export async function gitRestore(projectId: string, sha: string): Promise<SwitchResult> {
	return request(`/api/v1/projects/${encodeURIComponent(projectId)}/git/restore`, { method: 'POST', body: { sha } });
}

// ---- Dashboard: tags, archive, trash, copies ----

export interface Tag {
	id: string;
	name: string;
	color: string;
	projects?: number;
}

export async function listTags(): Promise<Tag[]> {
	return (await request<{ tags: Tag[] }>('/api/v1/tags')).tags;
}

export async function createTag(name: string, color = ''): Promise<Tag> {
	return request('/api/v1/tags', { method: 'POST', body: { name, color } });
}

export async function updateTag(id: string, patch: { name?: string; color?: string }): Promise<Tag> {
	return request(`/api/v1/tags/${encodeURIComponent(id)}`, { method: 'PATCH', body: patch });
}

export async function deleteTag(id: string): Promise<void> {
	await request(`/api/v1/tags/${encodeURIComponent(id)}`, { method: 'DELETE' });
}

export async function setProjectTag(tagId: string, projectId: string, on: boolean): Promise<void> {
	await request(`/api/v1/tags/${encodeURIComponent(tagId)}/projects/${encodeURIComponent(projectId)}`, { method: on ? 'PUT' : 'DELETE' });
}

export async function archiveProject(id: string, archived: boolean): Promise<void> {
	await request(`/api/v1/projects/${encodeURIComponent(id)}/archive`, { method: 'POST', body: { archived } });
}

export async function trashProject(id: string, trashed: boolean): Promise<void> {
	await request(`/api/v1/projects/${encodeURIComponent(id)}/trash`, { method: 'POST', body: { trashed } });
}

export async function copyProject(id: string, name?: string): Promise<{ id: string; name: string; files: number }> {
	return request(`/api/v1/projects/${encodeURIComponent(id)}/copy`, { method: 'POST', body: name ? { name } : {} });
}

// ---- References ----

export interface RefResult {
	id: string;
	title: string;
	authors: string[];
	year: number | null;
	venue: string;
	doi: string;
	key: string;
	bibtex: string;
}

export async function searchRefs(q: string, page = 1): Promise<{ results: RefResult[]; count: number }> {
	return request('/api/v1/refs/search', { query: { q, page: String(page) } });
}

export async function bibtexFor(id: { doi?: string; arxiv?: string; openalex?: string }): Promise<{ key: string | null; bibtex: string }> {
	const query: Record<string, string> = {};
	for (const [k, v] of Object.entries(id)) if (v) query[k] = v;
	return request('/api/v1/refs/bibtex', { query });
}

const ZOTERO_KEY = 'thotex_zotero_key';
const MENDELEY_KEY = 'thotex_mendeley_token';

function stored(k: string): string | null {
	try {
		return localStorage.getItem(k);
	} catch {
		return null;
	}
}

export function getZoteroKey(): string | null {
	return stored(ZOTERO_KEY);
}

export function setZoteroKey(v: string | null): void {
	try {
		if (v) localStorage.setItem(ZOTERO_KEY, v);
		else localStorage.removeItem(ZOTERO_KEY);
	} catch {
		/* storage unavailable */
	}
}

export function getMendeleyToken(): string | null {
	return stored(MENDELEY_KEY);
}

export function forgetMendeley(): void {
	try {
		localStorage.removeItem(MENDELEY_KEY);
	} catch {
		/* storage unavailable */
	}
}

export async function zoteroCollections(group?: string): Promise<{ library: string; collections: { key: string; name: string; items: number }[] }> {
	return request('/api/v1/refs/zotero/collections', { query: group ? { group } : {}, headers: { 'X-Zotero-Key': getZoteroKey() ?? '' } });
}

export async function zoteroItems(opts: { group?: string; collection?: string; q?: string }): Promise<{ bibtex: string; entries: number }> {
	const query: Record<string, string> = {};
	for (const [k, v] of Object.entries(opts)) if (v) query[k] = v;
	return request('/api/v1/refs/zotero/items', { query, headers: { 'X-Zotero-Key': getZoteroKey() ?? '' } });
}

export async function mendeleyStatus(): Promise<{ configured: boolean }> {
	return request('/api/v1/refs/mendeley/status');
}

export async function mendeleyAuthorizeUrl(): Promise<{ url: string }> {
	return request('/api/v1/refs/mendeley/authorize');
}

export async function mendeleyDocuments(): Promise<{ bibtex: string; entries: number }> {
	return request('/api/v1/refs/mendeley/documents', { headers: { 'X-Mendeley-Token': getMendeleyToken() ?? '' } });
}

// ---- Linked files ----

export interface LinkedFile {
	path: string;
	source_kind: 'url' | 'project_file' | 'project_output';
	source_url: string | null;
	source_project: string | null;
	source_path: string | null;
	refreshed_at: string | null;
}

export async function listLinkedFiles(projectId: string): Promise<LinkedFile[]> {
	return (await request<{ linked: LinkedFile[] }>(`/api/v1/projects/${encodeURIComponent(projectId)}/linked-files`)).linked;
}

export async function createLinkedFile(
	projectId: string,
	body: { path: string; url?: string; source_project?: string; source_path?: string; output?: boolean }
): Promise<{ path: string }> {
	return request(`/api/v1/projects/${encodeURIComponent(projectId)}/linked-files`, { method: 'POST', body });
}

export async function refreshLinkedFile(projectId: string, path: string): Promise<void> {
	await request(`/api/v1/projects/${encodeURIComponent(projectId)}/linked-files/refresh`, { method: 'POST', body: { path } });
}

// ---- AI writing assistant ----

export type AssistAction =
	| 'improve'
	| 'grammar'
	| 'shorten'
	| 'expand'
	| 'formal'
	| 'simplify'
	| 'translate_en'
	| 'translate_id'
	| 'custom'
	| 'ask';

export async function aiAssist(
	projectId: string,
	body: { action: AssistAction; text: string; instruction?: string; context?: string; language?: string }
): Promise<{ text: string; replaces_selection: boolean }> {
	return request(`/api/v1/projects/${encodeURIComponent(projectId)}/ai/assist`, { method: 'POST', body });
}

// ---- TeX tools ----

/** Which server-side TeX tools are installed. */
export interface TexTools {
	lint: boolean;
	diff: boolean;
	html: boolean;
	odt: boolean;
	arxiv: boolean;
	svg: boolean;
	preview: boolean;
}

export async function texTools(): Promise<TexTools> {
	return request<TexTools>('/api/v1/tex/tools');
}

export interface LintItem {
	line: number;
	column: number;
	length: number;
	code: number;
	severity: 'error' | 'warning' | 'info';
	message: string;
}

/** chktex on a file's text. */
export async function lintText(projectId: string, text: string): Promise<LintItem[]> {
	const r = await request<{ items: LintItem[] }>(`/api/v1/projects/${encodeURIComponent(projectId)}/lint`, {
		method: 'POST',
		body: { text }
	});
	return r.items ?? [];
}

export async function installedPackages(): Promise<{ packages: string[]; classes: string[] }> {
	return request('/api/v1/tex/packages');
}

export interface PackageInfo {
	name: string;
	installed: boolean;
	found: boolean;
	caption: string | null;
	description: string | null;
	version: string | null;
	doc_url: string;
	ctan_url: string;
}

export async function packageInfo(name: string): Promise<PackageInfo> {
	return request<PackageInfo>(`/api/v1/tex/packages/${encodeURIComponent(name)}`);
}

export interface FontFamily {
	family: string;
	source: 'texlive' | 'system';
	styles: { style: string; id: string }[];
}

export async function listFonts(): Promise<FontFamily[]> {
	return (await request<{ fonts: FontFamily[] }>('/api/v1/tex/fonts')).fonts ?? [];
}

export async function fetchFontFile(id: string): Promise<ArrayBuffer> {
	return (await rawFetch(`/api/v1/tex/fonts/${encodeURIComponent(id)}`)).arrayBuffer();
}

/** Change-marked PDF against a history version, a time or a branch. */
export async function createDiff(
	projectId: string,
	against: { version_id?: string; at?: string; branch?: string },
	root_file?: string
): Promise<CreateBuildResult> {
	return request(`/api/v1/projects/${encodeURIComponent(projectId)}/diff`, { method: 'POST', body: { ...against, root_file } });
}

export async function createExport(projectId: string, format: 'html' | 'odt' | 'arxiv', root_file?: string): Promise<CreateBuildResult> {
	return request(`/api/v1/projects/${encodeURIComponent(projectId)}/exports`, { method: 'POST', body: { format, root_file } });
}

export async function createPreview(
	projectId: string,
	preamble: string,
	body: string,
	format: 'pdf' | 'svg' = 'pdf',
	root_file?: string
): Promise<CreateBuildResult> {
	return request(`/api/v1/projects/${encodeURIComponent(projectId)}/preview`, {
		method: 'POST',
		body: { preamble, body, format, root_file }
	});
}

/** Diff, export and preview builds of a project (newest first). */
export async function listToolBuilds(projectId: string): Promise<BuildRecord[]> {
	const r = await request<{ builds: BuildRecord[] }>(`/api/v1/projects/${encodeURIComponent(projectId)}/builds`, {
		query: { kind: 'tools' }
	});
	return r.builds ?? [];
}

/** The file a tool build produced, with its download name. */
export async function fetchExport(buildId: string): Promise<{ blob: Blob; name: string }> {
	const res = await rawFetch(`/api/v1/builds/${encodeURIComponent(buildId)}/export`);
	const cd = res.headers.get('Content-Disposition') ?? '';
	const star = cd.match(/filename\*=UTF-8''([^;]+)/i);
	const plain = cd.match(/filename="([^"]+)"/i);
	return { blob: await res.blob(), name: star ? decodeURIComponent(star[1]) : (plain?.[1] ?? 'export') };
}

/** Save a blob through the browser. */
export function saveBlob(blob: Blob, name: string): void {
	const url = URL.createObjectURL(blob);
	const a = document.createElement('a');
	a.href = url;
	a.download = name;
	document.body.appendChild(a);
	a.click();
	a.remove();
	setTimeout(() => URL.revokeObjectURL(url), 10_000);
}

/** Wait for a build to finish (polling). */
export async function waitForBuild(buildId: string, signal?: AbortSignal, timeoutMs = 300_000): Promise<BuildRecord> {
	const end = Date.now() + timeoutMs;
	let delay = 400;
	for (;;) {
		if (signal?.aborted) throw new DOMException('aborted', 'AbortError');
		const b = await getBuild(buildId);
		if (['SUCCEEDED', 'FAILED', 'TIMED_OUT', 'CANCELLED'].includes(b.status)) return b;
		if (Date.now() > end) throw new ApiError(0, 'The build is taking too long');
		await new Promise((r) => setTimeout(r, delay));
		delay = Math.min(delay * 1.4, 2000);
	}
}

/** PDF rectangles of several source lines of a build (bad boxes). */
export async function synctexLines(
	buildId: string,
	lines: { file: string; line: number }[]
): Promise<{ file: string; line: number; boxes: PdfBox[] }[]> {
	const r = await request<{ lines: { file: string; line: number; boxes: PdfBox[] }[] }>(
		`/api/v1/builds/${encodeURIComponent(buildId)}/synctex/lines`,
		{ method: 'POST', body: { lines } }
	);
	return r.lines ?? [];
}

// ---- IDE bridge (Claude Code on the user's computer works with this editor) ----

export interface IdeStatus {
	connected: boolean;
	client: string | null;
	seconds_ago: number | null;
	tabs: number;
}

/** The editor's event stream (fetch, so the session token goes in a header). */
export async function ideEvents(tab: string, signal: AbortSignal): Promise<Response> {
	const headers: Record<string, string> = { Accept: 'text/event-stream' };
	const token = getToken();
	if (token) headers['Authorization'] = `Bearer ${token}`;
	return fetch(`${API_URL}/api/v1/ide/events?tab=${encodeURIComponent(tab)}`, { headers, signal, cache: 'no-store' });
}

export async function ideReport(tab: string, state: Record<string, unknown>, focused: boolean): Promise<void> {
	await request('/api/v1/ide/state', { method: 'POST', body: { tab, state, focused } });
}

export async function ideDecide(id: string, accept: boolean, feedback?: string): Promise<void> {
	await request(`/api/v1/ide/review/${encodeURIComponent(id)}`, { method: 'POST', body: { accept, feedback } });
}

export async function ideStatus(): Promise<IdeStatus> {
	return request('/api/v1/ide/status');
}

// ---- Claude panel (the user's Claude Code, connected with thotex-agent) ----

export interface AgentRunner {
	connected: boolean;
	name: string | null;
}

/** One entry of the conversation as the panel shows it. */
export interface AgentItem {
	kind: 'user' | 'text' | 'thinking' | 'tool' | 'error' | 'sep';
	text?: string;
	ctx?: string | null;
	id?: string;
	name?: string;
	input?: Record<string, unknown>;
	result?: { error: boolean; text: string };
}

export interface AgentChat {
	items: AgentItem[];
	resumable: boolean;
	running: boolean;
	runner: AgentRunner;
	models: string[];
}

/** Where thotex-agent connects to (the API and /mcp). */
export function agentServerUrl(): string {
	return API_URL || (typeof location !== 'undefined' ? location.origin : '');
}

export async function agentChat(projectId: string): Promise<AgentChat> {
	return request(`/api/v1/projects/${projectId}/agent`);
}

export async function agentSend(projectId: string, body: { text: string; model: string | null; context: Record<string, unknown> }): Promise<{ run: string }> {
	return request(`/api/v1/projects/${projectId}/agent`, { method: 'POST', body });
}

export async function agentStop(projectId: string): Promise<void> {
	await request(`/api/v1/projects/${projectId}/agent/stop`, { method: 'POST' });
}

export async function agentClear(projectId: string): Promise<void> {
	await request(`/api/v1/projects/${projectId}/agent`, { method: 'DELETE' });
}

/** The panel's event stream: the turn so far, then what Claude does. */
export async function agentEvents(projectId: string, signal: AbortSignal): Promise<Response> {
	const headers: Record<string, string> = { Accept: 'text/event-stream' };
	const token = getToken();
	if (token) headers['Authorization'] = `Bearer ${token}`;
	return fetch(`${API_URL}/api/v1/projects/${projectId}/agent/events`, { headers, signal, cache: 'no-store' });
}
