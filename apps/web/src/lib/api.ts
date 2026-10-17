/**
 * Typed client for the ThoTeX REST API (contract: /api/v1/*).
 *
 * Response shapes are unwrapped defensively: the builds/files endpoints wrap
 * payloads in `{data: {...}}`, while auth and project-list endpoints return
 * their payloads at the top level. Both are accepted.
 */
import { getToken } from './auth';
import type { BuildRecord, Project, ProjectFile } from './types';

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
}

async function request<T>(path: string, opts: RequestOptions = {}): Promise<T> {
	let url = `${API_URL}${path}`;
	if (opts.query) {
		const qs = new URLSearchParams(opts.query).toString();
		if (qs) url += `?${qs}`;
	}
	const headers: Record<string, string> = {};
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

// ---- Files ----

export async function listFiles(projectId: string): Promise<ProjectFile[]> {
	const r = await request<{ files: ProjectFile[] }>(
		`/api/v1/projects/${encodeURIComponent(projectId)}/files`
	);
	return r.files ?? [];
}

export async function getFileContent(projectId: string, path: string): Promise<string> {
	const r = await request<{ path: string; content: string }>(
		`/api/v1/projects/${encodeURIComponent(projectId)}/files/content`,
		{ query: { path } }
	);
	return r.content ?? '';
}

export async function saveFileContent(
	projectId: string,
	path: string,
	content: string
): Promise<void> {
	await request<unknown>(`/api/v1/projects/${encodeURIComponent(projectId)}/files`, {
		method: 'PUT',
		body: { path, content }
	});
}

export async function deleteFile(projectId: string, path: string): Promise<void> {
	await request<unknown>(`/api/v1/projects/${encodeURIComponent(projectId)}/files`, {
		method: 'DELETE',
		query: { path }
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
	engine: string
): Promise<CreateBuildResult> {
	return request<CreateBuildResult>(
		`/api/v1/projects/${encodeURIComponent(projectId)}/builds`,
		{ method: 'POST', body: { root_file, engine } }
	);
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

/** Download the build artifact as a Blob (Authorization header required). */
export async function fetchArtifactBlob(buildId: string): Promise<Blob> {
	const token = getToken();
	const headers: Record<string, string> = {};
	if (token) headers['Authorization'] = `Bearer ${token}`;
	const url = `${API_URL}/api/v1/builds/${encodeURIComponent(buildId)}/artifact`;
	let res: Response;
	try {
		res = await fetch(url, { headers });
	} catch (e) {
		throw new ApiError(
			0,
			`Could not reach the API at ${API_URL}: ${e instanceof Error ? e.message : String(e)}`
		);
	}
	if (!res.ok) {
		const text = await res.text().catch(() => '');
		throw new ApiError(res.status, text.slice(0, 300) || `HTTP ${res.status}`);
	}
	return await res.blob();
}
