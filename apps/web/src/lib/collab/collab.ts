// ThoTeX collaboration client (Phase 1).
//
// Wraps yjs + @hocuspocus/provider (the y-protocols-compatible client for the
// Hocuspocus server) and binds a shared Y.Text to a CodeMirror 6 EditorView
// via y-codemirror.next.
//
// NOTE: plain `y-websocket`'s WebsocketProvider never sends the auth message,
// so Hocuspocus v4's onAuthenticate would never fire. @hocuspocus/provider
// speaks the same wire protocol and sends the session token on connect.
//
// Canonical document structure (must match services/collab):
//   - document name: "<projectId>:<path>"
//   - one shared Y.Text named "content" holding the whole .tex source.
//
// Seeding: when the editor is collab-enabled it starts with an EMPTY local
// doc; the server seeds the shared Y.Text from the files table on load. Do
// NOT pre-fill the editor with local content when collab is on, or the local
// content will merge with (duplicate) the seeded server content.

import * as Y from 'yjs';
import { HocuspocusProvider } from '@hocuspocus/provider';
import { yCollab } from 'y-codemirror.next';
import { EditorView } from '@codemirror/view';
import { StateEffect, type Extension } from '@codemirror/state';

export const COLLAB_TEXT_NAME = 'content';

export function collabUrl(): string {
	// In production the API reverse-proxies /collab to the Hocuspocus server,
	// so the browser only ever talks to the same origin.
	return (
		import.meta.env.VITE_COLLAB_URL ??
		(import.meta.env.DEV
			? 'ws://127.0.0.1:1234'
			: `${location.protocol === 'https:' ? 'wss' : 'ws'}://${location.host}/collab`)
	);
}

export function docNameFor(projectId: string, path: string): string {
	return `${projectId}:${path}`;
}

export interface CollabUser {
	name: string;
	color: string;
}

export interface CollabSession {
	ydoc: Y.Doc;
	provider: HocuspocusProvider;
	ytext: Y.Text;
	destroy(): void;
}

/**
 * Connect to a collaborative document. The `token` is the ThoTeX API session
 * token (from /api/v1/auth/login); the server hashes and validates it.
 * Throws nothing synchronously — auth failures surface as the provider's
 * 'authenticationFailed' event / 'unauthorized' status; check
 * provider.isAuthenticated / listen for events in UI code.
 */
export function createCollabProvider(
	docName: string,
	token: string,
	opts?: { url?: string; user?: CollabUser }
): CollabSession {
	const ydoc = new Y.Doc();
	const provider = new HocuspocusProvider({
		url: opts?.url ?? collabUrl(),
		name: docName,
		document: ydoc,
		token
	});
	if (opts?.user) {
		provider.setAwarenessField('user', opts.user);
	}
	const ytext = ydoc.getText(COLLAB_TEXT_NAME);
	return {
		ydoc,
		provider,
		ytext,
		destroy() {
			provider.destroy();
			ydoc.destroy();
		}
	};
}

/** Bind an existing EditorView to the session's Y.Text. Idempotent-safe: call once per view. */
export function attachCollabEditor(view: EditorView, session: CollabSession): void {
	view.dispatch({
		effects: StateEffect.appendConfig.of(createCollabBinding(session))
	});
}

/** Build the CodeMirror extension that binds the session's Y.Text (for `extraExtensions`). */
export function createCollabBinding(session: CollabSession): Extension {
	return yCollab(session.ytext, session.provider.awareness);
}

/**
 * Minimal editor hook: create a provider for (projectId, path) and bind it to
 * the view. Returns a cleanup function, or undefined when collab is not
 * configured (missing projectId/token) so callers can fall back to local editing.
 */
export function enableCollabForView(
	view: EditorView,
	opts: { projectId: string; path: string; token: string; user?: CollabUser }
): (() => void) | undefined {
	if (!opts.projectId || !opts.token) return undefined;
	const session = createCollabProvider(docNameFor(opts.projectId, opts.path), opts.token, {
		user: opts.user
	});
	attachCollabEditor(view, session);
	return () => session.destroy();
}
