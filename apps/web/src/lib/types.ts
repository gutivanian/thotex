/** Shared ThoTeX domain types for the web client. */

export type BuildStatus =
	| 'QUEUED'
	| 'PREPARING'
	| 'RUNNING'
	| 'SUCCEEDED'
	| 'FAILED'
	| 'TIMED_OUT'
	| 'CANCEL_REQUESTED'
	| 'CANCELLED';

export const TERMINAL_BUILD_STATUSES: ReadonlySet<string> = new Set([
	'SUCCEEDED',
	'FAILED',
	'TIMED_OUT',
	'CANCELLED'
]);

export type ProjectRole = 'owner' | 'editor' | 'viewer';

export interface Project {
	id: string;
	name: string;
	created_at?: string;
	updated_at?: string;
	role?: ProjectRole;
	owner_email?: string;
	owner_name?: string | null;
	/** Compiled PDFs kept for this project; 0 = unlimited. */
	pdf_retention?: number;
	engine?: TexEngine;
	compile_timeout_secs?: number;
	max_active_builds?: number;
	/** Main document shared by all collaborators (null: client default). */
	root_file?: string | null;
	/** Personal: archived / in the trash / tag ids. */
	archived?: boolean;
	trashed?: boolean;
	tags?: string[];
}

export type TexEngine = 'xelatex' | 'pdflatex' | 'lualatex';

/** Owner-editable compile settings of a project. */
export interface ProjectSettings {
	pdf_retention: number;
	engine: TexEngine;
	compile_timeout_secs: number;
	max_active_builds: number;
}

export interface ProjectFile {
	path: string;
	updated_at: string;
	binary?: boolean;
	size?: number;
	mime?: string | null;
}

export interface Me {
	user_id: string;
	email: string;
	display_name: string | null;
}

export interface Member {
	user_id: string;
	email: string;
	display_name: string | null;
	role: ProjectRole;
	since: string;
}

export interface ShareLink {
	token: string | null;
	role: 'viewer' | 'editor' | null;
}

export interface FileVersion {
	id: string;
	path: string;
	op: 'edit' | 'delete';
	binary: boolean;
	size: number;
	label: string | null;
	user_email: string | null;
	user_name: string | null;
	created_at: string;
	updated_at: string;
}

export interface Comment {
	id: string;
	thread_id: string | null;
	path: string;
	quote: string;
	anchor_from: number;
	anchor_to: number;
	body: string;
	resolved: boolean;
	user_id: string | null;
	user_email: string | null;
	user_name: string | null;
	created_at: string;
	updated_at: string;
}

export interface ChatMessage {
	id: string;
	body: string;
	user_id: string | null;
	user_email: string | null;
	user_name: string | null;
	created_at: string;
}

export interface BuildRecord {
	id: string;
	project_id: string;
	status: string;
	engine: string;
	root_file: string;
	error_code: string | null;
	log: string | null;
	created_at: string;
	started_at: string | null;
	completed_at: string | null;
	artifact_available?: boolean;
	/** The previous build's outputs were reused (incremental compile). */
	cached?: boolean | null;
	/** Requested as "Recompile from scratch". */
	clean?: boolean;
	/** Compiled in draft mode (images as boxes). */
	draft?: boolean;
	/** pdf, diff, html, odt, arxiv or preview. */
	kind?: string;
}

/** A rectangle in a PDF page, in PDF points from the top-left corner. */
export interface PdfBox {
	page: number;
	x: number;
	y: number;
	w: number;
	h: number;
}

export interface ImportResult {
	project_id: string;
	name: string;
	root_file: string | null;
	files: number;
	skipped: { path: string; reason: string }[];
}

export interface GithubStatus {
	linked: boolean;
	repo?: string;
	branch?: string;
	base_commit?: string | null;
	synced_at?: string | null;
	local_changes?: { changed: string[]; deleted: string[] };
	remote?: { head: string | null; has_new_commits: boolean } | null;
}

export interface GithubRepo {
	full_name: string;
	private: boolean;
	default_branch: string;
	can_push?: boolean;
}

export interface PullResult {
	pulled: boolean;
	commit?: string;
	reason?: string;
	updated?: string[];
	deleted?: string[];
	conflicts?: { path: string; resolution: string }[];
	conflict_count?: number;
	skipped?: { path: string; reason: string }[];
}

export interface SessionHistoryEntry {
	build_id: string;
	root_file: string;
	engine: string;
	status: string;
	created_at: string;
	/** False once retention removed the PDF. */
	artifact_available?: boolean;
}
