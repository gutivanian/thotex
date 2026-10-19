// ThoTeX collaboration service (Phase 1).
// Hocuspocus/Yjs server on 127.0.0.1:1234, authenticated against the ThoTeX
// sessions table, documents seeded from and persisted to the files table.
//
// Document naming: "<projectId>:<path>"  (e.g. "a1b2c3…:main.tex").
// Canonical Yjs structure: a single shared Y.Text named "content".
// onStoreDocument upserts files(project_id, path, content) — the snapshot
// contract the compiler worker reads.

import { createHash } from 'node:crypto';
import { existsSync, readFileSync } from 'node:fs';
import { homedir } from 'node:os';
import { Server } from '@hocuspocus/server';
import { Pool } from 'pg';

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

const pool = new Pool({ ...loadPgConfig(), max: 10 });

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
  const client = await pool.connect();
  try {
    const s = await client.query<{ user_id: string }>(
      'select user_id from sessions where token_hash = $1 and expires_at > now()',
      [tokenHash],
    );
    if (s.rowCount === 0) throw new Error('invalid or expired session');
    const userId: string = s.rows[0].user_id;
    // Owner, or a member via project_members (viewer connections are read-only).
    const p = await client.query<{ role: string | null }>(
      `select case when p.owner_id = $2 then 'owner' else m.role end as role
       from projects p
       left join project_members m on m.project_id = p.id and m.user_id = $2
       where p.id = $1`,
      [projectId, userId],
    );
    const role = p.rows[0]?.role;
    if (role !== 'owner' && role !== 'editor' && role !== 'viewer') {
      throw new Error('not authorized for this project');
    }
    return { userId, projectId, path, role };
  } finally {
    client.release();
  }
}

// ---- persistence ----
async function loadFileContent(projectId: string, path: string): Promise<string | null> {
  const r = await pool.query<{ content: string }>(
    'select content from files where project_id = $1 and path = $2',
    [projectId, path],
  );
  return r.rowCount === 0 ? null : r.rows[0].content;
}

async function storeFileContent(
  projectId: string,
  path: string,
  content: string,
  userId: string | null,
): Promise<void> {
  if (content.length > MAX_CONTENT_CHARS) {
    throw new Error(`document too large (${content.length} chars, max ${MAX_CONTENT_CHARS})`);
  }
  const client = await pool.connect();
  try {
    await client.query('begin');
    // Attribute the history version recorded by the files trigger.
    if (userId) await client.query(`select set_config('thotex.user_id', $1, true)`, [userId]);
    await client.query(
      `insert into files (project_id, path, content, updated_at)
       values ($1, $2, $3, now())
       on conflict (project_id, path)
       do update set content = excluded.content, updated_at = now()`,
      [projectId, path, content],
    );
    await client.query('commit');
  } catch (e) {
    await client.query('rollback').catch(() => {});
    throw e;
  } finally {
    client.release();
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
    if (ytext.length === 0) {
      // Fresh document: seed from the files table once.
      const seeded = await loadFileContent(ctx.projectId, ctx.path);
      if (seeded !== null && seeded.length > 0) {
        ytext.insert(0, seeded);
        console.log(`[seed] ${documentName} <- files (${seeded.length} chars)`);
      } else {
        console.log(`[seed] ${documentName}: no file row, starting empty`);
      }
    }
  },

  async onStoreDocument({ document, documentName, lastContext }) {
    const ctx = lastContext as AuthContext;
    const content = document.getText(COLLAB_TEXT_NAME).toString();
    await storeFileContent(ctx.projectId, ctx.path, content, ctx.userId ?? null);
    console.log(`[store] ${documentName} -> files (${content.length} chars)`);
  },
});

void server.listen().then(() => console.log(`thotex-collab listening on ${HOST}:${PORT}`));

process.on('SIGINT', () => {
  console.log('shutting down…');
  void server.destroy().then(() => pool.end()).then(() => process.exit(0));
});

void server.listen();
