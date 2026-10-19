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

export interface Project {
	id: string;
	name: string;
	created_at?: string;
}

export interface ProjectFile {
	path: string;
	updated_at: string;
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
}

export interface SessionHistoryEntry {
	build_id: string;
	root_file: string;
	engine: string;
	status: string;
	created_at: string;
}
