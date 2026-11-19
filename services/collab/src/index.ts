// ThoTeX collaboration service (Phase 1).
// Hocuspocus/Yjs server on 127.0.0.1:1234, authenticated against the ThoTeX
// sessions table, documents seeded from and persisted to the files table.
//
// Document naming: "<projectId>:<path>"  (e.g. "a1b2c3…:main.tex").
// Canonical Yjs structure: a single shared Y.Text named "content".
// onStoreDocument upserts files(project_id, path, content) — the snapshot
// contract the compiler worker reads — and the file's tracked changes
// (Y.Map "suggestions", see suggestions.ts) in the same transaction.

import { createHash } from 'node:crypto';
import { existsSync, readFileSync } from 'node:fs';
import { homedir } from 'node:os';
import { Server, type Document } from '@hocuspocus/server';
import { Pool } from 'pg';
import * as Y from 'yjs';
import { merge3, spanEdit, undouble } from './merge.js';
import { SUGGESTIONS_MAP, loadSuggestions, storeSuggestions } from './suggestions.js';

const HOST = process.env.COLLAB_HOST ?? '127.0.0.1';
const PORT = Number(process.env.COLLAB_PORT ?? 1234);

// Yjs shared-type contract: the whole .tex source lives in one Y.Text.
export const COLLAB_TEXT_NAME = 'content';

// Limits (documented; see docs/COLLABORATION_ARCHITECTURE.md).
const MAX_CONTENT_CHARS = 2_000_000; // ~2MB per file — reject larger on store
const MAX_WS_PAYLOAD = 1_000_000; // 1MB per WebSocket frame
const WS_IDLE_TIMEOUT_MS = 60_000; // drop silent connections
const STORE_DEBOUNCE_MS = 2_000; // coalesce rapid edits before PG write
const STORE_MAX_DEBOUNCE_MS = 10_000; // but never delay a write beyond this
const ROLE_CACHE_MS = 1_000; // how stale a re-checked role may be
const EXTERNAL_SYNC_MS = 5_000; // how often loaded docs pick up API writes
// Hocuspocus "Reset Connection" close code (@hocuspocus/common): clients reconnect.
const RESET_CONNECTION_CODE = 4205;

// ---- config ----
/**
 * Give `sslmode` its libpq meaning, like the Rust API (sqlx): `require` =
 * encrypted without certificate verification. node-pg 8 otherwise treats
 * `require` as `verify-full`, which rejects managed-Postgres CAs (Aiven:
 * SELF_SIGNED_CERT_IN_CHAIN) and made every collab login fail.
 * Use `sslmode=verify-full&sslrootcert=<ca file>` to verify the server.
 */
export function libpqCompat(url: string): string {
  if (!/[?&]sslmode=/.test(url) || /[?&]uselibpqcompat=/.test(url)) return url;
  return `${url}${url.includes('?') ? '&' : '?'}uselibpqcompat=true`;
}

function loadPgConfig(): { connectionString?: string } {
  if (process.env.DATABASE_URL) return { connectionString: libpqCompat(process.env.DATABASE_URL) };
  const p = `${homedir()}/.config/thotex/pg.env`;
  if (existsSync(p)) {
    const cfg: Record<string, string> = {};
    for (const line of readFileSync(p, 'utf8').split('\n')) {
      const m = line.match(/^\s*([A-Za-z_][A-Za-z0-9_]*)=(.*)\s*$/);
      if (m) cfg[m[1]] = m[2].replace(/^['"]|['"]$/g, '');
    }
    if (cfg.PGUSER && cfg.PGPASSWORD && cfg.PGHOST && cfg.PGPORT && cfg.PGDATABASE) {
      const user = encodeURIComponent(cfg.PGUSER);
      const pass = encodeURIComponent(cfg.PGPASSWORD);
      return {
        connectionString: `postgres://${user}:${pass}@${cfg.PGHOST}:${cfg.PGPORT}/${cfg.PGDATABASE}`,
      };
    }
  }
  return {};
}

// Idle connections stay open: a new TLS connection to the managed database
// takes seconds, and every editor that opens a file waits for it.
const pool = new Pool({ ...loadPgConfig(), max: 5, idleTimeoutMillis: 300_000, keepAlive: true });
// A connection the database closes while idle must not take the server down.
pool.on('error', (e) => console.error('[db] idle connection error:', e.message));

// ---- document name parsing & path safety ----
const UUID_RE =
  /^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/i;

export function parseDocumentName(documentName: string): { projectId: string; path: string } {
  const idx = documentName.indexOf(':');
  if (idx <= 0) throw new Error('invalid document name');
  const projectId = documentName.slice(0, idx);
  const path = documentName.slice(idx + 1);
  if (!UUID_RE.test(projectId)) throw new Error('invalid project id');
  assertSafePath(path);
  return { projectId, path };
}

export function assertSafePath(path: string): void {
  if (!path || path.length === 0 || path.length > 512) throw new Error('invalid path');
  if (path.startsWith('/')) throw new Error('path must be relative');
  if (path.includes('\0')) throw new Error('invalid path');
  for (const seg of path.split('/')) {
    if (seg === '' || seg === '.' || seg === '..') throw new Error('path traversal rejected');
  }
}

// ---- auth ----
interface AuthContext {
  userId: string;
  projectId: string;
  path: string;
  role: 'owner' | 'editor' | 'viewer';
}

async function authenticate(token: string | undefined, documentName: string): Promise<AuthContext> {
  if (!token) throw new Error('missing token');
  const { projectId, path } = parseDocumentName(documentName); // forged docName dies here
  const tokenHash = createHash('sha256').update(token).digest('hex');
  // One round trip (each is ~0.3 s to a remote database): session, role, file.
  const s = await pool.query<{ user_id: string; role: string | null; file_ok: boolean }>(
    `select s.user_id,
            case when p.owner_id = s.user_id then 'owner' else m.role end as role,
            exists (select 1 from files f where f.project_id = $2 and f.path = $3) as file_ok
     from sessions s
     left join projects p on p.id = $2
     left join project_members m on m.project_id = $2 and m.user_id = s.user_id
     where s.token_hash = $1 and s.expires_at > now()`,
    [tokenHash, projectId, path],
  );
  if (s.rowCount === 0) throw new Error('invalid or expired session');
  const { user_id: userId, role, file_ok } = s.rows[0];
  if (role !== 'owner' && role !== 'editor' && role !== 'viewer') {
    throw new Error('not authorized for this project');
  }
  // Never open (and later re-create) a file that does not exist: it was
  // renamed or deleted.
  if (!file_ok) throw new Error('file not found');
  // The first messages re-check access: answer them from this.
  roleCache.set(`${projectId}:${userId}`, { role, at: Date.now() });
  return { userId, projectId, path, role };
}

/** Owner, or a member via project_members (viewer connections are read-only). */
async function queryRole(projectId: string, userId: string): Promise<string | null> {
  const p = await pool.query<{ role: string | null }>(
    `select case when p.owner_id = $2 then 'owner' else m.role end as role
     from projects p
     left join project_members m on m.project_id = p.id and m.user_id = $2
     where p.id = $1`,
    [projectId, userId],
  );
  return p.rows[0]?.role ?? null;
}

// Access is re-checked on every inbound message (cached briefly), so a
// member who is removed or demoted cannot keep editing over a connection
// that was authenticated earlier.
const roleCache = new Map<string, { role: string | null; at: number }>();
async function currentRole(projectId: string, userId: string): Promise<string | null> {
  const key = `${projectId}:${userId}`;
  const hit = roleCache.get(key);
  if (hit && Date.now() - hit.at < ROLE_CACHE_MS) return hit.role;
  const role = await queryRole(projectId, userId);
  roleCache.set(key, { role, at: Date.now() });
  if (roleCache.size > 10_000) roleCache.clear();
  return role;
}

// ---- persistence ----
// What each loaded document was last loaded from / stored as. A files row
// whose updated_at differs was written outside the live session (API save,
// restore): it is three-way merged into the live document, never overwritten.
interface Base {
  content: string;
  updatedAt: string;
}
const bases = new Map<string, Base>();
/** Documents seeded from the files table, with the seed, until their first store. */
const seeded = new Map<string, string>();

/** Replace the shared text with `text` as one minimal edit (broadcast to clients). */
function applyText(document: Document, text: string): void {
  const ytext = document.getText(COLLAB_TEXT_NAME);
  const e = spanEdit(ytext.toString(), text);
  if (!e) return;
  document.transact(() => {
    if (e.remove > 0) ytext.delete(e.index, e.remove);
    if (e.insert) ytext.insert(e.index, e.insert);
  }, 'thotex-merge');
}

/** The file and its stored Yjs state in one round trip (without the state before migration 018). */
async function loadFileWithState(projectId: string, path: string): Promise<{ row: (Base & { id: string }) | null; state: Uint8Array | null }> {
  try {
    const r = await pool.query<{ id: string; content: string; u: string; state: Buffer | null }>(
      `select f.id, f.content, f.updated_at::text as u, cs.state
       from files f left join collab_states cs on cs.file_id = f.id
       where f.project_id = $1 and f.path = $2`,
      [projectId, path],
    );
    if (r.rowCount === 0) return { row: null, state: null };
    const x = r.rows[0];
    return { row: { id: x.id, content: x.content, updatedAt: x.u }, state: x.state ? new Uint8Array(x.state) : null };
  } catch (e) {
    console.error('[seed] state not loaded:', e instanceof Error ? e.message : e);
    return { row: await loadFileRow(projectId, path), state: null };
  }
}

async function loadFileRow(projectId: string, path: string): Promise<(Base & { id: string }) | null> {
  const r = await pool.query<{ id: string; content: string; u: string }>(
    'select id, content, updated_at::text as u from files where project_id = $1 and path = $2',
    [projectId, path],
  );
  return r.rowCount === 0 ? null : { id: r.rows[0].id, content: r.rows[0].content, updatedAt: r.rows[0].u };
}

/** Store the document's Yjs state inside the caller's transaction; never blocks saving the text. */
async function persistState(client: import('pg').PoolClient, document: Document, fileId: string): Promise<void> {
  await client.query('savepoint state');
  try {
    await client.query(
      `insert into collab_states (file_id, state, updated_at) values ($1, $2, now())
       on conflict (file_id) do update set state = excluded.state, updated_at = now()`,
      [fileId, Buffer.from(Y.encodeStateAsUpdate(document))],
    );
    await client.query('release savepoint state');
  } catch (e) {
    await client.query('rollback to savepoint state').catch(() => {});
    console.error('[store] state not saved:', e instanceof Error ? e.message : e);
  }
}

/**
 * Persist the live document. Never inserts: if the row is gone the file was
 * renamed or deleted, and the live session is closed instead of re-creating
 * it. If the row changed since we last loaded/stored it, that change is
 * merged into the live document first.
 */
async function storeDocument(documentName: string, document: Document, userId: string | null): Promise<void> {
  const { projectId, path } = parseDocumentName(documentName);
  const client = await pool.connect();
  try {
    await client.query('begin');
    if (userId) await client.query(`select set_config('thotex.user_id', $1, true)`, [userId]);
    const r = await client.query<{ id: string; content: string; u: string }>(
      'select id, content, updated_at::text as u from files where project_id = $1 and path = $2 for update',
      [projectId, path],
    );
    if (r.rowCount === 0) {
      await client.query('rollback');
      bases.delete(documentName);
      console.log(`[store] ${documentName}: file no longer exists; closing live session`);
      server.hocuspocus.closeConnections(documentName);
      return;
    }
    let content = document.getText(COLLAB_TEXT_NAME).toString();
    const seed = seeded.get(documentName);
    if (seed !== undefined) {
      seeded.delete(documentName);
      const single = undouble(seed, content);
      if (single !== null) {
        console.log(`[store] ${documentName}: a browser's old copy doubled the text; kept one (${single.length} chars)`);
        applyText(document, single);
        content = single;
      }
    }
    const base = bases.get(documentName);
    if (base && r.rows[0].u !== base.updatedAt) {
      const merged = merge3(base.content, content, r.rows[0].content);
      console.log(`[store] ${documentName}: merged an external change`);
      applyText(document, merged);
      content = merged;
    }
    if (content.length > MAX_CONTENT_CHARS) {
      throw new Error(`document too large (${content.length} chars, max ${MAX_CONTENT_CHARS})`);
    }
    if (content === r.rows[0].content) {
      await persistSuggestions(client, document, projectId, r.rows[0].id, content);
      await persistState(client, document, r.rows[0].id);
      await client.query('commit');
      bases.set(documentName, { content, updatedAt: r.rows[0].u });
      return;
    }
    const w = await client.query<{ u: string }>(
      `update files set content = $3, updated_at = now()
       where project_id = $1 and path = $2 returning updated_at::text as u`,
      [projectId, path, content],
    );
    await persistSuggestions(client, document, projectId, r.rows[0].id, content);
    await persistState(client, document, r.rows[0].id);
    await client.query('commit');
    bases.set(documentName, { content, updatedAt: w.rows[0].u });
  } catch (e) {
    await client.query('rollback').catch(() => {});
    throw e;
  } finally {
    client.release();
  }
}

/**
 * Write the live suggestions inside the caller's transaction. A failure
 * (e.g. the table is missing before migration 007) never blocks saving the
 * text: it is rolled back to a savepoint and logged.
 */
async function persistSuggestions(
  client: import('pg').PoolClient,
  document: Document,
  projectId: string,
  fileId: string,
  content: string,
): Promise<void> {
  await client.query('savepoint suggestions');
  try {
    await storeSuggestions(client, document, projectId, fileId, content);
    await client.query('release savepoint suggestions');
  } catch (e) {
    await client.query('rollback to savepoint suggestions').catch(() => {});
    console.error('[store] suggestions not saved:', e instanceof Error ? e.message : e);
  }
}

/** Pull writes made outside the live session into loaded documents. */
let syncing = false;
async function syncExternalChanges(): Promise<void> {
  if (syncing) return;
  syncing = true;
  try {
    for (const [name, document] of server.hocuspocus.documents) {
      const base = bases.get(name);
      if (!base) continue;
      const { projectId, path } = parseDocumentName(name);
      const row = await loadFileRow(projectId, path);
      if (!row) {
        bases.delete(name);
        console.log(`[sync] ${name}: file no longer exists; closing live session`);
        server.hocuspocus.closeConnections(name);
        continue;
      }
      if (row.updatedAt === bases.get(name)?.updatedAt) continue;
      const ours = document.getText(COLLAB_TEXT_NAME).toString();
      const merged = merge3(base.content, ours, row.content);
      bases.set(name, row);
      if (merged !== ours) {
        console.log(`[sync] ${name}: applied an external change`);
        applyText(document, merged);
      }
    }
  } catch (e) {
    console.error('[sync] failed:', e instanceof Error ? e.message : e);
  } finally {
    syncing = false;
  }
}

// ---- server ----
const server = new Server({
  address: HOST,
  port: PORT,
  timeout: WS_IDLE_TIMEOUT_MS,
  debounce: STORE_DEBOUNCE_MS,
  maxDebounce: STORE_MAX_DEBOUNCE_MS,
  websocketOptions: { maxPayload: MAX_WS_PAYLOAD },

  async onAuthenticate({ token, documentName, connectionConfig }) {
    // Throwing rejects the connection (client gets permission-denied).
    // Returning an object merges it into the connection context.
    let ctx: AuthContext;
    try {
      ctx = await authenticate(token || undefined, documentName);
    } catch (e) {
      // The client only ever sees "permission-denied"; log the real cause
      // (e.g. a database connection error) for operators.
      console.error(`[auth fail] doc=${documentName}: ${e instanceof Error ? e.message : String(e)}`);
      throw e;
    }
    if (ctx.role === 'viewer') connectionConfig.readOnly = true;
    console.log(`[auth ok] user=${ctx.userId} role=${ctx.role} doc=${documentName}`);
    return ctx;
  },

  async onLoadDocument({ document, documentName, context }) {
    const ctx = context as AuthContext;
    const ytext = document.getText(COLLAB_TEXT_NAME);
    const { row, state } = await loadFileWithState(ctx.projectId, ctx.path);
    if (row && state) {
      // The same document as before a restart: browsers that kept it sync
      // into it instead of adding their copy next to a new one.
      Y.applyUpdate(document, state);
      if (ytext.toString() !== row.content) {
        // Written outside live editing since (API, git): one minimal edit,
        // and the tracked changes are placed again from the table below.
        const map = document.getMap(SUGGESTIONS_MAP);
        document.transact(() => {
          for (const k of [...map.keys()]) map.delete(k);
        }, 'thotex-merge');
        applyText(document, row.content);
        console.log(`[seed] ${documentName} <- state, then the newer file`);
      } else {
        console.log(`[seed] ${documentName} <- state (${row.content.length} chars)`);
      }
    } else if (ytext.length === 0 && row && row.content.length > 0) {
      // Fresh document: seed from the files table once.
      ytext.insert(0, row.content);
      seeded.set(documentName, row.content);
      console.log(`[seed] ${documentName} <- files (${row.content.length} chars)`);
    }
    if (row) bases.set(documentName, { content: ytext.toString(), updatedAt: row.updatedAt });
    const client = await pool.connect();
    try {
      const n = await loadSuggestions(client, document, ctx.projectId, ctx.path);
      if (n > 0) console.log(`[seed] ${documentName} <- ${n} suggestion(s)`);
    } catch (e) {
      console.error(`[seed] ${documentName}: suggestions not loaded:`, e instanceof Error ? e.message : e);
    } finally {
      client.release();
    }
  },

  async beforeHandleMessage({ context, documentName, connection }) {
    const ctx = context as AuthContext;
    if (!ctx?.userId) return;
    const role = await currentRole(ctx.projectId, ctx.userId);
    if (role !== ctx.role) {
      // Removed or role changed: close the whole socket (not just this
      // document) so the provider reconnects on its own and authenticates
      // again with its current access — read-only, or refused.
      console.log(`[access] user=${ctx.userId} doc=${documentName}: ${ctx.role} -> ${role ?? 'none'}; closing`);
      const socket = (connection as unknown as { webSocket?: { close?: (code: number, reason: string) => void } }).webSocket;
      try {
        socket?.close?.(RESET_CONNECTION_CODE, 'access-changed');
      } catch (e) {
        console.error('[access] socket close failed:', e instanceof Error ? e.message : e);
      }
      throw Object.assign(new Error('access changed'), { code: RESET_CONNECTION_CODE, reason: 'access-changed' });
    }
  },

  async afterUnloadDocument({ documentName }) {
    bases.delete(documentName);
    seeded.delete(documentName);
  },

  async onStoreDocument({ document, documentName, lastContext }) {
    const ctx = lastContext as AuthContext | undefined;
    await storeDocument(documentName, document, ctx?.userId ?? null);
    console.log(`[store] ${documentName} -> files (${document.getText(COLLAB_TEXT_NAME).length} chars)`);
  },
});

void server.listen().then(() => console.log(`thotex-collab listening on ${HOST}:${PORT}`));
setInterval(() => void syncExternalChanges(), EXTERNAL_SYNC_MS).unref();

process.on('SIGINT', () => {
  console.log('shutting down…');
  void server.destroy().then(() => pool.end()).then(() => process.exit(0));
});
