<script lang="ts">
	import { onDestroy, onMount, tick, untrack } from 'svelte';
	import { page } from '$app/stores';
	import { goto } from '$app/navigation';
	import type { EditorView } from '@codemirror/view';
	import type { Extension } from '@codemirror/state';
	import { openSearchPanel } from '@codemirror/search';
	import { undo, redo, selectAll } from '@codemirror/commands';
	import { clearSession, getEmail, getToken } from '$lib/auth';
	import {
		ApiError,
		listProjects,
		getProject,
		listFiles,
		getGithubToken,
		githubStatus,
		getFileContent,
		getFileVersioned,
		listMembers,
		saveFileContent,
		deleteFile,
		createBuild,
		getBuild,
		texTools,
		synctexLines,
		type TexTools,
		fetchArtifactBlob,
		cancelBuild,
		listBuilds,
		getMe,
		renameFile,
		uploadBinary,
		listComments,
		createComment,
		updateComment,
		deleteComment,
		listChat,
		postChat,
		restoreVersion,
		labelVersion,
		updateProjectSettings,
		setProjectRoot,
		synctexForward,
		synctexInverse,
		downloadProjectZip,
		listSuggestions,
		aiStatus,
		explainBuild,
		copyProject,
		type AiFix,
		logout as apiLogout
	} from '$lib/api';
	import {
		TERMINAL_BUILD_STATUSES,
		type BuildRecord,
		type ChatMessage,
		type Comment,
		type FileVersion,
		type Me,
		type Project,
		type ProjectFile,
		type ProjectRole,
		type ProjectSettings,
		type SessionHistoryEntry
	} from '$lib/types';
	import { locateQuote } from '$lib/latex/anchors';
	import { prefs, savePrefs, setTheme, isDark, type LayoutMode } from '$lib/prefs.svelte';
	import { EDITOR_THEMES } from '$lib/editorThemes';
	import { toast } from '$lib/toast.svelte';
	import { parseTexLog } from '$lib/latex/logParser';
	import { buildOutline, countWords } from '$lib/latex/outline';
	import { wrap, insertSnippet, setHeading, insertList, toggleComment, gotoLine, currentHeading, SNIPPETS } from '$lib/latex/commands';
	import { validatePath } from '$lib/paths';
	import LatexEditor from '$lib/components/LatexEditor.svelte';
	import PdfViewer, { type ZoomMode } from '$lib/components/PdfViewer.svelte';
	import FileTree from '$lib/components/FileTree.svelte';
	import FileOutline from '$lib/components/FileOutline.svelte';
	import ProjectSearch from '$lib/components/ProjectSearch.svelte';
	import BuildHistory from '$lib/components/BuildHistory.svelte';
	import LogsPanel from '$lib/components/LogsPanel.svelte';
	import EditorToolbar from '$lib/components/EditorToolbar.svelte';
	import NewFileDialog from '$lib/components/NewFileDialog.svelte';
	import SettingsModal from '$lib/components/SettingsModal.svelte';
	import ShortcutsModal from '$lib/components/ShortcutsModal.svelte';
	import GithubPanel from '$lib/components/GithubPanel.svelte';
	import EditorSkeleton from '$lib/components/EditorSkeleton.svelte';
	import VersionControl from '$lib/components/VersionControl.svelte';
	import ClaudeReview from '$lib/components/ClaudeReview.svelte';
	import ClaudeCodeDialog from '$lib/components/ClaudeCodeDialog.svelte';
	import AgentPanel from '$lib/components/AgentPanel.svelte';
	import { ide, startIde, decide as decideClaudeEdit, type IdeReview } from '$lib/ide.svelte';
	import CommandPalette, { type Command } from '$lib/components/CommandPalette.svelte';
	import CompareDialog from '$lib/components/CompareDialog.svelte';
	import ExportDialog from '$lib/components/ExportDialog.svelte';
	import FontBrowser from '$lib/components/FontBrowser.svelte';
	import LivePreview from '$lib/components/LivePreview.svelte';
	import Presentation from '$lib/components/Presentation.svelte';
	import type { BadBox } from '$lib/components/PdfViewer.svelte';
	import { snippetAt, preambleOf, type Snippet as TexSnippet } from '$lib/latex/snippet';
	import ReferencesPanel from '$lib/components/ReferencesPanel.svelte';
	import LinkedFilesDialog from '$lib/components/LinkedFilesDialog.svelte';
	import AiAssistPanel from '$lib/components/AiAssistPanel.svelte';
	import { parseLabels, parseBib, bibKeys, EMPTY_INDEX, type RefIndex } from '$lib/latex/refs';
	import Modal from '$lib/components/Modal.svelte';
	import Menu, { type MenuItem } from '$lib/components/Menu.svelte';
	import Icon, { type IconName } from '$lib/components/Icon.svelte';
	import ShareModal from '$lib/components/ShareModal.svelte';
	import HistoryPanel from '$lib/components/HistoryPanel.svelte';
	import HistoryView from '$lib/components/HistoryView.svelte';
	import ReviewPanel, { type Thread } from '$lib/components/ReviewPanel.svelte';
	import ChatPanel from '$lib/components/ChatPanel.svelte';
	import BinaryPreview from '$lib/components/BinaryPreview.svelte';
	// Phase 1 live collaboration (additive hook — see src/lib/collab/collab.ts).
	import {
		createCollabProvider,
		createCollabBinding,
		docNameFor,
		type CollabSession
	} from '$lib/collab/collab';
	import { SuggestionStore, suggestionExtension, type Suggestion } from '$lib/collab/suggestions';

	const projectId = $derived($page.params.id ?? '');
	const email = getEmail();

	// ---- project & files ----
	let projectName = $state('…');
	let files = $state<ProjectFile[]>([]);
	let filesLoading = $state(true);
	let filesError = $state<string | null>(null);
	const filePaths = $derived(files.map((f) => f.path));
	const texFiles = $derived(filePaths.filter((p) => p.endsWith('.tex')));
	const binaryPaths = $derived(new Set(files.filter((f) => f.binary).map((f) => f.path)));
	const textPaths = $derived(filePaths.filter((p) => !binaryPaths.has(p)));

	// ---- access ----
	let myRole = $state<ProjectRole>('owner');
	let me = $state<Me | null>(null);
	const canWrite = $derived(myRole !== 'viewer');
	let showShare = $state(false);

	// ---- open buffers (one per tab; unsaved edits survive tab switches) ----
	interface Buffer {
		content: string;
		saved: string;
		/** Server updated_at of `saved` — the base for conflict-checked saves. */
		version?: string | null;
	}
	/** A save refused because a collaborator changed the file meanwhile. */
	let conflict = $state<{ path: string } | null>(null);
	/** Project has other members: edit live (real-time) like Overleaf. */
	let shared = $state(false);
	let buffers = $state<Record<string, Buffer>>({});
	let openTabs = $state<string[]>([]);
	let activePath = $state<string | null>(null);
	let contentLoading = $state(false);
	/** Live editing is on but the shared document has not arrived yet. */
	let collabSyncing = $state(false);
	let collabSyncTimer: ReturnType<typeof setTimeout> | undefined;
	const active = $derived(activePath ? buffers[activePath] : undefined);
	const activeIsBinary = $derived(!!activePath && binaryPaths.has(activePath));
	const dirty = $derived(!!active && active.content !== active.saved);
	const dirtyPaths = $derived(Object.keys(buffers).filter((p) => buffers[p].content !== buffers[p].saved));
	let saving = $state(false);
	let saveTimer: ReturnType<typeof setTimeout> | undefined;

	// ---- editor view state ----
	let editorView = $state<EditorView | null>(null);
	let cursorLine = $state(1);
	let cursorCol = $state(1);
	let heading = $state<string | null>(null);
	let pendingJump: number | null = null;
	let editorKey = $state(0);
	const outline = $derived(active ? buildOutline(active.content) : []);

	// ---- live collaboration (Phase 1, opt-in per file) ----
	let collabSession: CollabSession | undefined;
	let collabExtensions = $state<Extension[]>([]);
	let collabError = $state<string | null>(null);
	let collabOn = $state(false);

	// ---- tracked changes (suggestions; live documents only) ----
	let suggestStore: SuggestionStore | undefined;
	let stopSuggestWatch: (() => void) | undefined;
	let changes = $state<Suggestion[]>([]);
	let activeChangeId = $state<string | null>(null);
	let suggesting = $state(false);
	const suggestKey = $derived(`thotex_suggest_${projectId}`);

	/** Switch between editing and suggesting; suggesting needs the live document. */
	async function toggleSuggesting() {
		if (!canWrite) return;
		suggesting = !suggesting;
		try {
			localStorage.setItem(suggestKey, suggesting ? '1' : '0');
		} catch {
			/* ignore */
		}
		if (suggesting && !collabOn && activePath && !activeIsBinary) {
			if (!(await saveFile(activePath))) return;
			enableCollab();
		}
		toast(suggesting ? 'Suggesting: your edits are tracked for review.' : 'Editing: your edits change the text directly.');
	}

	function acceptChanges(ids: string[]) {
		if (!canWrite || !suggestStore) return;
		suggestStore.accept(ids);
	}

	function rejectChanges(ids: string[]) {
		if (!canWrite || !suggestStore) return;
		suggestStore.reject(ids);
	}

	function focusChange(id: string) {
		activeChangeId = id;
		const c = changes.find((x) => x.id === id);
		if (c && editorView && c.to <= editorView.state.doc.length) {
			editorView.dispatch({ selection: { anchor: c.from, head: c.to }, scrollIntoView: true });
		}
	}

	function enableCollab() {
		if (!activePath) return;
		const token = getToken();
		if (!token) {
			collabError = 'Sign in again to use live collaboration.';
			return;
		}
		teardownCollab();
		collabError = null;
		const path = activePath;
		const session = createCollabProvider(docNameFor(projectId, path), token, {
			user: { name: me?.display_name || me?.email || email || 'Collaborator', color: userColor(me?.user_id ?? email ?? '') }
		});
		// The server drops the connection when our access changed (removed or
		// role changed): pick up the new role before the reconnect lands.
		session.provider.on('close', (e: { event?: { reason?: string } }) => {
			if (collabSession !== session || e?.event?.reason !== 'access-changed') return;
			// Rejoin with the new access (read-only or none) on a fresh document,
			// so text typed meanwhile cannot linger unsynced.
			void refreshAccess().then((ok) => {
				if (ok && collabSession === session && activePath === path) enableCollab();
			});
		});
		session.provider.on('authenticationFailed', (e: { reason?: string }) => {
			if (collabSession !== session) return;
			// Never leave the user typing into an empty, unsynced document:
			// drop back to normal editing with the stored file.
			teardownCollab();
			toast(`Live editing unavailable${e?.reason ? ` (${e.reason})` : ''} — edits are saved normally.`, 'error');
			void reloadFile(path).then(() => {
				if (activePath === path) editorKey += 1;
			});
		});
		// First sync carries the server-seeded document: adopt it as the save
		// baseline. Until then the editor shows a loading state, never an
		// empty document.
		let syncedOnce = false;
		collabSyncing = true;
		clearTimeout(collabSyncTimer);
		collabSyncTimer = setTimeout(() => {
			if (collabSession !== session || !collabSyncing) return;
			teardownCollab();
			toast('Live editing could not connect — edits are saved normally.', 'error');
			void reloadFile(path).then(() => {
				if (activePath === path) editorKey += 1;
			});
		}, 12_000);
		session.provider.on('synced', () => {
			if (!syncedOnce && buffers[path]) {
				syncedOnce = true;
				// The editor mounts after this with the shared text as its
				// document (the Yjs binding keeps them equal from then on).
				const text = session.ytext.toString();
				buffers[path].content = text;
				buffers[path].saved = text;
			}
			if (collabSession === session && collabSyncing) {
				collabSyncing = false;
				clearTimeout(collabSyncTimer);
				editorKey += 1;
			}
		});
		collabSession = session;
		const store = new SuggestionStore(session.ydoc, session.ytext);
		suggestStore = store;
		stopSuggestWatch?.();
		stopSuggestWatch = store.subscribe(() => {
			if (suggestStore === store) changes = store.list();
		});
		collabExtensions = [
			createCollabBinding(session),
			suggestionExtension(store, {
				enabled: () => suggesting && canWrite,
				author: () => ({ id: me?.user_id ?? null, name: me?.display_name || me?.email || email || 'Someone' }),
				color: (id) => userColor(id ?? ''),
				onSelect: (id) => {
					activeChangeId = id;
					openSide('review');
				}
			})
		];
		collabOn = true;
		// Until the first sync the editor is not shown; then it starts from the
		// shared Y.Text (never pre-fill it: the server seeds it from the files
		// table and a local copy would duplicate the seed).
		buffers[path] = { content: '', saved: '' };
		editorKey += 1;
	}

	/** Re-read our role after the server reported an access change. True while we still have access. */
	async function refreshAccess(): Promise<boolean> {
		try {
			const proj = await getProject(projectId);
			const role = proj.role ?? 'owner';
			if (role !== myRole) {
				myRole = role;
				toast(role === 'viewer' ? 'Your access changed to view only.' : `Your access changed to ${role}.`);
			}
			return true;
		} catch (e) {
			if (e instanceof ApiError && e.status === 404) {
				teardownCollab();
				toast('You no longer have access to this project.', 'error');
				goto('/projects');
			}
			return false;
		}
	}

	/** Stable per-user colour from the Carmine categorical scale. */
	function userColor(seed: string): string {
		const palette = ['#b26bb1', '#1f53aa', '#1d6a00', '#912964', '#8b7b00', '#008d87', '#6b6cd0', '#c14d66'];
		let h = 0;
		for (const ch of seed) h = (h * 31 + ch.charCodeAt(0)) >>> 0;
		return palette[h % palette.length];
	}

	function teardownCollab() {
		stopSuggestWatch?.();
		stopSuggestWatch = undefined;
		suggestStore = undefined;
		changes = [];
		collabSession?.destroy();
		collabSession = undefined;
		collabExtensions = [];
		collabError = null;
		collabOn = false;
		collabSyncing = false;
		clearTimeout(collabSyncTimer);
	}

	async function disableCollab() {
		teardownCollab();
		// Reload the file so the local buffer matches the stored copy again.
		if (activePath) await reloadFile(activePath);
		if (!collabOn) editorKey += 1;
	}

	// ---- layout / panels ----
	type SideTab = 'files' | 'search' | 'builds' | 'versions' | 'git' | 'review' | 'chat' | 'ai';
	let sideTab = $state<SideTab>('files');
	let sideOpen = $state(true);
	let focusMode = $state(false);
	let mobileTab = $state<'files' | 'editor' | 'preview' | 'claude'>('editor');
	/** The Claude panel was opened as a phone tab: keep it mounted. */
	let agentMounted = $state(false);
	let showLogs = $state(false);
	let menubarActive = $state<string | null>(null);
	const menubar = (id: string) => ({ active: menubarActive, id, set: (v: string | null) => (menubarActive = v) });

	// ---- dialogs ----
	let pathDialog = $state<{ mode: 'new' | 'rename' | 'duplicate'; source?: string; initial: string } | null>(null);
	let showSettings = $state(false);
	let showShortcuts = $state(false);
	let showGithub = $state(false);

	// ---- Claude Code on the user's computer (IDE bridge) ----
	let showClaude = $state(false);
	let claudeReviews = $state<IdeReview[]>([]);
	let bridge: ReturnType<typeof startIde> | null = null;

	/** What Claude Code sees of this editor: project, file, selection, errors. */
	function ideState(): Record<string, unknown> | null {
		const v = editorView;
		let selection: Record<string, unknown> = { text: '', start: { line: cursorLine, col: cursorCol }, end: { line: cursorLine, col: cursorCol } };
		if (v && activePath) {
			const sel = v.state.selection.main;
			const a = v.state.doc.lineAt(sel.from);
			const b = v.state.doc.lineAt(sel.to);
			const text = v.state.sliceDoc(sel.from, sel.to);
			selection = {
				text: text.slice(0, 50000),
				truncated: text.length > 50000,
				start: { line: a.number, col: sel.from - a.from + 1 },
				end: { line: b.number, col: sel.to - b.from + 1 }
			};
		}
		const log = parsedLog;
		return {
			project_id: projectId,
			project_name: projectName,
			root_file: rootFile,
			path: activePath,
			selection,
			open_files: openTabs,
			unsaved: dirtyPaths,
			build: logBuild
				? {
						status: logBuild.status,
						diagnostics: [...log.errors, ...log.warnings]
							.slice(0, 50)
							.map((e) => ({ severity: e.level, file: e.file, line: e.line, message: e.message.slice(0, 300) }))
					}
				: null
		};
	}

	// ---- Claude panel (right of the editor; a tab on a phone) ----
	/** Bumped on every cursor / selection move. */
	let selTick = $state(0);
	/** What goes with a message to Claude: the open file and the selection. */
	const agentContext = $derived.by(() => {
		void selTick;
		const s = ideState();
		return { path: activePath, selection: (s?.selection ?? null) as { text: string; start: { line: number; col: number }; end: { line: number; col: number } } | null };
	});

	function toggleAgent() {
		if (window.matchMedia('(max-width: 900px)').matches) {
			showMobile('claude');
			return;
		}
		prefs.agentOpen = !prefs.agentOpen;
		savePrefs();
	}

	/** Select the paragraph around the cursor (lines up to blank lines). */
	function selectParagraph() {
		const v = editorView;
		if (!v) return;
		const doc = v.state.doc;
		const blank = (n: number) => doc.line(n).text.trim() === '';
		let a = doc.lineAt(v.state.selection.main.head).number;
		if (blank(a)) return;
		let b = a;
		while (a > 1 && !blank(a - 1)) a--;
		while (b < doc.lines && !blank(b + 1)) b++;
		v.dispatch({ selection: { anchor: doc.line(a).from, head: doc.line(b).to } });
		selTick++;
		bridge?.push(true);
	}

	/** A compile Claude ran finished: show its PDF or errors. */
	async function onAgentBuild(id: string) {
		if (buildBusy) return;
		try {
			const rec = await getBuild(id);
			upsertHistory(rec);
			build = rec;
			if (rec.status === 'SUCCEEDED') await finishBuild(rec);
			else logBuild = rec;
		} catch {
			/* the next compile shows it */
		}
	}

	async function onClaudeDecide(accept: boolean, feedback: string) {
		const r = claudeReviews[0];
		if (!r) return;
		claudeReviews = claudeReviews.slice(1);
		try {
			// Unsaved edits first: the server refuses an edit whose file changed.
			if (accept) await flushEdits();
			await decideClaudeEdit(r.id, accept, feedback || undefined);
		} catch (e) {
			fail('Could not send the decision to Claude Code', e);
		}
	}

	// ---- GitHub: notice commits pushed outside ThoTeX ----
	let githubBehind = $state(false);
	let githubTabNonce = $state(0);
	let githubToastedHead: string | null = null;
	let githubCheckedAt = 0;

	async function checkGithub(force = false) {
		if (!getGithubToken() || document.hidden) return;
		if (!force && Date.now() - githubCheckedAt < 60_000) return;
		githubCheckedAt = Date.now();
		try {
			const s = await githubStatus(projectId);
			const head = s.remote?.head ?? null;
			githubBehind = !!(s.linked && s.remote?.has_new_commits);
			if (githubBehind && head !== githubToastedHead) {
				githubToastedHead = head;
				toast(`New commits on GitHub (${s.repo}).`, 'info', 15000, { label: 'View', run: openGithubTab });
			}
		} catch {
			/* offline or GitHub unavailable: next check */
		}
	}

	function openGithubTab() {
		githubTabNonce += 1;
		showGitPanel();
	}
	let showPalette = $state(false);
	let showRefs = $state(false);
	let showLinked = $state(false);
	let showWordCount = $state(false);
	let showCompare = $state(false);
	let showExport = $state(false);
	let showFonts = $state(false);
	let presenting = $state(false);
	/** Server-side TeX tools that are installed. */
	let tools = $state<TexTools | null>(null);
	let confirmDelete = $state<string | null>(null);
	let folderDialog = $state<string | null>(null);
	let projectSettings = $state<ProjectSettings | null>(null);
	const ENGINE_LABEL: Record<string, string> = { xelatex: 'XeLaTeX', pdflatex: 'pdfLaTeX', lualatex: 'LuaLaTeX' };

	function settingsOf(p: Project): ProjectSettings {
		return {
			pdf_retention: p.pdf_retention ?? 20,
			engine: p.engine ?? 'xelatex',
			compile_timeout_secs: p.compile_timeout_secs ?? 120,
			max_active_builds: p.max_active_builds ?? 2
		};
	}

	async function changeProjectSettings(patch: Partial<ProjectSettings>) {
		try {
			projectSettings = settingsOf(await updateProjectSettings(projectId, patch));
			toast('Settings saved', 'success');
		} catch (e) {
			fail('Could not save settings', e);
		}
	}
	let uploadInput = $state<HTMLInputElement | null>(null);

	// ---- builds ----
	let rootFile = $state('main.tex');
	let currentBuildId = $state<string | null>(null);
	let build = $state<BuildRecord | null>(null);
	let logBuild = $state<BuildRecord | null>(null);
	let buildBusy = $state(false);
	let pollTimer: ReturnType<typeof setInterval> | undefined;
	let pollFailures = 0;
	let pdfUrl = $state<string | null>(null);
	let pdfLabel = $state<string | null>(null);
	/** Build whose PDF is shown (SyncTeX looks positions up in it). */
	let pdfBuildId = $state<string | null>(null);
	let autoCompileTimer: ReturnType<typeof setTimeout> | undefined;
	const parsedLog = $derived(parseTexLog(logBuild?.log));

	// ---- PDF viewer bindings ----
	let pdfViewer = $state<ReturnType<typeof PdfViewer> | null>(null);
	let pdfPage = $state(1);
	let pdfPages = $state(0);
	let pdfZoom = $state<ZoomMode>('fit-width');
	let pdfScale = $state(1);
	let pageInput = $state('1');
	$effect(() => {
		pageInput = String(pdfPage);
	});

	// ---- build history (client-side session history + server list when available) ----
	let history = $state<SessionHistoryEntry[]>([]);
	let historyPdfBusy = $state(false);
	const historyKey = $derived(`thotex_history_${projectId}`);
	const rootKey = $derived(`thotex_root_${projectId}`);

	function loadHistory() {
		try {
			const raw = localStorage.getItem(historyKey);
			history = raw ? (JSON.parse(raw) as SessionHistoryEntry[]) : [];
		} catch {
			history = [];
		}
	}

	function persistHistory() {
		try {
			localStorage.setItem(historyKey, JSON.stringify(history.slice(0, 50)));
		} catch {
			/* ignore */
		}
	}

	function upsertHistory(rec: BuildRecord) {
		const entry: SessionHistoryEntry = {
			build_id: rec.id,
			root_file: rec.root_file,
			engine: rec.engine,
			status: rec.status,
			created_at: rec.created_at,
			artifact_available: rec.artifact_available
		};
		const rest = history.filter((h) => h.build_id !== rec.id);
		history = [entry, ...rest].slice(0, 50);
		persistHistory();
	}

	// ---- helpers ----

	function sessionExpired(e: unknown): boolean {
		if (e instanceof ApiError && e.status === 401) {
			stopPolling();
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

	function fail(prefix: string, e: unknown) {
		if (!sessionExpired(e)) toast(`${prefix}: ${errMsg(e)}`, 'error');
	}

	function stopPolling() {
		if (pollTimer !== undefined) {
			clearInterval(pollTimer);
			pollTimer = undefined;
		}
	}

	/** Change the main document for everyone (editors), or just here (viewers). */
	function setRoot(p: string) {
		const changed = rootFile !== p;
		rootFile = p;
		try {
			localStorage.setItem(rootKey, p);
		} catch {
			/* ignore */
		}
		if (changed && canWrite) {
			void setProjectRoot(projectId, p).catch((e) => fail('Could not save the main document', e));
		}
	}

	function onBeforeUnload(e: BeforeUnloadEvent) {
		if (dirtyPaths.length > 0) e.preventDefault();
	}

	onDestroy(() => {
		stopPolling();
		teardownCollab();
		clearTimeout(saveTimer);
		clearTimeout(autoCompileTimer);
		if (pdfUrl) URL.revokeObjectURL(pdfUrl);
	});

	// ---- init ----

	async function init() {
		filesLoading = true;
		filesError = null;
		try {
			const [projResult, filesResult, meResult, buildsResult, membersResult, pending] = await Promise.all([
				getProject(projectId).then((p) => ({ ok: true as const, p })).catch((e) => ({ ok: false as const, e })),
				listFiles(projectId),
				getMe().catch(() => null),
				listBuilds(projectId).catch(() => null),
				listMembers(projectId).then((m) => m.members.length > 1).catch(() => false),
				// Pending suggestions show (and are reviewed) in the live document.
				listSuggestions(projectId).catch(() => [])
			]);
			if (projResult.ok) {
				projectName = projResult.p.name;
				myRole = projResult.p.role ?? 'owner';
				projectSettings = settingsOf(projResult.p);
			} else {
				if (sessionExpired(projResult.e)) return;
				const all = await listProjects();
				projectName = all.find((p) => p.id === projectId)?.name ?? 'Project';
			}
			files = filesResult;
			me = meResult;
			void aiStatus().then((r) => (aiEnabled = r.enabled)).catch(() => (aiEnabled = false));
			void texTools().then((t) => (tools = t)).catch(() => (tools = null));
			void loadComments();
			void pollChat();
			loadHistory();
			const serverBuilds = buildsResult;
			if (serverBuilds) {
				for (const b of [...serverBuilds].reverse()) upsertHistory(b);
			}
			let stored: string | null = null;
			try {
				stored = localStorage.getItem(rootKey);
			} catch {
				/* ignore */
			}
			const sharedRoot = projResult.ok ? projResult.p.root_file : null;
			if (sharedRoot && texFiles.includes(sharedRoot)) rootFile = sharedRoot;
			else if (stored && texFiles.includes(stored)) rootFile = stored;
			else if (texFiles.includes('main.tex')) rootFile = 'main.tex';
			else if (texFiles.length > 0) rootFile = texFiles[0];
			shared = membersResult;
			try {
				suggesting = canWrite && localStorage.getItem(suggestKey) === '1';
			} catch {
				suggesting = false;
			}
			// Show the most recent successful PDF straight away, like reopening Overleaf.
			const lastOk = history.find((h) => h.status === 'SUCCEEDED' && h.artifact_available !== false);
			if (lastOk) void loadArtifact(lastOk.build_id, lastOk.root_file.replace(/\.tex$/i, '.pdf'), true);
			const toOpen = texFiles.includes(rootFile) ? rootFile : (texFiles[0] ?? files[0]?.path);
			if (toOpen) await openFile(toOpen);
			// After the open, so the root file is read from its buffer, not fetched twice.
			void rebuildRefIndex();
			// Shared projects edit in real time, like Overleaf.
			if ((shared || suggesting || pending.length > 0) && activePath && !binaryPaths.has(activePath)) enableCollab();
		} catch (e) {
			if (!sessionExpired(e)) filesError = errMsg(e);
		} finally {
			filesLoading = false;
		}
	}

	// ---- file operations ----

	async function openFile(path: string, line?: number) {
		mobileTab = 'editor';
		if (!openTabs.includes(path)) openTabs = [...openTabs, path];
		if (line) pendingJump = line;
		if (activePath === path) {
			if (line && editorView) {
				gotoLine(editorView, line);
				pendingJump = null;
			}
			return;
		}
		const wasLive = collabOn;
		if (wasLive) teardownCollab();
		activePath = path;
		versionSel = null;
		if (binaryPaths.has(path)) {
			// Images / PDFs open in a preview, not the text editor.
			editorKey += 1;
			return;
		}
		if (!buffers[path]) {
			contentLoading = true;
			try {
				const f = await getFileVersioned(projectId, path);
				buffers[path] = { content: f.content, saved: f.content, version: f.updated_at };
			} catch (e) {
				fail(`Could not open ${path}`, e);
				openTabs = openTabs.filter((t) => t !== path);
				activePath = openTabs[openTabs.length - 1] ?? null;
			} finally {
				contentLoading = false;
			}
		}
		if (wasLive && activePath === path) {
			// Stay live: reconnect the shared document for the newly opened file.
			if (!(await saveFile(path))) return;
			enableCollab();
			return;
		}
		editorKey += 1;
	}

	async function reloadFile(path: string) {
		try {
			const f = await getFileVersioned(projectId, path);
			// Live editing was (re)enabled while this request was in flight:
			// the shared document owns the text now.
			if (collabOn && activePath === path) return;
			buffers[path] = { content: f.content, saved: f.content, version: f.updated_at };
		} catch (e) {
			if (e instanceof ApiError && e.status === 404) {
				// Renamed or deleted by a collaborator: refresh the tree, drop the tab.
				toast(`${path} was renamed or deleted by a collaborator.`, 'error');
				files = await listFiles(projectId).catch(() => files);
				delete buffers[path];
				openTabs = openTabs.filter((t) => t !== path);
				if (activePath === path) {
					activePath = null;
					const next = openTabs[0] ?? texFiles[0];
					if (next) await openFile(next);
				}
				return;
			}
			fail(`Could not reload ${path}`, e);
		}
	}

	function closeTab(path: string) {
		const b = buffers[path];
		if (b && b.content !== b.saved && !confirm(`Discard unsaved changes to ${path}?`)) return;
		const idx = openTabs.indexOf(path);
		openTabs = openTabs.filter((t) => t !== path);
		delete buffers[path];
		if (activePath === path) {
			if (collabOn) teardownCollab();
			activePath = openTabs[Math.min(idx, openTabs.length - 1)] ?? null;
			editorKey += 1;
		}
	}

	function onEditorChange(doc: string) {
		if (!activePath || !buffers[activePath]) return;
		buffers[activePath].content = doc;
		// Live: the collaboration server persists every change itself.
		if (collabOn) buffers[activePath].saved = doc;
		scheduleSave();
		if (/\.(tex|bib)$/i.test(activePath)) scheduleRefIndex();
	}

	function scheduleSave() {
		// Autosave like Overleaf. In a live session the collab server persists
		// edits, so saving stays manual there (Ctrl+S).
		if (collabOn || !canWrite) return;
		clearTimeout(saveTimer);
		saveTimer = setTimeout(() => void saveAll(), 1200);
	}

	/** In-flight save per path: saves of one file run one after another. */
	const saveQueue = new Map<string, Promise<boolean>>();

	/**
	 * Save one file. Saves are serialized per path: an autosave still in
	 * flight when Ctrl+S / compile saves again would otherwise send the same
	 * base_updated_at twice and get a false STALE_WRITE on slow connections.
	 */
	function saveFile(path: string, force = false): Promise<boolean> {
		const prev = saveQueue.get(path) ?? Promise.resolve(true);
		const next = prev.then(() => saveFileNow(path, force));
		saveQueue.set(path, next);
		void next.finally(() => {
			if (saveQueue.get(path) === next) saveQueue.delete(path);
		});
		return next;
	}

	async function saveFileNow(path: string, force: boolean): Promise<boolean> {
		const b = buffers[path];
		if (!b || (b.content === b.saved && !force)) return true;
		if (conflict?.path === path && !force) return false;
		const snapshot = b.content;
		try {
			const r = await saveFileContent(projectId, path, snapshot, force ? null : b.version);
			if (buffers[path]) {
				buffers[path].saved = snapshot;
				buffers[path].version = r.updated_at;
			}
			return true;
		} catch (e) {
			if (e instanceof ApiError && e.code === 'STALE_WRITE') {
				conflict = { path };
				return false;
			}
			fail(`Save failed for ${path}`, e);
			return false;
		}
	}

	/** Resolve a save conflict: take the collaborator's version, or keep ours. */
	async function resolveConflict(keepMine: boolean) {
		const c = conflict;
		if (!c) return;
		conflict = null;
		if (keepMine) {
			if (await saveFile(c.path, true)) toast(`Saved your version of ${c.path}`, 'success');
		} else {
			await reloadFile(c.path);
			if (activePath === c.path) editorKey += 1;
			toast(`Loaded the latest ${c.path}`, 'success');
		}
	}

	async function saveAll(): Promise<boolean> {
		clearTimeout(saveTimer);
		const targets = dirtyPaths;
		if (targets.length === 0 || !canWrite) return true;
		saving = true;
		try {
			const results = await Promise.all(targets.map((p) => saveFile(p)));
			if (sideOpen && sideTab === 'versions') historyRefresh += 1;
			if (prefs.autoCompile && results.every(Boolean)) {
				clearTimeout(autoCompileTimer);
				autoCompileTimer = setTimeout(() => void compile(), 1500);
			}
			return results.every(Boolean);
		} finally {
			saving = false;
		}
	}

	async function doSave() {
		const ok = await saveAll();
		if (ok) files = await listFiles(projectId).catch(() => files);
	}

	async function contentOf(path: string): Promise<string> {
		if (binaryPaths.has(path)) return '';
		return buffers[path]?.content ?? getFileContent(projectId, path);
	}

	async function onPathDialog(target: string) {
		const d = pathDialog;
		pathDialog = null;
		if (!d) return;
		try {
			if (d.mode === 'new') {
				await saveFileContent(projectId, target, '');
				files = await listFiles(projectId);
				await openFile(target);
				toast(`Created ${target}`, 'success');
			} else if (d.mode === 'duplicate' && d.source) {
				if (binaryPaths.has(d.source)) {
					const { fetchRawFile } = await import('$lib/api');
					await uploadBinary(projectId, target, await fetchRawFile(projectId, d.source));
				} else {
					await saveFileContent(projectId, target, await contentOf(d.source));
				}
				files = await listFiles(projectId);
				toast(`Duplicated to ${target}`, 'success');
			} else if (d.mode === 'rename' && d.source && d.source !== target) {
				const src = d.source;
				// Save first so the server copy (and its history) moves intact.
				if (buffers[src] && buffers[src].content !== buffers[src].saved) await saveFile(src);
				await renameFile(projectId, src, target);
				if (buffers[src]) {
					buffers[target] = buffers[src];
					delete buffers[src];
				}
				openTabs = openTabs.map((t) => (t === src ? target : t));
				if (activePath === src) {
					if (collabOn) teardownCollab();
					activePath = target;
					editorKey += 1;
				}
				if (rootFile === src) setRoot(target);
				files = await listFiles(projectId);
				toast(`Renamed to ${target}`, 'success');
			}
		} catch (e) {
			fail('File operation failed', e);
		}
	}

	/** Rename (move) every file under `dir` to `target`, one by one. */
	async function renameFolder(dir: string, target: string) {
		const t = target.trim().replace(/\/+$/, '');
		const err = validatePath(t);
		if (err) {
			toast(`Folder name: ${err}`, 'error');
			return;
		}
		if (t === dir) return;
		if (filePaths.some((p) => p === t || p.startsWith(`${t}/`))) {
			toast(`${t} already exists.`, 'error');
			return;
		}
		const inside = filePaths.filter((p) => p.startsWith(`${dir}/`));
		try {
			for (const src of inside) {
				const dest = `${t}/${src.slice(dir.length + 1)}`;
				if (buffers[src] && buffers[src].content !== buffers[src].saved) await saveFile(src);
				await renameFile(projectId, src, dest);
				if (buffers[src]) {
					buffers[dest] = buffers[src];
					delete buffers[src];
				}
				openTabs = openTabs.map((x) => (x === src ? dest : x));
				if (activePath === src) {
					if (collabOn) teardownCollab();
					activePath = dest;
					editorKey += 1;
				}
				if (rootFile === src) setRoot(dest);
			}
			toast(`Renamed folder to ${t}`, 'success');
		} catch (e) {
			fail('Folder rename failed', e);
		} finally {
			files = await listFiles(projectId).catch(() => files);
		}
	}

	async function removeFolder(dir: string) {
		const inside = filePaths.filter((p) => p.startsWith(`${dir}/`));
		if (!confirm(`Delete folder ${dir} and its ${inside.length} file${inside.length === 1 ? '' : 's'}?`)) return;
		try {
			for (const p of inside) {
				await deleteFile(projectId, p);
				if (openTabs.includes(p)) {
					const b = buffers[p];
					if (b) b.saved = b.content;
					closeTab(p);
				}
			}
			toast(`Deleted ${dir}`, 'success');
		} catch (e) {
			fail('Folder delete failed', e);
		} finally {
			files = await listFiles(projectId).catch(() => files);
		}
	}

	async function removeFile(path: string) {
		confirmDelete = null;
		try {
			await deleteFile(projectId, path);
			files = await listFiles(projectId);
			if (openTabs.includes(path)) {
				const b = buffers[path];
				if (b) b.saved = b.content; // skip the discard prompt
				closeTab(path);
			}
			toast(`Deleted ${path}`, 'success');
		} catch (e) {
			fail('Delete failed', e);
		}
	}

	async function onUploadPicked(list: FileList | null) {
		if (!list || list.length === 0) return;
		let ok = 0;
		const skipped: string[] = [];
		const tooBig: string[] = [];
		for (const f of Array.from(list)) {
			const path = f.name;
			if (validatePath(path)) {
				skipped.push(f.name);
				continue;
			}
			if (f.size > MAX_UPLOAD_BYTES) {
				tooBig.push(f.name);
				continue;
			}
			if (filePaths.includes(path) && !confirm(`Replace ${path}?`)) continue;
			try {
				// Text that round-trips cleanly goes through the text API (editable,
				// diffable); everything else is stored as bytes. Known binary formats
				// always go as bytes — an all-ASCII PDF would otherwise become "text".
				const binaryExt = BINARY_EXT.test(f.name);
				const text = binaryExt ? '' : await f.text();
				if (!binaryExt && f.size <= 1_048_576 &&!text.includes('\u0000') && !text.includes('\uFFFD')) {
					await saveFileContent(projectId, path, text);
				} else {
					await uploadBinary(projectId, path, f);
				}
				ok++;
			} catch (e) {
				fail(`Upload failed for ${path}`, e);
			}
		}
		files = await listFiles(projectId).catch(() => files);
		if (ok) toast(`Uploaded ${ok} file${ok === 1 ? '' : 's'}`, 'success');
		if (skipped.length) toast(`Skipped ${skipped.join(', ')} — invalid file name.`, 'error');
		if (tooBig.length) toast(`Skipped ${tooBig.join(', ')} — larger than 10 MB.`, 'error');
		for (const p of Array.from(list).map((f) => f.name)) {
			// Re-read replaced text files that are open in a tab.
			if (buffers[p] && !binaryPaths.has(p)) void reloadFile(p).then(() => activePath === p && (editorKey += 1));
		}
		if (uploadInput) uploadInput.value = '';
	}

	// ---- compile flow ----

	/** Set synchronously so a second trigger during the pre-compile save is ignored. */
	let compileStarting = false;

	async function compile(clean = false) {
		if (buildBusy || compileStarting) return;
		compileStarting = true;
		try {
			await compileNow(clean);
		} finally {
			compileStarting = false;
		}
	}

	/** Make sure the server has exactly what the editor shows. */
	async function flushEdits() {
		if (dirtyPaths.length > 0 && !collabOn) await saveAll();
		else if (collabOn && activePath && canWrite && buffers[activePath]) {
			// The collab server persists on a short debounce; push the exact
			// editor text so the compile never sees a slightly older copy.
			await saveFileContent(projectId, activePath, buffers[activePath].content).catch(() => {});
		}
	}

	/**
	 * Files changed outside the editor (GitHub pull): refresh the tree and
	 * every open tab without unsaved edits. A live document merges the
	 * change on its own.
	 */
	async function afterExternalChange() {
		void checkGithub(true);
		try {
			files = await listFiles(projectId);
		} catch (e) {
			fail('Could not refresh the file list', e);
			return;
		}
		for (const path of [...openTabs]) {
			if (collabOn && path === activePath) continue;
			const b = buffers[path];
			if (b && b.content !== b.saved) continue;
			await reloadFile(path);
		}
		if (activePath && !collabOn) editorKey += 1;
		refTexts.clear();
		void rebuildRefIndex();
	}

	async function compileNow(clean = false) {
		clearTimeout(autoCompileTimer);
		await flushEdits();
		const rf = rootFile.trim() || 'main.tex';
		const pathErr = validatePath(rf);
		if (pathErr) {
			toast(`Main document: ${pathErr}`, 'error');
			return;
		}
		stopPolling();
		buildBusy = true;
		pollFailures = 0;
		// Until the new build's id arrives, Stop must not act on an older one.
		currentBuildId = null;
		cancelPending = false;
		try {
			const res = await createBuild(projectId, rf, projectSettings?.engine ?? 'xelatex', clean, prefs.draftMode);
			currentBuildId = res.build_id;
			if (cancelPending) {
				cancelPending = false;
				await cancelBuild(res.build_id).catch((e) => fail('Cancel failed', e));
			}
			const rec = await getBuild(res.build_id);
			if (res.build_id !== currentBuildId) return; // superseded by a newer compile
			build = rec;
			upsertHistory(rec);
			if (TERMINAL_BUILD_STATUSES.has(rec.status)) {
				buildBusy = false;
				await finishBuild(rec);
			} else {
				pollTimer = setInterval(() => void pollBuild(), 1000);
			}
		} catch (e) {
			buildBusy = false;
			currentBuildId = null;
			fail('Compile failed to start', e);
		}
	}

	let pollInFlight = false;
	async function pollBuild() {
		const id = currentBuildId;
		if (!id) {
			stopPolling();
			return;
		}
		if (pollInFlight) return;
		pollInFlight = true;
		try {
			const rec = await getBuild(id);
			if (id !== currentBuildId) return; // stale response — ignore
			pollFailures = 0;
			build = rec;
			upsertHistory(rec);
			if (TERMINAL_BUILD_STATUSES.has(rec.status)) {
				stopPolling();
				buildBusy = false;
				await finishBuild(rec);
			}
		} catch (e) {
			if (sessionExpired(e)) {
				stopPolling();
				buildBusy = false;
				return;
			}
			pollFailures += 1;
			if (pollFailures >= 3) {
				stopPolling();
				buildBusy = false;
				toast(`Lost contact with build ${id}: ${errMsg(e)}`, 'error');
			}
		} finally {
			pollInFlight = false;
		}
	}

	/** Run once the next build has succeeded (a SyncTeX jump waiting for data). */
	let afterBuild: (() => void) | null = null;

	async function finishBuild(rec: BuildRecord) {
		logBuild = rec;
		const then = afterBuild;
		afterBuild = null;
		if (rec.status === 'SUCCEEDED') {
			await loadArtifact(rec.id, rec.root_file.replace(/\.tex$/i, '.pdf'));
			then?.();
			if (parseTexLog(rec.log).errors.length > 0) showLogs = true;
		} else if (rec.status === 'FAILED') {
			showLogs = true;
			toast(`Compile failed${rec.error_code ? ` (${rec.error_code})` : ''} — showing the log; previous PDF kept.`, 'error');
		} else if (rec.status === 'TIMED_OUT') {
			showLogs = true;
			toast('Compile timed out.', 'error');
		} else if (rec.status === 'CANCELLED') {
			toast('Compile cancelled.');
		}
	}

	/** Fetch the artifact with Authorization and hand an object URL to the PDF viewer. */
	async function loadArtifact(id: string, label: string, quiet = false) {
		try {
			const blob = await fetchArtifactBlob(id);
			// pdf.js may still be reading the previous blob while it swaps
			// documents; revoking it right away logs ERR_FILE_NOT_FOUND.
			const old = pdfUrl;
			if (old) setTimeout(() => URL.revokeObjectURL(old), 30_000);
			pdfUrl = URL.createObjectURL(blob);
			pdfLabel = label;
			pdfBuildId = id;
			if (!quiet) showLogs = false;
		} catch (e) {
			if (!quiet) fail('Compiled, but the PDF could not be downloaded', e);
		}
	}

	/** Stop pressed while the build request is still on its way. */
	let cancelPending = false;

	async function cancelCurrentBuild() {
		const id = currentBuildId;
		if (!id) {
			// The build is being created: cancel it as soon as its id is known.
			if (buildBusy) {
				cancelPending = true;
				toast('Stopping the compile…');
			}
			return;
		}
		try {
			await cancelBuild(id);
			toast('Stopping the compile…');
		} catch (e) {
			fail('Cancel failed', e);
		}
	}

	async function viewHistoryPdf(entry: SessionHistoryEntry) {
		historyPdfBusy = true;
		try {
			await loadArtifact(entry.build_id, entry.root_file.replace(/\.tex$/i, '.pdf'));
			mobileTab = 'preview';
		} finally {
			historyPdfBusy = false;
		}
	}

	async function viewHistoryLog(entry: SessionHistoryEntry) {
		try {
			logBuild = await getBuild(entry.build_id);
			showLogs = true;
			mobileTab = 'preview';
		} catch (e) {
			fail('Could not load build', e);
		}
	}

	function downloadPdf() {
		if (!pdfUrl) return;
		const a = document.createElement('a');
		a.href = pdfUrl;
		a.download = `${projectName.replace(/[^\w.-]+/g, '_') || 'document'}.pdf`;
		a.click();
	}

	async function jumpToSource(file: string | null, line: number) {
		const target = file && filePaths.includes(file) ? file : rootFile;
		await openFile(target, line);
		if (editorView && activePath === target && pendingJump) {
			gotoLine(editorView, pendingJump);
			pendingJump = null;
		}
	}

	// ---- \\cite / \\ref completion index ----
	let refIndex: RefIndex = EMPTY_INDEX;
	const refTexts = new Map<string, string>();
	let refTimer: ReturnType<typeof setTimeout> | undefined;

	/** Rebuild labels and bibliography keys from every .tex and .bib file. */
	async function rebuildRefIndex() {
		const wanted = filePaths.filter((p) => /\.(tex|bib)$/i.test(p) && !binaryPaths.has(p));
		for (const p of [...refTexts.keys()]) if (!wanted.includes(p)) refTexts.delete(p);
		await Promise.all(
			wanted
				.filter((p) => !buffers[p] && !refTexts.has(p))
				.map((p) =>
					getFileContent(projectId, p)
						.then((c) => refTexts.set(p, c))
						.catch(() => {})
				)
		);
		const labels = [];
		const cites = [];
		for (const p of wanted) {
			const text = buffers[p]?.content ?? refTexts.get(p) ?? '';
			if (/\.bib$/i.test(p)) cites.push(...parseBib(p, text));
			else labels.push(...parseLabels(p, text));
		}
		refIndex = { labels, cites };
	}

	function scheduleRefIndex() {
		clearTimeout(refTimer);
		refTimer = setTimeout(() => void rebuildRefIndex(), 1500);
	}

	// ---- references ----
	const bibFiles = $derived(filePaths.filter((p) => /\.bib$/i.test(p)));

	/** Append BibTeX entries that are not in `target` yet; cite `cite` at the cursor. */
	async function addReferences(bibtex: string, target: string, cite?: string): Promise<{ added: number; skipped: number }> {
		const err = validatePath(target);
		if (err || !/\.bib$/i.test(target)) throw new Error('Choose a .bib file name, e.g. references.bib');
		const live = collabOn && activePath === target && editorView;
		const current = live ? editorView!.state.doc.toString() : filePaths.includes(target) ? (buffers[target]?.content ?? (await getFileContent(projectId, target))) : '';
		const have = bibKeys(current);
		const entries = bibtex.split(/(?=^@)/m).map((e) => e.trim()).filter((e) => e.startsWith('@'));
		const fresh = entries.filter((e) => {
			const key = /@\w+\s*[{(]\s*([^,\s]+)/.exec(e)?.[1];
			return key && !have.has(key);
		});
		if (fresh.length) {
			const addition = `${current && !current.endsWith('\n') ? '\n' : ''}${current ? '\n' : ''}${fresh.join('\n\n')}\n`;
			if (live) {
				editorView!.dispatch({ changes: { from: editorView!.state.doc.length, insert: addition }, userEvent: 'input' });
			} else {
				await saveFileContent(projectId, target, current + addition);
				if (buffers[target]) buffers[target] = { ...buffers[target], content: current + addition, saved: current + addition };
				if (!filePaths.includes(target)) files = await listFiles(projectId);
			}
		}
		refTexts.delete(target);
		void rebuildRefIndex();
		if (cite && editorView && activePath && /\.tex$/i.test(activePath) && canWrite) {
			const sel = editorView.state.selection.main;
			editorView.dispatch({ changes: { from: sel.from, to: sel.to, insert: `\\cite{${cite}}` }, userEvent: 'input', scrollIntoView: true });
		}
		return { added: fresh.length, skipped: entries.length - fresh.length };
	}

	// ---- copy ----
	async function makeCopy() {
		const name = prompt('Name of the copy', `${projectName} (Copy)`);
		if (name === null) return;
		try {
			await flushEdits();
			const c = await copyProject(projectId, name.trim() || undefined);
			toast(`Copied to “${c.name}”`, 'success');
			goto(`/projects/${encodeURIComponent(c.id)}`);
		} catch (e) {
			fail('Copy failed', e);
		}
	}

	// ---- AI writing help ----
	function aiSelection(): { text: string; context: string } | null {
		const v = editorView;
		if (!v) return null;
		const sel = v.state.selection.main;
		const text = v.state.sliceDoc(sel.from, sel.to);
		const context = v.state.sliceDoc(Math.max(0, sel.from - 1500), Math.min(v.state.doc.length, sel.to + 1500));
		return { text, context };
	}

	function aiReplace(text: string) {
		const v = editorView;
		if (!v || !canWrite) return;
		const sel = v.state.selection.main;
		v.dispatch({ changes: { from: sel.from, to: sel.to, insert: text }, selection: { anchor: sel.from, head: sel.from + text.length }, userEvent: 'input', scrollIntoView: true });
	}

	function aiInsert(text: string) {
		const v = editorView;
		if (!v || !canWrite) return;
		const at = v.state.doc.lineAt(v.state.selection.main.to).to;
		v.dispatch({ changes: { from: at, insert: `\n\n${text}` }, userEvent: 'input', scrollIntoView: true });
	}

	// ---- AI help ----
	let aiEnabled = $state(false);

	/** Replace `find` with `replace` on the fix's line, through the editor (so live sessions sync it). */
	async function applyAiFix(fix: AiFix): Promise<boolean> {
		await openFile(fix.file, fix.line);
		await tick();
		const v = editorView;
		if (!v || activePath !== fix.file || fix.line > v.state.doc.lines) {
			toast('Could not open the line to fix.', 'error');
			return false;
		}
		const line = v.state.doc.line(fix.line);
		const at = line.text.indexOf(fix.find);
		if (at < 0) {
			toast('That line changed since the AI read it.', 'error');
			return false;
		}
		v.dispatch({
			changes: { from: line.from + at, to: line.from + at + fix.find.length, insert: fix.replace },
			selection: { anchor: line.from + at + fix.replace.length },
			scrollIntoView: true,
			userEvent: 'input'
		});
		toast(`Fixed ${fix.file}, line ${fix.line}`, 'success');
		return true;
	}

	// ---- SyncTeX ----

	/** Show the cursor's source line in the PDF. */
	async function syncToPdf(retry = true) {
		if (!activePath || activeIsBinary) return;
		if (!pdfBuildId) {
			toast('Compile first to jump between the source and the PDF.');
			return;
		}
		try {
			const r = await synctexForward(pdfBuildId, activePath, cursorLine);
			if (!showPdf) setLayout('split');
			showLogs = false;
			mobileTab = 'preview';
			await tick();
			pdfViewer?.showBoxes(r.boxes);
		} catch (e) {
			syncFailed(e, retry ? () => void syncToPdf(false) : null);
		}
	}

	/** Double-click in the PDF: open the source line that produced it. */
	async function syncToSource(page: number, x: number, y: number, retry = true) {
		if (!pdfBuildId) return;
		try {
			const r = await synctexInverse(pdfBuildId, page, x, y);
			mobileTab = 'editor';
			await jumpToSource(r.file, r.line);
		} catch (e) {
			syncFailed(e, retry ? () => void syncToSource(page, x, y, false) : null);
		}
	}

	/** `retry` repeats the jump once a fresh build (with SyncTeX data) is in. */
	function syncFailed(e: unknown, retry: (() => void) | null) {
		if (e instanceof ApiError && e.code === 'NO_MATCH') toast('No matching position found.');
		else if (e instanceof ApiError && e.code === 'SYNCTEX_UNAVAILABLE') {
			// An older PDF (built before SyncTeX was kept): compile, then jump.
			if (retry && canWrite) {
				afterBuild = retry;
				if (!buildBusy) void compile();
			} else toast('Recompile to jump between the source and this PDF.');
		}
		else fail('SyncTeX', e);
	}

	function onViewReady(v: EditorView) {
		editorView = v;
		if (pendingJump) {
			const l = pendingJump;
			pendingJump = null;
			void tick().then(() => gotoLine(v, l));
		}
	}

	function onCursor(line: number, col: number) {
		cursorLine = line;
		cursorCol = col;
		selTick++;
		bridge?.push(true);
		if (editorView) heading = currentHeading(editorView);
		if (prefs.livePreview) scheduleSnippet();
	}

	// ---- live preview ----
	let liveSnippet = $state<TexSnippet | null>(null);
	let snippetTimer: ReturnType<typeof setTimeout> | undefined;
	function scheduleSnippet() {
		clearTimeout(snippetTimer);
		snippetTimer = setTimeout(() => {
			const v = editorView;
			if (!v || !activePath || !/\.tex$/i.test(activePath)) {
				liveSnippet = null;
				return;
			}
			const next = snippetAt(v.state.doc.toString(), v.state.selection.main.head);
			if (next?.body !== liveSnippet?.body) liveSnippet = next;
		}, 250);
	}
	$effect(() => {
		if (prefs.livePreview) scheduleSnippet();
	});

	let rootCache: { at: number; text: string } | null = null;
	/** The main document's preamble: live text when it is open, else saved. */
	async function rootPreamble(): Promise<string | null> {
		if (activePath === rootFile && editorView) return preambleOf(editorView.state.doc.toString());
		if (!rootCache || Date.now() - rootCache.at > 20_000) {
			rootCache = { at: Date.now(), text: await getFileContent(projectId, rootFile) };
		}
		return preambleOf(rootCache.text);
	}

	function toggleLivePreview() {
		prefs.livePreview = !prefs.livePreview;
		savePrefs();
		if (prefs.livePreview) scheduleSnippet();
	}

	// ---- fonts ----
	/** Make a family the main font of the main document (fontspec). */
	async function useMainFont(family: string) {
		showFonts = false;
		if (activePath !== rootFile) await openFile(rootFile);
		for (let i = 0; i < 40 && !(editorView && activePath === rootFile); i++) await new Promise((r) => setTimeout(r, 100));
		const v = editorView;
		if (!v || activePath !== rootFile) return;
		const text = v.state.doc.toString();
		const begin = text.indexOf('\\begin{document}');
		if (begin < 0) {
			toast(`No \\begin{document} in ${rootFile}`, 'error');
			return;
		}
		const set = /\\setmainfont(\[[^\]]*\])?\{[^}]*\}/.exec(text.slice(0, begin));
		if (set) {
			v.dispatch({ changes: { from: set.index, to: set.index + set[0].length, insert: `\\setmainfont{${family}}` } });
		} else {
			const fontspec = /\\usepackage(\[[^\]]*\])?\{fontspec\}/.test(text.slice(0, begin));
			v.dispatch({ changes: { from: begin, insert: `${fontspec ? '' : '\\usepackage{fontspec}\n'}\\setmainfont{${family}}\n` } });
		}
		toast(`Main font: ${family}`, 'success');
	}

	// ---- bad boxes ----
	let badBoxes = $state<BadBox[]>([]);
	let badBoxesFor = '';
	$effect(() => {
		const id = pdfBuildId;
		const on = prefs.badBoxes;
		if (!on || !id) {
			badBoxes = [];
			badBoxesFor = '';
			return;
		}
		if (badBoxesFor === id) return;
		badBoxesFor = id;
		void loadBadBoxes(id);
	});

	async function loadBadBoxes(id: string) {
		try {
			const rec = logBuild?.id === id && logBuild.log ? logBuild : await getBuild(id);
			const entries = parseTexLog(rec.log).info.filter((e) => /^(Overfull|Underfull) \\hbox/.test(e.message) && e.file && e.line);
			const keys = new Map<string, (typeof entries)[number]>();
			for (const e of entries) keys.set(`${e.file}:${e.line}`, e);
			const lines = [...keys.values()].slice(0, 300).map((e) => ({ file: e.file!, line: e.line! }));
			if (lines.length === 0) {
				if (badBoxesFor === id) badBoxes = [];
				return;
			}
			const found = await synctexLines(id, lines);
			if (badBoxesFor !== id) return;
			const seen = new Set<string>();
			badBoxes = found.flatMap((f) => {
				const e = keys.get(`${f.file}:${f.line}`)!;
				// SyncTeX also returns the paragraph / frame boxes around the
				// line; mark the line itself (or the smallest box).
				let boxes = f.boxes.filter((b) => b.h > 0 && b.h <= 40);
				if (boxes.length === 0) boxes = [...f.boxes].sort((a, b) => a.w * a.h - b.w * b.h).slice(0, 1);
				return boxes
					.filter((b) => {
						const k = `${b.page}:${Math.round(b.x)}:${Math.round(b.y)}:${Math.round(b.w)}:${Math.round(b.h)}`;
						return !seen.has(k) && !!seen.add(k);
					})
					.map((b) => ({ ...b, message: e.message, file: f.file, line: f.line, overfull: e.message.startsWith('Overfull') }));
			});
		} catch {
			if (badBoxesFor === id) badBoxes = [];
		}
	}

	function toggleBadBoxes() {
		prefs.badBoxes = !prefs.badBoxes;
		savePrefs();
	}

	async function savePagePng() {
		const b = await pdfViewer?.pagePng(pdfPage, 200);
		if (!b) return;
		const a = document.createElement('a');
		const url = URL.createObjectURL(b);
		a.href = url;
		a.download = `${projectName.replace(/[^\w.-]+/g, '_') || 'document'}-page${pdfPage}.png`;
		a.click();
		setTimeout(() => URL.revokeObjectURL(url), 10_000);
	}

	/** Server limit for one uploaded file. */
	const MAX_UPLOAD_BYTES = 10 * 1_048_576;

	/** Formats never stored as editable text, whatever their bytes look like. */
	const BINARY_EXT = /\.(pdf|png|jpe?g|gif|bmp|webp|tiff?|ico|zip|gz|tgz|7z|rar|ttf|otf|woff2?|eot|mp3|mp4|wav|ogg|webm|docx?|xlsx?|pptx?|odt)$/i;

	// ---- file history ----
	let versionSel = $state<{ version: FileVersion; previous: FileVersion | null } | null>(null);
	let versionCurrent = $state<string | null>(null);
	let historyRefresh = $state(0);

	function selectVersion(v: FileVersion, list: FileVersion[]) {
		// The list is newest first: the previous version is the next older one of the same file.
		const older = list.filter((x) => x.path === v.path && new Date(x.updated_at) < new Date(v.updated_at));
		versionSel = { version: v, previous: older[0] ?? null };
		mobileTab = 'editor';
		const path = v.path;
		versionCurrent = buffers[path]?.content ?? null;
		if (versionCurrent === null && filePaths.includes(path) && !binaryPaths.has(path)) {
			void getFileContent(projectId, path)
				.then((c) => {
					if (versionSel?.version.path === path) versionCurrent = c;
				})
				.catch(() => {});
		}
	}

	async function doRestore(v: FileVersion) {
		if (!confirm(`Restore ${v.path} to this version? The current text is kept in history.`)) return;
		try {
			await saveAll();
			await restoreVersion(projectId, v.id);
			files = await listFiles(projectId);
			const f = await getFileVersioned(projectId, v.path);
			versionSel = null;
			historyRefresh += 1;
			// Closing the history view remounts the editor; wait for the new view.
			await tick();
			await tick();
			if (collabOn && activePath === v.path && editorView) {
				// Live: the shared document in the collab server would overwrite a
				// database-only restore, so apply it as an edit everyone receives.
				editorView.dispatch({
					changes: { from: 0, to: editorView.state.doc.length, insert: f.content },
					userEvent: 'input'
				});
			} else {
				buffers[v.path] = { content: f.content, saved: f.content, version: f.updated_at };
				if (activePath === v.path) editorKey += 1;
				else await openFile(v.path);
			}
			toast(`Restored ${v.path}`, 'success');
		} catch (e) {
			fail('Restore failed', e);
		}
	}

	async function doLabel(v: FileVersion, label: string | null) {
		try {
			await labelVersion(projectId, v.id, label);
			if (versionSel) versionSel = { ...versionSel, version: { ...v, label } };
			historyRefresh += 1;
		} catch (e) {
			fail('Could not save the label', e);
		}
	}

	// ---- review comments ----
	let comments = $state<Comment[]>([]);
	let reviewDraft = $state<{ path: string; quote: string; from: number; to: number } | null>(null);
	let activeThreadId = $state<string | null>(null);

	async function loadComments() {
		try {
			comments = await listComments(projectId);
		} catch (e) {
			if (!sessionExpired(e)) console.warn('comments unavailable', e);
		}
	}

	type LocatedThread = Thread & { range: { from: number; to: number } | null };
	const threads = $derived.by<LocatedThread[]>(() => {
		if (!activePath) return [];
		const doc = buffers[activePath]?.content ?? '';
		return comments
			.filter((c) => !c.thread_id && c.path === activePath)
			.map((root) => {
				const range = locateQuote(doc, root.quote, root.anchor_from);
				return { root, replies: comments.filter((c) => c.thread_id === root.id), located: !!range, range };
			});
	});
	const openThreadCount = $derived(comments.filter((c) => !c.thread_id && !c.resolved).length);
	const highlights = $derived(
		threads
			.filter((t) => !t.root.resolved && t.range)
			.map((t) => ({ from: t.range!.from, to: t.range!.to, id: t.root.id, active: t.root.id === activeThreadId }))
	);

	function startComment() {
		if (!editorView || !activePath) return;
		const sel = editorView.state.selection.main;
		if (sel.empty) {
			toast('Select the text you want to comment on first.');
			return;
		}
		reviewDraft = {
			path: activePath,
			quote: editorView.state.sliceDoc(sel.from, sel.to).slice(0, 2000),
			from: sel.from,
			to: sel.to
		};
		sideTab = 'review';
		sideOpen = true;
		mobileTab = 'files';
	}

	async function submitComment(body: string): Promise<boolean> {
		const d = reviewDraft;
		if (!d) return false;
		try {
			const r = await createComment(projectId, { path: d.path, quote: d.quote, anchor_from: d.from, anchor_to: d.to, body });
			reviewDraft = null;
			activeThreadId = r.id;
			await loadComments();
			return true;
		} catch (e) {
			fail('Could not add the comment', e);
			return false;
		}
	}

	async function replyComment(threadId: string, body: string): Promise<boolean> {
		try {
			await createComment(projectId, { thread_id: threadId, body });
			await loadComments();
			return true;
		} catch (e) {
			fail('Could not reply', e);
			return false;
		}
	}

	async function resolveThread(threadId: string, resolved: boolean) {
		try {
			await updateComment(projectId, threadId, { resolved });
			await loadComments();
		} catch (e) {
			fail('Could not update the comment', e);
		}
	}

	async function removeComment(commentId: string) {
		if (!confirm('Delete this comment?')) return;
		try {
			await deleteComment(projectId, commentId);
			await loadComments();
		} catch (e) {
			fail('Could not delete the comment', e);
		}
	}

	function focusThread(id: string) {
		activeThreadId = id;
		const t = threads.find((x) => x.root.id === id);
		if (t?.range && editorView) {
			editorView.dispatch({ selection: { anchor: t.range.from, head: t.range.to }, scrollIntoView: true });
		}
	}

	function onHighlightClick(id: string) {
		activeThreadId = id;
		sideTab = 'review';
		sideOpen = true;
	}

	// ---- chat (polling) ----
	let chat = $state<ChatMessage[]>([]);
	let chatLoading = $state(false);
	let chatSeen = $state('');
	const chatSeenKey = $derived(`thotex_chat_seen_${projectId}`);
	const chatOpen = $derived(sideOpen && sideTab === 'chat');
	const chatUnread = $derived(
		chatOpen ? 0 : chat.filter((m) => m.created_at > chatSeen && m.user_id !== me?.user_id).length
	);

	async function pollChat() {
		if (!projectId) return;
		const last = chat[chat.length - 1]?.created_at;
		if (chat.length === 0) chatLoading = true;
		try {
			const fresh = await listChat(projectId, last);
			if (fresh.length) {
				const seen = new Set(chat.map((m) => m.id));
				chat = [...chat, ...fresh.filter((m) => !seen.has(m.id))];
			}
			if (!chatSeen) {
				try {
					chatSeen = localStorage.getItem(chatSeenKey) ?? '';
				} catch {
					/* ignore */
				}
			}
		} catch (e) {
			if (!sessionExpired(e)) console.warn('chat unavailable', e);
		} finally {
			chatLoading = false;
		}
	}

	async function sendChat(body: string): Promise<boolean> {
		try {
			await postChat(projectId, body);
			await pollChat();
			return true;
		} catch (e) {
			fail('Message not sent', e);
			return false;
		}
	}

	// Mark chat as read while it is open.
	$effect(() => {
		const last = chat[chat.length - 1]?.created_at;
		if (chatOpen && last && last > chatSeen) {
			chatSeen = last;
			try {
				localStorage.setItem(chatSeenKey, last);
			} catch {
				/* ignore */
			}
		}
	});

	// Poll chat fast while it is open, slowly otherwise; comments while reviewing.
	$effect(() => {
		const open = chatOpen;
		const reviewing = sideOpen && sideTab === 'review';
		const t1 = setInterval(() => void pollChat(), open ? 4000 : 20000);
		const t2 = reviewing ? setInterval(() => void loadComments(), 15000) : undefined;
		return () => {
			clearInterval(t1);
			if (t2) clearInterval(t2);
		};
	});

	// GitHub: check on open, every 3 minutes, and when the tab regains focus.
	$effect(() => {
		const first = setTimeout(() => void checkGithub(true), 2000);
		const t = setInterval(() => void checkGithub(), 180_000);
		const onFocus = () => void checkGithub();
		window.addEventListener('focus', onFocus);
		document.addEventListener('visibilitychange', onFocus);
		return () => {
			clearTimeout(first);
			clearInterval(t);
			window.removeEventListener('focus', onFocus);
			document.removeEventListener('visibilitychange', onFocus);
		};
	});

	// Claude Code bridge: one event stream per editor page.
	$effect(() => {
		const b = untrack(() =>
			startIde(ideState, {
				onOpenFile: (p, line) => {
					if (filePaths.includes(p)) void openFile(p, line);
					else toast(`Claude Code: no file ${p}`, 'error');
				},
				onReview: (r) => {
					claudeReviews = [...claudeReviews, r];
				},
				onReviewClosed: (id) => {
					claudeReviews = claudeReviews.filter((r) => r.id !== id);
				},
				onFilesChanged: () => void afterExternalChange(),
				onBuildDone: (id) => void onAgentBuild(id)
			})
		);
		bridge = b;
		return () => {
			b.stop();
			bridge = null;
		};
	});
	$effect(() => {
		void [activePath, openTabs, dirtyPaths, logBuild, projectName, rootFile];
		bridge?.push();
	});

	// ---- layout ----

	function setLayout(l: LayoutMode) {
		prefs.layout = l;
		savePrefs();
		if (l === 'pdf') mobileTab = 'preview';
		else if (l === 'editor') mobileTab = 'editor';
	}

	function toggleFocusMode() {
		focusMode = !focusMode;
	}

	const SIDE_LABEL: Record<SideTab, string> = {
		files: 'Files',
		search: 'Search',
		builds: 'Builds',
		versions: 'History',
		git: 'Git',
		review: 'Review',
		chat: 'Chat',
		ai: 'AI'
	};
	const SIDE_ICON: Record<SideTab, IconName> = {
		files: 'files',
		search: 'search',
		builds: 'archive',
		versions: 'history',
		git: 'git-branch',
		review: 'message',
		chat: 'message',
		ai: 'sparkle'
	};

	/** Phones: show a side panel (always opens, never toggles). */
	function phonePanel(tab: SideTab) {
		sideTab = tab;
		showMobile('files');
	}

	/** Phones have no menubar or rail: the essentials, then every command. */
	const mobileMenu = $derived<MenuItem[]>([
		{ label: 'Recompile', icon: 'refresh', disabled: buildBusy, onSelect: () => (void compile(), showMobile('preview')) },
		{ label: 'Share', icon: 'users', onSelect: () => (showShare = true) },
		{ label: 'Export', icon: 'external', onSelect: () => (showExport = true) },
		{ label: 'Compare versions', icon: 'arrow-left-right', onSelect: () => (showCompare = true) },
		{ label: 'Download PDF', icon: 'download', disabled: !pdfUrl, onSelect: downloadPdf },
		{ kind: 'separator' },
		{ label: 'Search project', icon: 'search', onSelect: () => phonePanel('search') },
		{ label: 'Review', icon: 'message', onSelect: () => phonePanel('review') },
		{ label: 'Chat', icon: 'message', onSelect: () => phonePanel('chat') },
		{ label: 'AI assistant', icon: 'sparkle', onSelect: () => phonePanel('ai') },
		{ label: 'File history', icon: 'history', onSelect: () => phonePanel('versions') },
		{ label: 'Version control', icon: 'git-branch', onSelect: () => phonePanel('git') },
		{ label: 'Claude', icon: 'sparkle', onSelect: toggleAgent },
		{ label: 'Claude Code', icon: 'sparkle', onSelect: () => (showClaude = true) },
		{ label: 'Compile history', icon: 'archive', onSelect: () => phonePanel('builds') },
		{ kind: 'separator' },
		{ label: 'Project settings', icon: 'settings', onSelect: () => (showSettings = true) },
		{ label: 'All commands', icon: 'search', onSelect: () => (showPalette = true) }
	]);

	/** The git panel lives in the side bar (phones: the panel pane). */
	function showGitPanel() {
		if (window.matchMedia('(max-width: 900px)').matches) phonePanel('git');
		else {
			sideTab = 'git';
			sideOpen = true;
			focusMode = false;
		}
	}

	function openSide(tab: SideTab) {
		if (sideOpen && sideTab === tab) sideOpen = false;
		else {
			sideTab = tab;
			sideOpen = true;
		}
		mobileTab = 'files';
	}

	/** Phone layout shows one pane at a time; make sure the chosen one is rendered. */
	function showMobile(tab: typeof mobileTab) {
		mobileTab = tab;
		focusMode = false;
		if (tab === 'claude') agentMounted = true;
		if (tab === 'files') sideOpen = true;
		else if (tab === 'editor' && prefs.layout === 'pdf') setLayout('split');
		else if (tab === 'preview' && prefs.layout === 'editor') setLayout('split');
		mobileTab = tab;
	}

	function startDrag(kind: 'side' | 'pdf' | 'agent', e: PointerEvent) {
		const el = e.currentTarget as HTMLElement;
		el.setPointerCapture(e.pointerId);
		const container = el.closest('.workspace') as HTMLElement | null;
		const rect = container?.getBoundingClientRect();
		const move = (ev: PointerEvent) => {
			if (!rect) return;
			if (kind === 'side') {
				prefs.fileTreeWidth = Math.round(Math.min(480, Math.max(180, ev.clientX - rect.left - 48)));
			} else if (kind === 'agent') {
				prefs.agentWidth = Math.round(Math.min(720, Math.max(300, rect.right - ev.clientX)));
			} else {
				const agent = prefs.agentOpen ? prefs.agentWidth : 0;
				prefs.pdfWidthPct = Math.round(Math.min(75, Math.max(22, ((rect.right - agent - ev.clientX) / rect.width) * 100)));
			}
		};
		const up = () => {
			el.removeEventListener('pointermove', move);
			el.removeEventListener('pointerup', up);
			savePrefs();
		};
		el.addEventListener('pointermove', move);
		el.addEventListener('pointerup', up);
	}

	function resizeKey(kind: 'side' | 'pdf' | 'agent', e: KeyboardEvent) {
		const d = e.key === 'ArrowLeft' ? -1 : e.key === 'ArrowRight' ? 1 : 0;
		if (!d) return;
		e.preventDefault();
		if (kind === 'side') prefs.fileTreeWidth = Math.min(480, Math.max(180, prefs.fileTreeWidth + d * 16));
		else if (kind === 'agent') prefs.agentWidth = Math.min(720, Math.max(300, prefs.agentWidth - d * 16));
		else prefs.pdfWidthPct = Math.min(75, Math.max(22, prefs.pdfWidthPct - d * 2));
		savePrefs();
	}

	// ---- global shortcuts ----
	function onKeydown(e: KeyboardEvent) {
		const mod = e.ctrlKey || e.metaKey;
		// The editor's own keymap already handled it (Ctrl+Enter / Ctrl+S).
		if (!mod || e.defaultPrevented) return;
		const k = e.key.toLowerCase();
		if (k === 'enter') {
			e.preventDefault();
			void compile();
		} else if (k === 's' && !e.shiftKey) {
			e.preventDefault();
			void doSave();
		} else if (e.shiftKey && k === 'f') {
			e.preventDefault();
			openSide('search');
			sideTab = 'search';
			sideOpen = true;
		} else if (e.shiftKey && k === 'm') {
			e.preventDefault();
			toggleFocusMode();
		} else if (e.shiftKey && k === 'e') {
			e.preventDefault();
			sideOpen = !sideOpen;
		} else if (e.shiftKey && k === 'j') {
			e.preventDefault();
			void syncToPdf();
		} else if ((k === 'k' && !e.shiftKey) || (e.shiftKey && k === 'p')) {
			e.preventDefault();
			showPalette = true;
		}
	}

	async function logout() {
		stopPolling();
		teardownCollab();
		await apiLogout();
		clearSession();
		goto('/login');
	}

	// ---- menubar definitions ----
	const ed = (fn: (v: EditorView) => void) => () => {
		if (editorView) fn(editorView);
	};
	const noEditor = $derived(!editorView || !activePath || activeIsBinary || !!versionSel);
	const noEdit = $derived(noEditor || !canWrite);

	const fileMenu = $derived<MenuItem[]>([
		{ label: 'New file', icon: 'file-plus', disabled: !canWrite, onSelect: () => (pathDialog = { mode: 'new', initial: '' }) },
		{ label: 'Upload file', icon: 'upload', disabled: !canWrite, onSelect: () => uploadInput?.click() },
		{ label: 'Share', icon: 'users', onSelect: () => (showShare = true) },
		{ kind: 'separator' },
		{ label: 'Save', icon: 'save', shortcut: 'Ctrl+S', disabled: dirtyPaths.length === 0 || !canWrite, onSelect: () => void doSave() },
		{ label: 'History', icon: 'history', onSelect: () => openSide('versions') },
		{ label: 'Compare versions', icon: 'arrow-left-right', onSelect: () => (showCompare = true) },
		{ label: 'Word count', icon: 'hash', disabled: !active, onSelect: () => (showWordCount = true) },
		{ kind: 'separator' },
		{ label: 'Download PDF', icon: 'download', disabled: !pdfUrl, onSelect: downloadPdf },
		{ label: 'Download source (.zip)', icon: 'download', onSelect: () => void downloadProjectZip(projectId, projectName).catch((e) => fail('Download failed', e)) },
		{ label: 'Export', icon: 'external', onSelect: () => (showExport = true) },
		{ label: 'Make a copy', icon: 'copy', onSelect: () => void makeCopy() },
		{ label: 'References', icon: 'book', onSelect: () => (showRefs = true) },
		{ label: 'Linked files', icon: 'link', onSelect: () => (showLinked = true) },
		{ label: 'Version control', icon: 'git-branch', onSelect: () => showGitPanel() },
		{ label: 'Claude', icon: 'sparkle', onSelect: toggleAgent },
		{ label: 'Claude Code', icon: 'sparkle', onSelect: () => (showClaude = true) },
		{ label: 'GitHub', icon: 'git-branch', onSelect: () => (showGithub = true) },
		{ kind: 'separator' },
		{ label: 'Project settings', icon: 'settings', onSelect: () => (showSettings = true) }
	]);

	const editMenu = $derived<MenuItem[]>([
		{ label: 'Undo', shortcut: 'Ctrl+Z', disabled: noEdit, onSelect: ed((v) => undo(v)) },
		{ label: 'Redo', shortcut: 'Ctrl+Y', disabled: noEdit, onSelect: ed((v) => redo(v)) },
		{ kind: 'separator' },
		{ label: 'Find & replace', shortcut: 'Ctrl+F', disabled: noEditor, onSelect: ed((v) => openSearchPanel(v)) },
		{ label: 'Search project', shortcut: 'Ctrl+Shift+F', onSelect: () => openSide('search') },
		{ label: 'Select all', shortcut: 'Ctrl+A', disabled: noEditor, onSelect: ed((v) => selectAll(v)) },
		{ kind: 'separator' },
		{ label: 'Toggle comment', shortcut: 'Ctrl+/', disabled: noEdit, onSelect: ed(toggleComment) }
	]);

	const insertMenu = $derived<MenuItem[]>([
		{
			label: 'Math',
			icon: 'sigma',
			disabled: noEdit,
			submenu: [
				{ label: 'Inline math', onSelect: ed((v) => insertSnippet(v, SNIPPETS.inlineMath)) },
				{ label: 'Display math', onSelect: ed((v) => insertSnippet(v, SNIPPETS.displayMath)) },
				{ label: 'Numbered equation', onSelect: ed((v) => insertSnippet(v, SNIPPETS.equation)) },
				{ label: 'Aligned equations', onSelect: ed((v) => insertSnippet(v, SNIPPETS.align)) }
			]
		},
		{ label: 'Figure', icon: 'image', disabled: noEdit, onSelect: ed((v) => insertSnippet(v, SNIPPETS.figure)) },
		{ label: 'Table', icon: 'table', disabled: noEdit, onSelect: ed((v) => insertSnippet(v, SNIPPETS.table)) },
		{ kind: 'separator' },
		{ label: 'Citation', icon: 'quote', disabled: noEdit, onSelect: ed((v) => insertSnippet(v, SNIPPETS.cite)) },
		{ label: 'Citation from references…', icon: 'book', disabled: noEdit, onSelect: () => (showRefs = true) },
		{ label: 'Cross reference', icon: 'at', disabled: noEdit, onSelect: ed((v) => insertSnippet(v, SNIPPETS.ref)) },
		{ label: 'Link', icon: 'link', disabled: noEdit, onSelect: ed((v) => insertSnippet(v, SNIPPETS.link)) },
		{ label: 'Footnote', disabled: noEdit, onSelect: ed((v) => insertSnippet(v, SNIPPETS.footnote)) },
		{ kind: 'separator' },
		{ label: 'Title block', disabled: noEdit, onSelect: ed((v) => insertSnippet(v, SNIPPETS.title)) },
		{ label: 'Abstract', disabled: noEdit, onSelect: ed((v) => insertSnippet(v, SNIPPETS.abstract)) }
	]);

	const layoutItems = $derived<MenuItem[]>([
		{ kind: 'heading', label: 'Layout' },
		{ label: 'Split view', icon: 'layout', checked: prefs.layout === 'split', onSelect: () => setLayout('split') },
		{ label: 'Editor only', icon: 'edit', checked: prefs.layout === 'editor', onSelect: () => setLayout('editor') },
		{ label: 'PDF only', icon: 'file-text', checked: prefs.layout === 'pdf', onSelect: () => setLayout('pdf') },
		{ label: 'Open PDF in new tab', icon: 'external', disabled: !pdfUrl, onSelect: () => pdfUrl && window.open(pdfUrl, '_blank') },
		{ kind: 'separator' },
		{ label: 'Focus mode', icon: 'maximize', shortcut: 'Ctrl+Shift+M', checked: focusMode, onSelect: toggleFocusMode },
		{ label: 'Show file tree', icon: 'panel-left', shortcut: 'Ctrl+Shift+E', checked: sideOpen, onSelect: () => (sideOpen = !sideOpen) }
	]);

	const viewMenu = $derived<MenuItem[]>([
		...layoutItems,
		{ kind: 'separator' },
		{
			label: 'Theme',
			icon: isDark() ? 'moon' : 'sun',
			submenu: [
				{ label: 'System', checked: prefs.theme === 'system', onSelect: () => setTheme('system') },
				{ label: 'Light', checked: prefs.theme === 'light', onSelect: () => setTheme('light') },
				{ label: 'Dark', checked: prefs.theme === 'dark', onSelect: () => setTheme('dark') }
			]
		},
		{
			label: 'Editor theme',
			icon: 'pen-line',
			submenu: EDITOR_THEMES.map((et) => ({
				label: et.label,
				checked: prefs.editorTheme === et.id,
				onSelect: () => {
					prefs.editorTheme = et.id;
					savePrefs();
				}
			}))
		},
		{
			label: 'Dark PDF preview',
			icon: 'contrast',
			checked: prefs.pdfInvert,
			onSelect: () => {
				prefs.pdfInvert = !prefs.pdfInvert;
				savePrefs();
			}
		},
		{ label: 'Bad boxes in PDF', icon: 'alert-triangle', checked: prefs.badBoxes, onSelect: toggleBadBoxes },
		{ label: 'Live preview', icon: 'image', checked: prefs.livePreview, disabled: tools !== null && !tools.preview, onSelect: toggleLivePreview },
		{ kind: 'separator' },
		{ label: 'Present', icon: 'play', disabled: !pdfUrl, onSelect: () => (presenting = true) },
		{ label: 'Save page as PNG', icon: 'image', disabled: !pdfUrl, onSelect: () => void savePagePng() }
	]);

	const formatMenu = $derived<MenuItem[]>([
		{ label: 'Bold', icon: 'bold', shortcut: 'Ctrl+B', disabled: noEdit, onSelect: ed((v) => wrap(v, '\\textbf{', '}')) },
		{ label: 'Italics', icon: 'italic', shortcut: 'Ctrl+I', disabled: noEdit, onSelect: ed((v) => wrap(v, '\\textit{', '}')) },
		{ label: 'Bullet list', icon: 'list', disabled: noEdit, onSelect: ed((v) => insertList(v, 'itemize')) },
		{ label: 'Numbered list', icon: 'list-ordered', disabled: noEdit, onSelect: ed((v) => insertList(v, 'enumerate')) },
		{ label: 'Fonts', icon: 'bold', onSelect: () => (showFonts = true) },
		{ kind: 'separator' },
		{
			label: 'Paragraph styles',
			icon: 'heading',
			disabled: noEdit,
			submenu: [
				{ label: 'Normal', checked: heading === null, onSelect: ed((v) => setHeading(v, null)) },
				{ label: 'Chapter', checked: heading === 'chapter', onSelect: ed((v) => setHeading(v, 'chapter')) },
				{ label: 'Section', checked: heading === 'section', onSelect: ed((v) => setHeading(v, 'section')) },
				{ label: 'Subsection', checked: heading === 'subsection', onSelect: ed((v) => setHeading(v, 'subsection')) },
				{ label: 'Subsubsection', checked: heading === 'subsubsection', onSelect: ed((v) => setHeading(v, 'subsubsection')) },
				{ label: 'Paragraph', checked: heading === 'paragraph', onSelect: ed((v) => setHeading(v, 'paragraph')) }
			]
		}
	]);

	const helpMenu: MenuItem[] = [
		{ label: 'Keyboard shortcuts', icon: 'keyboard', onSelect: () => (showShortcuts = true) },
		{ label: 'LaTeX documentation', icon: 'external', onSelect: () => window.open('https://en.wikibooks.org/wiki/LaTeX', '_blank', 'noopener') }
	];

	const compileItems = $derived<MenuItem[]>([
		{
			label: 'Auto compile',
			hint: 'Recompile after you stop typing',
			checked: prefs.autoCompile,
			onSelect: () => {
				prefs.autoCompile = !prefs.autoCompile;
				savePrefs();
			}
		},
		{ kind: 'separator' },
		{ label: 'Stop compilation', icon: 'square', disabled: !buildBusy, onSelect: () => void cancelCurrentBuild() },
		{ label: 'Recompile from scratch', icon: 'refresh', disabled: buildBusy, onSelect: () => void compile(true) },
		{
			label: 'Draft mode',
			hint: 'Images as boxes, faster',
			checked: prefs.draftMode,
			onSelect: () => {
				prefs.draftMode = !prefs.draftMode;
				savePrefs();
			}
		},
		{ kind: 'separator' },
		{ label: `Main document: ${rootFile}`, icon: 'target', onSelect: () => (showSettings = true) }
	]);

	/** Everything the menus offer, plus files, sections and panels, for the command palette. */
	const paletteCommands = $derived.by<Command[]>(() => {
		const out: Command[] = [];
		const add = (group: string, items: MenuItem[], prefix = '') => {
			for (const it of items) {
				if (it.kind === 'separator' || it.kind === 'heading') continue;
				if (it.submenu) {
					add(group, it.submenu, `${prefix}${it.label} › `);
					continue;
				}
				if (it.disabled || !it.onSelect) continue;
				const label = `${prefix}${it.label}${it.checked === true ? ' ✓' : ''}`;
				out.push({ id: `${group}:${label}`, group, label, shortcut: it.shortcut, run: it.onSelect });
			}
		};
		add('File', fileMenu);
		add('Edit', editMenu);
		add('Insert', insertMenu);
		add('View', viewMenu);
		add('Format', formatMenu);
		add('Compile', compileItems);
		add('Help', helpMenu);
		out.push({ id: 'compile:now', group: 'Compile', label: 'Recompile', shortcut: 'Ctrl+Enter', run: () => void compile() });
		for (const [tab, label] of [
			['files', 'File tree'],
			['search', 'Search project'],
			['review', 'Review'],
			['chat', 'Chat'],
			['ai', 'AI assistant'],
			['versions', 'File history'],
			['builds', 'Compile history']
		] as [SideTab, string][]) {
			out.push({ id: `panel:${tab}`, group: 'Panel', label, run: () => openSide(tab) });
		}
		for (const p of filePaths) out.push({ id: `open:${p}`, group: 'Open', label: p, run: () => void openFile(p) });
		for (const o of outline) out.push({ id: `go:${o.line}`, group: 'Go to', label: o.title, run: () => editorView && gotoLine(editorView, o.line) });
		return out;
	});

	const zoomItems = $derived<MenuItem[]>([
		{ label: 'Fit to width', checked: pdfZoom === 'fit-width', onSelect: () => (pdfZoom = 'fit-width') },
		{ label: 'Fit to page', checked: pdfZoom === 'fit-page', onSelect: () => (pdfZoom = 'fit-page') },
		{ kind: 'separator' },
		...[0.5, 0.75, 1, 1.25, 1.5, 2].map((z) => ({ label: `${Math.round(z * 100)}%`, checked: pdfZoom === z, onSelect: () => (pdfZoom = z) }))
	]);

	const accountMenu: MenuItem[] = [
		{ kind: 'heading', label: email ?? 'Signed in' },
		{ label: 'All projects', icon: 'grid', onSelect: () => goto('/projects') },
		{ label: 'Account settings', icon: 'settings', onSelect: () => goto('/settings') },
		{ label: 'Sign out', icon: 'logout', onSelect: () => void logout() }
	];

	const wordStats = $derived(showWordCount && active ? countWords(active.content) : null);
	const statusLabel = $derived(
		!canWrite
			? 'View only'
			: collabOn
				? 'Live — changes sync instantly'
				: saving
				? 'Saving…'
				: dirtyPaths.length > 0
					? collabOn
						? 'Unsaved — Ctrl+S'
						: 'Unsaved'
					: 'All changes saved'
	);
	const showEditor = $derived(prefs.layout !== 'pdf');
	const showPdf = $derived(prefs.layout !== 'editor' && !focusMode);
	const showSide = $derived(sideOpen && !focusMode);

	onMount(() => {
		void init();
	});
</script>

<svelte:head>
	<title>{projectName} — ThoTeX</title>
</svelte:head>

<svelte:window onkeydown={onKeydown} onbeforeunload={onBeforeUnload} />

<input type="file" multiple class="sr-only" tabindex="-1" aria-hidden="true" bind:this={uploadInput} onchange={(e) => void onUploadPicked((e.currentTarget as HTMLInputElement).files)} />

<div class="ide" class:focus={focusMode}>
	<header class="topbar">
		<a href="/projects" class="brand" title="All projects" aria-label="Back to all projects">
			<span class="mark" aria-hidden="true">T</span>
		</a>
		<nav class="menubar" aria-label="Application menu">
			<Menu items={fileMenu} label="File" triggerClass="mb-btn" menubar={menubar('file')}>{#snippet trigger()}File{/snippet}</Menu>
			<Menu items={editMenu} label="Edit" triggerClass="mb-btn" menubar={menubar('edit')}>{#snippet trigger()}Edit{/snippet}</Menu>
			<Menu items={insertMenu} label="Insert" triggerClass="mb-btn" menubar={menubar('insert')}>{#snippet trigger()}Insert{/snippet}</Menu>
			<Menu items={viewMenu} label="View" triggerClass="mb-btn" menubar={menubar('view')}>{#snippet trigger()}View{/snippet}</Menu>
			<Menu items={formatMenu} label="Format" triggerClass="mb-btn" menubar={menubar('format')}>{#snippet trigger()}Format{/snippet}</Menu>
			<Menu items={helpMenu} label="Help" triggerClass="mb-btn" menubar={menubar('help')}>{#snippet trigger()}Help{/snippet}</Menu>
		</nav>
		<div class="title-wrap">
			<h1 class="project-title" title={projectName}>{projectName}</h1>
			<span class="save-state" class:unsaved={dirtyPaths.length > 0} aria-live="polite">{statusLabel}</span>
		</div>
		<div class="top-actions">
			<button
				class="btn ghost live-btn"
				class:on={collabOn}
				disabled={!activePath}
				aria-pressed={collabOn}
				aria-label={collabOn ? 'Stop live editing' : 'Start live editing'}
				title={collabOn ? 'Live: everyone sees edits as they are typed. Click to stop.' : 'Edit this file together in real time'}
				onclick={() => (collabOn ? void disableCollab() : enableCollab())}
			>
				<Icon name="radio" size={15} />
				<span class="hide-sm">{collabOn ? 'Live' : 'Live editing'}</span>
			</button>
			<button class="btn ghost claude-btn" class:on={prefs.agentOpen} aria-pressed={prefs.agentOpen} onclick={toggleAgent} title="Claude" aria-label="Claude">
				<Icon name="sparkle" size={15} /><span class="hide-sm">Claude</span>
				{#if claudeReviews.length}<span class="rail-badge" data-testid="claude-pending">{claudeReviews.length}</span>{/if}
			</button>
			<button class="btn primary share-btn" onclick={() => (showShare = true)} title="Share this project">
				<Icon name="users" size={15} /><span class="hide-sm">Share</span>
			</button>
			<span class="hide-sm">
				<Menu items={layoutItems} label="Layout options" triggerClass="btn ghost" align="end">
					{#snippet trigger()}<Icon name="layout" size={15} /><span>Layout</span>{/snippet}
				</Menu>
			</span>
			<span class="show-sm">
				<Menu items={mobileMenu} label="Menu" triggerClass="btn ghost" align="end">
					{#snippet trigger()}<Icon name="menu" size={17} />{/snippet}
				</Menu>
			</span>
			<Menu items={accountMenu} label="Account" triggerClass="avatar-btn" align="end">
				{#snippet trigger()}<span class="avatar" aria-hidden="true">{(email ?? '?').slice(0, 1).toUpperCase()}</span>{/snippet}
			</Menu>
		</div>
	</header>

	{#if filesError}
		<div class="fatal">
			<Icon name="alert-circle" size={28} />
			<h2>Couldn’t open this project</h2>
			<p>{filesError}</p>
			<div class="row">
				<button class="btn primary" onclick={() => void init()}>Retry</button>
				<a class="btn" href="/projects">All projects</a>
			</div>
		</div>
	{:else}
		<main
			class="workspace"
			style:--side-w={`${prefs.fileTreeWidth}px`}
			style:--pdf-w={`${prefs.pdfWidthPct}%`}
			data-mobile={mobileTab}
		>
			<nav class="rail" aria-label="Panels">
				<button class="rail-btn" class:active={showSide && sideTab === 'files'} aria-pressed={showSide && sideTab === 'files'} title="File tree" aria-label="File tree" onclick={() => openSide('files')}><Icon name="files" size={18} /></button>
				<button class="rail-btn" class:active={showSide && sideTab === 'search'} aria-pressed={showSide && sideTab === 'search'} title="Project search (Ctrl+Shift+F)" aria-label="Project search" onclick={() => openSide('search')}><Icon name="search" size={18} /></button>
				<button class="rail-btn" class:active={showSide && sideTab === 'review'} aria-pressed={showSide && sideTab === 'review'} title="Review (comments and tracked changes)" aria-label="Review" onclick={() => openSide('review')}>
					<Icon name="quote" size={18} />
					{#if openThreadCount + changes.length > 0}<span class="rail-badge">{openThreadCount + changes.length}</span>{/if}
				</button>
				<button class="rail-btn" class:active={showSide && sideTab === 'chat'} aria-pressed={showSide && sideTab === 'chat'} title="Chat" aria-label="Chat" onclick={() => openSide('chat')}>
					<Icon name="message" size={18} />
					{#if chatUnread > 0}<span class="rail-badge hot">{chatUnread}</span>{/if}
				</button>
				<button class="rail-btn" class:active={showSide && sideTab === 'ai'} aria-pressed={showSide && sideTab === 'ai'} title="AI assistant" aria-label="AI assistant" onclick={() => openSide('ai')}><Icon name="sparkle" size={18} /></button>
				<button class="rail-btn" class:active={showSide && sideTab === 'versions'} aria-pressed={showSide && sideTab === 'versions'} title="File history" aria-label="File history" onclick={() => openSide('versions')}><Icon name="history" size={18} /></button>
				<button class="rail-btn" class:active={showSide && sideTab === 'git'} aria-pressed={showSide && sideTab === 'git'} title={githubBehind ? 'Version control — new commits on GitHub' : 'Version control (git branches, clone, GitHub)'} aria-label={githubBehind ? 'Version control, new commits on GitHub' : 'Version control'} onclick={() => openSide('git')}>
					<Icon name="git-branch" size={18} />
					{#if githubBehind}<span class="rail-badge" data-testid="gh-behind">↓</span>{/if}
				</button>
				<button class="rail-btn" class:active={showSide && sideTab === 'builds'} aria-pressed={showSide && sideTab === 'builds'} title="Compile history" aria-label="Compile history" onclick={() => openSide('builds')}><Icon name="archive" size={18} /></button>
				<span class="rail-grow"></span>
				<button class="rail-btn" title="Keyboard shortcuts" aria-label="Keyboard shortcuts" onclick={() => (showShortcuts = true)}><Icon name="help" size={18} /></button>
				<button class="rail-btn" title="Project settings" aria-label="Project settings" onclick={() => (showSettings = true)}><Icon name="settings" size={18} /></button>
			</nav>

			{#if showSide}
				<aside class="side" aria-label="Side panel">
					{#if sideTab === 'files'}
						<div class="side-files">
							{#if filesLoading}
								<div class="skeleton">
									{#each [70, 55, 80, 45, 60] as w, i (i)}<span style:width={`${w}%`}></span>{/each}
								</div>
							{:else}
								<FileTree
									readOnly={!canWrite}
									files={filePaths}
									{activePath}
									dirtyPath={dirty && activePath ? activePath : null}
									{rootFile}
									onSelect={(p) => void openFile(p)}
									onDelete={(p) => (confirmDelete = p)}
									onNewFile={(dir) => (pathDialog = { mode: 'new', initial: dir ? `${dir}/` : '' })}
									onRename={(p) => (pathDialog = { mode: 'rename', source: p, initial: p })}
									onDuplicate={(p) => (pathDialog = { mode: 'duplicate', source: p, initial: p.replace(/(\.[^./]+)?$/, '-copy$1') })}
									onSetRoot={(p) => {
										setRoot(p);
										toast(`${p} is now the main document`, 'success');
									}}
									onUpload={() => uploadInput?.click()}
									onRenameFolder={(d) => (folderDialog = d)}
									onDeleteFolder={(d) => void removeFolder(d)}
									onCollapse={() => (sideOpen = false)}
								/>
							{/if}
						</div>
						<FileOutline items={outline} currentLine={cursorLine} onJump={(l) => editorView && gotoLine(editorView, l)} />
					{:else if sideTab === 'search'}
						<ProjectSearch files={textPaths} getContent={contentOf} onOpen={(p, l) => void openFile(p, l)} onClose={() => (sideTab = 'files')} />
					{:else if sideTab === 'versions'}
						<HistoryPanel
							{projectId}
							{activePath}
							selectedId={versionSel?.version.id ?? null}
							refreshKey={historyRefresh}
							onSelect={selectVersion}
							onClose={() => {
								versionSel = null;
								sideTab = 'files';
							}}
							{filePaths}
							onOpenFile={(p) => {
								versionSel = null;
								void openFile(p);
							}}
							{canWrite}
							beforeSync={flushEdits}
							onRestored={() => void afterExternalChange()}
							onVersionControl={() => {
								versionSel = null;
								showGitPanel();
							}}
						/>
					{:else if sideTab === 'git'}
						<VersionControl
							open={showSide && sideTab === 'git'}
							{projectId}
							{projectName}
							isOwner={myRole === 'owner'}
							{canWrite}
							onClose={() => (sideTab = 'files')}
							beforeSync={flushEdits}
							onChanged={() => void afterExternalChange()}
							onSessionError={sessionExpired}
							showGithub={githubTabNonce}
						/>
					{:else if sideTab === 'review'}
						<ReviewPanel
							{threads}
							{activePath}
							{canWrite}
							myUserId={me?.user_id ?? null}
							isOwner={myRole === 'owner'}
							draft={reviewDraft && reviewDraft.path === activePath ? reviewDraft : null}
							{activeThreadId}
							onCreate={submitComment}
							onCancelDraft={() => (reviewDraft = null)}
							onStartDraft={startComment}
							onReply={replyComment}
							onResolve={(id, r) => void resolveThread(id, r)}
							onDelete={(id) => void removeComment(id)}
							onFocusThread={focusThread}
							onClose={() => (sideTab = 'files')}
							{changes}
							{activeChangeId}
							color={(id) => userColor(id ?? '')}
							onAccept={acceptChanges}
							onReject={rejectChanges}
							onFocusChange={focusChange}
						/>
					{:else if sideTab === 'ai'}
						<AiAssistPanel
							{projectId}
							{canWrite}
							getSelection={aiSelection}
							onReplace={aiReplace}
							onInsert={aiInsert}
							onClose={() => (sideTab = 'files')}
							onSessionError={sessionExpired}
						/>
					{:else if sideTab === 'chat'}
						<ChatPanel messages={chat} myUserId={me?.user_id ?? null} loading={chatLoading} onSend={sendChat} onClose={() => (sideTab = 'files')} />
					{:else}
						<BuildHistory
							{history}
							{currentBuildId}
							busy={historyPdfBusy}
							onViewPdf={(h) => void viewHistoryPdf(h)}
							onViewLog={(h) => void viewHistoryLog(h)}
							onClose={() => (sideTab = 'files')}
						/>
					{/if}
				</aside>
				<!-- Focusable splitter (WAI-ARIA window splitter pattern): arrow keys resize. -->
				<!-- svelte-ignore a11y_no_noninteractive_tabindex, a11y_no_noninteractive_element_interactions -->
				<div
					class="resizer"
					role="separator"
					aria-orientation="vertical"
					aria-label="Resize side panel"
					aria-valuenow={prefs.fileTreeWidth}
					aria-valuemin={180}
					aria-valuemax={480}
					tabindex="0"
					onpointerdown={(e) => startDrag('side', e)}
					onkeydown={(e) => resizeKey('side', e)}
				></div>
			{/if}

			{#if showEditor}
				<section class="editor-pane" aria-label="Editor">
					<div class="tabs" role="toolbar" aria-label="Open files">
						{#each openTabs as tabPath (tabPath)}
							{@const b = buffers[tabPath]}
							<div class="tab" class:active={tabPath === activePath} role="presentation">
								<button aria-current={tabPath === activePath ? 'true' : undefined} class="tab-main" title={tabPath} onclick={() => void openFile(tabPath)}>
									<Icon name="file-text" size={13} />
									<span>{tabPath.split('/').pop()}</span>
								</button>
								{#if b && b.content !== b.saved}
									<span class="tab-dirty" aria-label="Unsaved changes"></span>
								{/if}
								<button class="tab-close" aria-label={`Close ${tabPath}`} onclick={() => closeTab(tabPath)}><Icon name="x" size={12} /></button>
							</div>
						{/each}
					</div>
					{#if !versionSel && !activeIsBinary}
						<EditorToolbar
							view={activePath ? editorView : null}
							{heading}
							disabled={!activePath || contentLoading || !canWrite}
							onComment={canWrite ? startComment : undefined}
							{suggesting}
							onToggleSuggesting={canWrite ? () => void toggleSuggesting() : undefined}
							visual={prefs.visualMode}
							onToggleVisual={(on) => {
								prefs.visualMode = on;
								savePrefs();
							}}
						/>
					{/if}
					{#if !canWrite}
						<p class="banner info"><Icon name="info" size={15} /> View only — you can read, compile, and chat. Ask the owner for edit access.</p>
					{/if}
					{#if collabError}
						<p class="banner error" role="alert"><Icon name="alert-circle" size={15} /> {collabError}</p>
					{/if}
					<div class="editor-wrap">
						{#if versionSel}
							<HistoryView
								{projectId}
								version={versionSel.version}
								previous={versionSel.previous}
								current={filePaths.includes(versionSel.version.path) ? versionCurrent : null}
								{canWrite}
								onRestore={(v) => void doRestore(v)}
								onLabel={(v, l) => void doLabel(v, l)}
								onClose={() => (versionSel = null)}
							/>
						{:else if contentLoading || collabSyncing || (filesLoading && !activePath)}
							<EditorSkeleton label={collabSyncing ? 'Connecting live editing…' : 'Loading…'} />
						{:else if activePath && activeIsBinary}
							{#key activePath}
								<BinaryPreview {projectId} path={activePath} size={files.find((f) => f.path === activePath)?.size} />
							{/key}
						{:else if activePath && active}
							{#key editorKey}
								<LatexEditor
									content={active.content}
									fileName={activePath}
									onChange={onEditorChange}
									onSave={() => void doSave()}
									onCompile={() => void compile()}
									{onCursor}
									{onViewReady}
									readOnly={!canWrite}
									{highlights}
									{onHighlightClick}
									spellLanguage={prefs.spellLanguage}
									visual={prefs.visualMode}
									refIndex={() => refIndex}
									{projectId}
									chktex={prefs.chktex && !!tools?.lint}
									extraExtensions={collabOn ? collabExtensions : []}
								/>
							{/key}
						{:else if !filesLoading}
							<div class="center empty-editor">
								<h2>No file open</h2>
								<p>Pick a file from the tree{canWrite ? ', or start a new one' : ''}.</p>
								<button hidden={!canWrite} class="btn primary" onclick={() => (pathDialog = { mode: 'new', initial: '' })}><Icon name="file-plus" /> New file</button>
							</div>
						{/if}
						{#if prefs.livePreview && activePath && /\.tex$/i.test(activePath)}
							<LivePreview
								{projectId}
								{rootFile}
								snippet={liveSnippet}
								getPreamble={rootPreamble}
								svgAvailable={!!tools?.svg}
								onClose={toggleLivePreview}
							/>
						{/if}
					</div>
					<footer class="statusbar">
						{#if activePath}
							<span>Ln {cursorLine}, Col {cursorCol}</span>
							<span class="dot-sep"></span>
							<span class="mono">{activePath}</span>
						{/if}
						<span class="grow"></span>
						{#if collabOn}<span class="live-ind"><span class="pulse"></span>Live</span>{/if}
						<span>{ENGINE_LABEL[projectSettings?.engine ?? 'xelatex']}</span>
					</footer>
				</section>
			{/if}

			{#if showEditor && showPdf}
				<!-- Focusable splitter (WAI-ARIA window splitter pattern): arrow keys resize. -->
				<!-- svelte-ignore a11y_no_noninteractive_tabindex, a11y_no_noninteractive_element_interactions -->
				<div
					class="resizer"
					role="separator"
					aria-orientation="vertical"
					aria-label="Resize PDF preview"
					aria-valuenow={prefs.pdfWidthPct}
					aria-valuemin={22}
					aria-valuemax={75}
					tabindex="0"
					onpointerdown={(e) => startDrag('pdf', e)}
					onkeydown={(e) => resizeKey('pdf', e)}
				></div>
			{/if}

			{#if showPdf}
				<section class="pdf-pane" class:solo={!showEditor} aria-label="PDF preview">
					<div class="pdf-toolbar">
						<div class="compile-split">
							<button class="compile-main" onclick={() => void compile()} disabled={buildBusy} title="Recompile (Ctrl+Enter)">
								{#if buildBusy}
									<span class="spin-sm" aria-hidden="true"></span> Compiling…
								{:else}
									<Icon name="refresh" size={15} /> Recompile
								{/if}
							</button>
							<Menu items={compileItems} label="Compile options" triggerClass="compile-caret" align="start">
								{#snippet trigger()}<Icon name="chevron-down" size={14} />{/snippet}
							</Menu>
						</div>
						{#if buildBusy}
							<button class="icon-btn" title="Stop compilation" aria-label="Stop compilation" onclick={() => void cancelCurrentBuild()}><Icon name="square" size={13} /></button>
						{/if}
						<button
							class="icon-btn logs-btn"
							class:active={showLogs}
							aria-pressed={showLogs}
							title="Logs and output files"
							aria-label="Logs and output files"
							onclick={() => (showLogs = !showLogs)}
						>
							<Icon name="outline" />
							{#if parsedLog.errors.length > 0}
								<span class="badge bad">{parsedLog.errors.length}</span>
							{:else if parsedLog.warnings.length > 0}
								<span class="badge warn">{parsedLog.warnings.length}</span>
							{/if}
						</button>
						<button class="icon-btn" title="Download PDF" aria-label="Download PDF" disabled={!pdfUrl} onclick={downloadPdf}><Icon name="download" /></button>
						<button
							class="icon-btn"
							title="Show cursor line in PDF (Ctrl+Shift+J) · double-click the PDF to go to the source"
							aria-label="Show cursor line in PDF"
							disabled={!pdfBuildId || !activePath || activeIsBinary}
							onclick={() => void syncToPdf()}><Icon name="arrow-left-right" /></button
						>
						<span class="grow"></span>
						{#if pdfUrl && !showLogs}
							<div class="pager hide-xs">
								<button class="icon-btn" aria-label="Previous page" disabled={pdfPage <= 1} onclick={() => pdfViewer?.goToPage(pdfPage - 1)}><Icon name="chevron-up" /></button>
								<button class="icon-btn" aria-label="Next page" disabled={pdfPage >= pdfPages} onclick={() => pdfViewer?.goToPage(pdfPage + 1)}><Icon name="chevron-down" /></button>
								<input
									class="page-input"
									aria-label="Current page"
									bind:value={pageInput}
									onkeydown={(e) => {
										if (e.key === 'Enter') pdfViewer?.goToPage(Number(pageInput) || 1);
									}}
									onblur={() => (pageInput = String(pdfPage))}
								/>
								<span class="of">/ {pdfPages}</span>
							</div>
							<button class="icon-btn hide-xs" aria-label="Zoom out" onclick={() => pdfViewer?.zoomOut()}><Icon name="zoom-out" /></button>
							<button class="icon-btn hide-xs" aria-label="Zoom in" onclick={() => pdfViewer?.zoomIn()}><Icon name="zoom-in" /></button>
							<Menu items={zoomItems} label="PDF zoom" triggerClass="btn ghost zoom-btn" align="end">
								{#snippet trigger()}{Math.round(pdfScale * 100)}%<Icon name="chevron-down" size={12} />{/snippet}
							</Menu>
							<button
								class="icon-btn"
								class:active={prefs.badBoxes}
								aria-pressed={prefs.badBoxes}
								title="Bad boxes"
								aria-label="Bad boxes"
								onclick={toggleBadBoxes}><Icon name="alert-triangle" />{#if prefs.badBoxes && badBoxes.length}<span class="bb-count">{badBoxes.length}</span>{/if}</button
							>
							<button
								class="icon-btn"
								class:active={prefs.pdfInvert}
								aria-pressed={prefs.pdfInvert}
								title="Dark PDF preview"
								aria-label="Dark PDF preview"
								onclick={() => {
									prefs.pdfInvert = !prefs.pdfInvert;
									savePrefs();
								}}><Icon name="contrast" /></button
							>
						{/if}
					</div>
					<div class="pdf-body">
						{#if showLogs}
							<LogsPanel
								build={logBuild ?? build}
								parsed={parsedLog}
								onJump={(f, l) => void jumpToSource(f, l)}
								onClose={() => (showLogs = false)}
								{aiEnabled}
								onExplain={() => explainBuild((logBuild ?? build)!.id, navigator.language || 'en')}
								onApplyFix={applyAiFix}
							/>
						{:else}
							<PdfViewer
								bind:this={pdfViewer}
								{pdfUrl}
								invert={prefs.pdfInvert}
								busy={buildBusy}
								bind:page={pdfPage}
								bind:pageCount={pdfPages}
								bind:zoom={pdfZoom}
								bind:scale={pdfScale}
								emptyMessage={`Press Recompile (Ctrl+Enter) to typeset ${rootFile}.`}
								onPdfDblClick={(pg, x, y) => void syncToSource(pg, x, y)}
								badBoxes={prefs.badBoxes ? badBoxes : []}
								onBadBoxClick={(b) => void jumpToSource(b.file, b.line)}
							/>
						{/if}
					</div>
					{#if pdfLabel && !showLogs}
						<span class="sr-only">Showing {pdfLabel}</span>
					{/if}
				</section>
			{/if}

			{#if (prefs.agentOpen && !focusMode) || agentMounted}
				{#if prefs.agentOpen && !focusMode}
					<!-- svelte-ignore a11y_no_noninteractive_tabindex, a11y_no_noninteractive_element_interactions -->
					<div
						class="resizer"
						role="separator"
						aria-orientation="vertical"
						aria-label="Resize Claude panel"
						aria-valuenow={prefs.agentWidth}
						aria-valuemin={300}
						aria-valuemax={720}
						tabindex="0"
						onpointerdown={(e) => startDrag('agent', e)}
						onkeydown={(e) => resizeKey('agent', e)}
					></div>
				{/if}
				<aside class="agent-pane" class:desk-off={!prefs.agentOpen || focusMode} style:width={`${prefs.agentWidth}px`} data-testid="agent-pane">
					<AgentPanel
						{projectId}
						context={agentContext}
						beforeSend={flushEdits}
						onJump={(p, l) => (filePaths.includes(p) ? void openFile(p, l) : toast(`No file ${p}`, 'error'))}
						onSelectParagraph={selectParagraph}
						onClose={toggleAgent}
						onSessionError={sessionExpired}
					/>
				</aside>
			{/if}
		</main>

		<nav class="mobile-tabs" aria-label="Project views">
			<button
				class:active={mobileTab === 'files'}
				onclick={() => {
					// Tapping the side tab again goes back to the file tree.
					if (mobileTab === 'files' && sideTab !== 'files') sideTab = 'files';
					showMobile('files');
				}}><Icon name={SIDE_ICON[sideTab]} /> {SIDE_LABEL[sideTab]}</button
			>
			<button class:active={mobileTab === 'editor'} onclick={() => showMobile('editor')}>
				<Icon name="edit" /> Editor{#if dirtyPaths.length > 0}<span class="mdot" aria-label="Unsaved changes"></span>{/if}
			</button>
			<button class:active={mobileTab === 'preview'} onclick={() => showMobile('preview')}>
				<Icon name="file-text" /> PDF{#if parsedLog.errors.length > 0}<span class="mdot bad"></span>{/if}
			</button>
			<button class:active={mobileTab === 'claude'} onclick={() => showMobile('claude')}>
				<Icon name="sparkle" /> Claude{#if claudeReviews.length}<span class="mdot"></span>{/if}
			</button>
		</nav>
	{/if}
</div>

<NewFileDialog
	open={pathDialog !== null}
	title={pathDialog?.mode === 'rename' ? 'Rename file' : pathDialog?.mode === 'duplicate' ? 'Duplicate file' : 'New file'}
	confirmLabel={pathDialog?.mode === 'rename' ? 'Rename' : pathDialog?.mode === 'duplicate' ? 'Duplicate' : 'Create'}
	initial={pathDialog?.initial ?? ''}
	existing={filePaths}
	onCreate={(p) => void onPathDialog(p)}
	onClose={() => (pathDialog = null)}
/>

<NewFileDialog
	open={folderDialog !== null}
	title="Rename folder"
	label="Folder path"
	confirmLabel="Rename"
	initial={folderDialog ?? ''}
	onCreate={(p) => {
		const d = folderDialog;
		folderDialog = null;
		if (d) void renameFolder(d, p);
	}}
	onClose={() => (folderDialog = null)}
/>

<Modal open={confirmDelete !== null} title="Delete file" onClose={() => (confirmDelete = null)} width="400px">
	<p class="confirm-text">Delete <strong class="mono">{confirmDelete}</strong>? This can’t be undone.</p>
	{#snippet footer()}
		<button class="btn" onclick={() => (confirmDelete = null)}>Cancel</button>
		<button class="btn danger" onclick={() => confirmDelete && void removeFile(confirmDelete)}>Delete</button>
	{/snippet}
</Modal>

<Modal open={showWordCount} title="Word count" onClose={() => (showWordCount = false)} width="360px">
	{#if wordStats}
		<p class="wc-file mono">{activePath}</p>
		<dl class="wc">
			<div><dt>Words in text</dt><dd>{wordStats.words.toLocaleString()}</dd></div>
			<div><dt>Headers</dt><dd>{wordStats.headers}</dd></div>
			<div><dt>Math inline</dt><dd>{wordStats.mathInline}</dd></div>
			<div><dt>Math display</dt><dd>{wordStats.mathDisplay}</dd></div>
		</dl>
		<p class="wc-note">Counted from the open file’s source; commands and math are excluded.</p>
	{/if}
</Modal>

<Modal open={conflict !== null} title="Someone else changed this file" onClose={() => (conflict = null)} width="460px">
	<p class="confirm-text">
		<strong class="mono">{conflict?.path}</strong> was saved by a collaborator after you opened it, so your changes were not saved over theirs.
	</p>
	<p class="confirm-text muted-note">Tip: turn on <strong>Go live</strong> to edit together in real time without conflicts. Every saved version stays in History.</p>
	{#snippet footer()}
		<button class="btn" onclick={() => void resolveConflict(false)}>Use their version</button>
		<button class="btn primary" onclick={() => void resolveConflict(true)}>Keep mine</button>
	{/snippet}
</Modal>

<ShareModal
	open={showShare}
	{projectId}
	{projectName}
	{myRole}
	myUserId={me?.user_id ?? null}
	onClose={() => (showShare = false)}
	onLeft={() => goto('/projects')}
/>

<SettingsModal
	open={showSettings}
	onClose={() => (showSettings = false)}
	{rootFile}
	{texFiles}
	onRootFile={setRoot}
	settings={projectSettings}
	onSettings={myRole === 'owner' ? (patch) => void changeProjectSettings(patch) : undefined}
/>
<ShortcutsModal open={showShortcuts} onClose={() => (showShortcuts = false)} />

<CommandPalette open={showPalette} commands={paletteCommands} onClose={() => (showPalette = false)} />

<ReferencesPanel open={showRefs} {bibFiles} onClose={() => (showRefs = false)} onAdd={addReferences} onSessionError={sessionExpired} />

<CompareDialog
	open={showCompare}
	{projectId}
	{rootFile}
	available={!!tools?.diff}
	onClose={() => (showCompare = false)}
	onSessionError={sessionExpired}
/>

<ExportDialog
	open={showExport}
	{projectId}
	{projectName}
	{rootFile}
	{tools}
	{pdfUrl}
	onClose={() => (showExport = false)}
	onSessionError={sessionExpired}
/>

<FontBrowser
	open={showFonts}
	engine={projectSettings?.engine ?? 'xelatex'}
	{canWrite}
	onClose={() => (showFonts = false)}
	onUse={(f) => void useMainFont(f)}
	onSessionError={sessionExpired}
/>

{#if presenting && pdfUrl}
	<Presentation {pdfUrl} startPage={pdfPage} onClose={() => (presenting = false)} />
{/if}

<LinkedFilesDialog
	open={showLinked}
	{projectId}
	{canWrite}
	onClose={() => (showLinked = false)}
	onChanged={() => void afterExternalChange()}
	onSessionError={sessionExpired}
/>


<ClaudeCodeDialog open={showClaude} onClose={() => (showClaude = false)} onChanged={() => bridge?.push()} />
<ClaudeReview review={claudeReviews[0] ?? null} queued={Math.max(0, claudeReviews.length - 1)} onDecide={(a, f) => void onClaudeDecide(a, f)} />

<GithubPanel
	open={showGithub}
	{projectId}
	{projectName}
	isOwner={myRole === 'owner'}
	{canWrite}
	onClose={() => (showGithub = false)}
	beforeSync={flushEdits}
	onPulled={() => void afterExternalChange()}
	onSessionError={sessionExpired}
/>

<style>
	.ide {
		height: 100vh;
		height: 100dvh;
		display: flex;
		flex-direction: column;
		background: var(--c-bg);
		overflow: hidden;
	}

	/* ---------- Top bar ---------- */
	.topbar {
		flex: none;
		display: flex;
		align-items: center;
		gap: var(--space-2);
		height: var(--topbar-h);
		padding: 0 var(--space-2) 0 0;
		background: var(--c-surface);
		border-bottom: 1px solid var(--c-border);
	}
	.brand {
		flex: none;
		display: grid;
		place-items: center;
		width: var(--rail-w);
		height: 100%;
		text-decoration: none;
	}
	.mark {
		display: grid;
		place-items: center;
		width: 28px;
		height: 28px;
		border-radius: 8px;
		background: var(--c-primary-solid);
		color: var(--c-primary-fg);
		font-family: var(--font-display);
		font-weight: 700;
		font-size: 17px;
		box-shadow: inset 0 -3px 0 var(--c-accent-solid);
	}
	.menubar {
		display: flex;
		align-items: center;
		gap: 0;
	}
	.menubar :global(.mb-btn) {
		height: 30px;
		padding: 0 10px;
		border: none;
		border-radius: var(--radius-md);
		background: none;
		font-size: 13px;
		font-weight: 500;
		color: var(--c-fg);
	}
	.menubar :global(.mb-btn:hover),
	.menubar :global(.mb-btn.open) {
		background: var(--c-raised);
	}
	.title-wrap {
		flex: 1;
		min-width: 0;
		display: flex;
		align-items: baseline;
		justify-content: center;
		gap: var(--space-3);
	}
	.project-title {
		margin: 0;
		font-size: 17px;
		font-weight: 600;
		white-space: nowrap;
		overflow: hidden;
		text-overflow: ellipsis;
	}
	.save-state {
		flex: none;
		font-size: 11.5px;
		color: var(--c-muted);
	}
	.save-state.unsaved {
		color: var(--c-warning);
	}
	.top-actions {
		display: flex;
		align-items: center;
		gap: var(--space-1);
	}
	.live-btn.on {
		background: var(--c-success-soft);
		border-color: var(--c-success);
		color: var(--c-success);
	}
	.top-actions :global(.avatar-btn) {
		padding: 0;
		border: none;
		background: none;
		border-radius: 50%;
		margin-left: var(--space-1);
	}
	.avatar {
		display: grid;
		place-items: center;
		width: 30px;
		height: 30px;
		border-radius: 50%;
		background: var(--c-accent-solid);
		color: var(--c-accent-fg);
		font-weight: 600;
		font-size: 13px;
	}

	/* ---------- Workspace ---------- */
	.workspace {
		flex: 1;
		min-height: 0;
		display: flex;
	}
	.rail {
		flex: none;
		width: var(--rail-w);
		display: flex;
		flex-direction: column;
		align-items: center;
		gap: 4px;
		padding: var(--space-2) 0;
		background: var(--c-surface);
		border-right: 1px solid var(--c-border);
	}
	.rail-btn {
		position: relative;
		display: grid;
		place-items: center;
		width: 36px;
		height: 36px;
		border: none;
		border-radius: var(--radius-md);
		background: none;
		color: var(--c-muted);
	}
	.rail-btn:hover {
		background: var(--c-raised);
		color: var(--c-fg);
	}
	.rail-btn.active {
		background: var(--c-primary-soft);
		color: var(--c-primary-text);
	}
	.rail-btn.active::before {
		content: '';
		position: absolute;
		left: -6px;
		top: 8px;
		bottom: 8px;
		width: 3px;
		border-radius: 0 3px 3px 0;
		background: var(--c-primary);
	}
	.rail-badge {
		position: absolute;
		top: 2px;
		right: 0;
		min-width: 15px;
		height: 15px;
		padding: 0 4px;
		border-radius: var(--radius-full);
		background: var(--c-accent-solid);
		color: var(--c-accent-fg);
		font-size: 9.5px;
		font-weight: 700;
		line-height: 15px;
		text-align: center;
	}
	.rail-badge.hot {
		background: var(--c-error);
		color: var(--c-bg);
	}
	.share-btn {
		height: 30px;
	}
	.claude-btn {
		position: relative;
		height: 30px;
	}
	.claude-btn.on {
		color: var(--c-primary-text);
	}
	.agent-pane {
		flex: none;
		min-width: 0;
		display: flex;
		flex-direction: column;
		border-left: 1px solid var(--c-border);
	}
	.agent-pane.desk-off {
		display: none;
	}
	.agent-pane > :global(*) {
		flex: 1;
	}
	.rail-grow {
		flex: 1;
	}
	.side {
		flex: none;
		width: var(--side-w);
		display: flex;
		flex-direction: column;
		min-height: 0;
		background: var(--c-panel);
	}
	.side-files {
		flex: 1 1 60%;
		min-height: 0;
		display: flex;
		flex-direction: column;
	}
	.skeleton {
		padding: var(--space-4) var(--space-3);
		display: flex;
		flex-direction: column;
		gap: var(--space-3);
	}
	.skeleton span {
		height: 10px;
		border-radius: 5px;
		background: var(--c-raised);
		animation: shimmer 1.2s ease-in-out infinite alternate;
	}
	@keyframes shimmer {
		to {
			opacity: 0.45;
		}
	}
	.resizer {
		flex: none;
		width: 5px;
		cursor: col-resize;
		background: var(--c-border);
		border-left: 2px solid var(--c-bg);
		border-right: 2px solid var(--c-bg);
		box-sizing: content-box;
		margin: 0 -2px;
		z-index: 1;
		touch-action: none;
	}
	.resizer:hover,
	.resizer:focus-visible {
		background: var(--c-primary);
		outline: none;
	}

	/* ---------- Editor pane ---------- */
	.editor-pane {
		flex: 1;
		min-width: 0;
		display: flex;
		flex-direction: column;
		background: var(--c-panel);
	}
	.tabs {
		flex: none;
		display: flex;
		align-items: flex-end;
		height: 36px;
		padding: 0 var(--space-1);
		gap: 2px;
		background: var(--c-surface);
		border-bottom: 1px solid var(--c-border);
		overflow-x: auto;
		scrollbar-width: none;
	}
	.tab {
		position: relative;
		display: flex;
		align-items: center;
		height: 30px;
		max-width: 200px;
		padding-right: 4px;
		border: 1px solid transparent;
		border-bottom: none;
		border-radius: var(--radius-md) var(--radius-md) 0 0;
		color: var(--c-muted);
	}
	.tab:hover {
		color: var(--c-fg);
	}
	.tab.active {
		background: var(--c-panel);
		border-color: var(--c-border);
		color: var(--c-fg);
		margin-bottom: -1px;
		height: 31px;
	}
	.tab.active::before {
		content: '';
		position: absolute;
		left: 8px;
		right: 8px;
		top: -1px;
		height: 2px;
		border-radius: 2px;
		background: var(--c-accent);
	}
	.tab-main {
		display: flex;
		align-items: center;
		gap: 6px;
		min-width: 0;
		height: 100%;
		padding: 0 4px 0 10px;
		border: none;
		background: none;
		font-size: 12.5px;
		font-weight: 500;
		color: inherit;
	}
	.tab-main span {
		overflow: hidden;
		text-overflow: ellipsis;
		white-space: nowrap;
	}
	.tab-dirty {
		width: 7px;
		height: 7px;
		margin: 0 2px;
		border-radius: 50%;
		background: var(--c-warning);
	}
	.tab-close {
		display: grid;
		place-items: center;
		width: 20px;
		height: 20px;
		padding: 0;
		border: none;
		border-radius: var(--radius-sm);
		background: none;
		color: var(--c-muted);
	}
	.tab-close:hover {
		background: var(--c-raised);
		color: var(--c-fg);
	}
	.banner {
		display: flex;
		align-items: center;
		gap: var(--space-2);
		margin: 0;
		padding: var(--space-2) var(--space-3);
		font-size: 12.5px;
	}
	.banner.info {
		background: var(--c-info-soft);
		color: var(--c-info);
	}
	.banner.error {
		background: var(--c-error-soft);
		color: var(--c-error);
	}
	.editor-wrap {
		flex: 1;
		min-height: 0;
		position: relative;
	}
	.bb-count {
		font-size: 10.5px;
		margin-left: 2px;
		color: var(--c-error);
		font-variant-numeric: tabular-nums;
	}
	.center {
		height: 100%;
		display: flex;
		flex-direction: column;
		align-items: center;
		justify-content: center;
		gap: var(--space-3);
		padding: var(--space-6);
		text-align: center;
	}
	.muted {
		color: var(--c-muted);
	}
	.empty-editor h2 {
		margin: 0;
		font-size: 1.6rem;
	}
	.empty-editor p {
		margin: 0;
		color: var(--c-muted);
	}
	.statusbar {
		flex: none;
		display: flex;
		align-items: center;
		gap: var(--space-3);
		height: 26px;
		padding: 0 var(--space-3);
		border-top: 1px solid var(--c-border);
		background: var(--c-surface);
		font-size: 11.5px;
		color: var(--c-muted);
		white-space: nowrap;
		overflow: hidden;
	}
	.statusbar .mono {
		overflow: hidden;
		text-overflow: ellipsis;
	}
	.dot-sep {
		width: 3px;
		height: 3px;
		border-radius: 50%;
		background: var(--c-border-strong);
	}
	.grow {
		flex: 1;
	}
	.live-ind {
		display: inline-flex;
		align-items: center;
		gap: 6px;
		color: var(--c-success);
		font-weight: 600;
	}
	.pulse {
		width: 7px;
		height: 7px;
		border-radius: 50%;
		background: var(--c-success);
		animation: pulse 1.6s ease-in-out infinite;
	}
	@keyframes pulse {
		50% {
			opacity: 0.35;
		}
	}

	/* ---------- PDF pane ---------- */
	.pdf-pane {
		flex: none;
		width: var(--pdf-w);
		min-width: 0;
		display: flex;
		flex-direction: column;
		background: var(--c-pdf-bg);
	}
	.pdf-pane.solo {
		flex: 1;
		width: auto;
	}
	.pdf-toolbar {
		flex: none;
		display: flex;
		align-items: center;
		gap: 2px;
		height: var(--toolbar-h);
		padding: 0 var(--space-2);
		background: var(--c-surface);
		border-bottom: 1px solid var(--c-border);
		white-space: nowrap;
	}
	.compile-split {
		display: inline-flex;
		margin-right: var(--space-1);
		border-radius: var(--radius-md);
		box-shadow: var(--shadow-sm);
	}
	.compile-main {
		display: inline-flex;
		align-items: center;
		gap: 6px;
		height: 30px;
		padding: 0 var(--space-3);
		border: none;
		border-radius: var(--radius-md) 0 0 var(--radius-md);
		background: var(--c-primary-solid);
		color: var(--c-primary-fg);
		font-weight: 600;
		font-size: 13px;
	}
	.compile-main:not(:disabled):hover {
		background: var(--c-primary-hover);
	}
	.compile-main:disabled {
		opacity: 0.85;
	}
	.compile-split :global(.compile-caret) {
		display: grid;
		place-items: center;
		width: 26px;
		height: 30px;
		padding: 0;
		border: none;
		border-left: 1px solid color-mix(in oklch, var(--c-primary-fg) 30%, transparent);
		border-radius: 0 var(--radius-md) var(--radius-md) 0;
		background: var(--c-primary-solid);
		color: var(--c-primary-fg);
	}
	.compile-split :global(.compile-caret:hover),
	.compile-split :global(.compile-caret.open) {
		background: var(--c-primary-hover);
	}
	.spin-sm {
		width: 13px;
		height: 13px;
		border-radius: 50%;
		border: 2px solid color-mix(in oklch, var(--c-primary-fg) 35%, transparent);
		border-top-color: var(--c-primary-fg);
		animation: spin 0.8s linear infinite;
	}
	@keyframes spin {
		to {
			transform: rotate(360deg);
		}
	}
	.logs-btn {
		position: relative;
	}
	.badge {
		position: absolute;
		top: 0;
		right: -2px;
		min-width: 16px;
		height: 16px;
		padding: 0 4px;
		border-radius: var(--radius-full);
		font-size: 10px;
		font-weight: 700;
		line-height: 16px;
		text-align: center;
	}
	.badge.bad {
		background: var(--c-error);
		color: var(--c-bg);
	}
	.badge.warn {
		background: var(--c-warning);
		color: var(--c-bg);
	}
	.pager {
		display: flex;
		align-items: center;
		gap: 2px;
		margin-right: var(--space-1);
	}
	.page-input {
		width: 38px;
		height: 26px;
		padding: 0 4px;
		border: 1px solid var(--c-border-strong);
		border-radius: var(--radius-sm);
		background: var(--c-panel);
		text-align: center;
		font-size: 12px;
	}
	.of {
		font-size: 12px;
		color: var(--c-muted);
		margin: 0 4px;
	}
	.pdf-toolbar :global(.zoom-btn) {
		height: 28px;
		padding: 0 6px;
		gap: 2px;
		font-size: 12px;
		min-width: 62px;
	}
	.pdf-body {
		flex: 1;
		min-height: 0;
	}
	.spinner {
		width: 22px;
		height: 22px;
		border-radius: 50%;
		border: 3px solid var(--c-border);
		border-top-color: var(--c-primary);
		animation: spin 0.8s linear infinite;
	}

	/* ---------- Fatal / dialogs ---------- */
	.fatal {
		flex: 1;
		display: flex;
		flex-direction: column;
		align-items: center;
		justify-content: center;
		gap: var(--space-2);
		padding: var(--space-6);
		text-align: center;
		color: var(--c-muted);
	}
	.fatal h2 {
		margin: 0;
		color: var(--c-fg);
		font-size: 1.6rem;
	}
	.fatal .row {
		display: flex;
		gap: var(--space-2);
		margin-top: var(--space-2);
	}
	.confirm-text {
		margin: 0;
	}
	.muted-note {
		margin-top: var(--space-3);
		font-size: 12.5px;
		color: var(--c-muted);
	}
	.wc-file {
		margin: 0 0 var(--space-3);
		font-size: 12px;
		color: var(--c-muted);
	}
	.wc {
		margin: 0;
		display: grid;
		grid-template-columns: 1fr 1fr;
		gap: var(--space-3);
	}
	.wc div {
		padding: var(--space-3);
		border: 1px solid var(--c-border);
		border-radius: var(--radius-md);
		background: var(--c-surface);
	}
	.wc dt {
		font-size: 12px;
		color: var(--c-muted);
	}
	.wc dd {
		margin: 0;
		font-family: var(--font-display);
		font-size: 1.6rem;
		font-weight: 600;
	}
	.wc-note {
		margin: var(--space-3) 0 0;
		font-size: 12px;
		color: var(--c-muted);
	}

	/* ---------- Mobile ---------- */
	.mobile-tabs {
		display: none;
	}
	@media (max-width: 1100px) {
		.menubar :global(.mb-btn) {
			padding: 0 7px;
		}
		.save-state {
			display: none;
		}
	}
	.show-sm {
		display: none;
	}
	@media (max-width: 900px) {
		.show-sm {
			display: contents;
		}
		.menubar,
		.rail,
		.resizer,
		.hide-sm {
			display: none;
		}
		.title-wrap {
			justify-content: flex-start;
		}
		.workspace .side,
		.workspace .editor-pane,
		.workspace .pdf-pane {
			display: none;
			width: auto;
			flex: 1;
		}
		.workspace[data-mobile='files'] .side,
		.workspace[data-mobile='editor'] .editor-pane,
		.workspace[data-mobile='preview'] .pdf-pane {
			display: flex;
		}
		.workspace .agent-pane {
			display: none;
		}
		.workspace[data-mobile='claude'] .agent-pane {
			display: flex;
			flex: 1;
			width: auto !important;
			border-left: 0;
		}
		.mobile-tabs {
			flex: none;
			display: flex;
			gap: var(--space-1);
			padding: var(--space-1) var(--space-2) calc(var(--space-1) + env(safe-area-inset-bottom));
			background: var(--c-surface);
			border-top: 1px solid var(--c-border);
		}
		.mobile-tabs button {
			flex: 1;
			display: inline-flex;
			align-items: center;
			justify-content: center;
			gap: 6px;
			height: 44px;
			border: none;
			border-radius: var(--radius-md);
			background: none;
			color: var(--c-muted);
			font-weight: 600;
		}
		.mobile-tabs button.active {
			background: var(--c-primary-soft);
			color: var(--c-primary-text);
		}
		.mdot {
			width: 7px;
			height: 7px;
			border-radius: 50%;
			background: var(--c-warning);
		}
		.mdot.bad {
			background: var(--c-error);
		}
	}
	@media (max-width: 480px) {
		.hide-xs {
			display: none;
		}
	}
</style>
