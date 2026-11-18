#!/usr/bin/env node
// thotex-agent: the Claude panel in ThoTeX uses Claude Code on this computer,
// signed in as you, the way the VS Code extension does.
//
//   node thotex-agent.mjs --url https://thotex.example --token thx_…
//   node thotex-agent.mjs            (later: the settings are remembered)
//
// Options: --name <shown in ThoTeX> (default: host name), --claude <path to
// the claude executable>. Needs Node 18+ and Claude Code, signed in.
//
// For each message from the panel it runs `claude -p` with Claude Code's own
// tools turned off: Claude only gets ThoTeX's MCP tools (read, edit with a
// diff you accept in the editor, compile, open a file), so nothing from the
// panel can run commands or touch files on this computer.

import { spawn, execFileSync } from 'node:child_process';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';

const HOME = path.join(os.homedir(), '.thotex-agent');
const CONFIG = path.join(os.homedir(), '.thotex-agent.json');

function args() {
	const out = {};
	const a = process.argv.slice(2);
	for (let i = 0; i < a.length; i++) {
		const m = /^--([a-z]+)(?:=(.*))?$/.exec(a[i]);
		if (!m) continue;
		out[m[1]] = m[2] ?? a[++i];
	}
	return out;
}

function loadConfig() {
	let saved = {};
	try {
		saved = JSON.parse(fs.readFileSync(CONFIG, 'utf8'));
	} catch {
		/* first run */
	}
	const given = args();
	const cfg = { ...saved, ...Object.fromEntries(Object.entries(given).filter(([k]) => ['url', 'token', 'name', 'claude'].includes(k))) };
	if (!cfg.url || !cfg.token) {
		console.error('usage: node thotex-agent.mjs --url https://<thotex server> --token <ThoTeX personal token>');
		process.exit(2);
	}
	cfg.url = String(cfg.url).replace(/\/+$/, '');
	if (Object.keys(given).length) {
		fs.writeFileSync(CONFIG, JSON.stringify(cfg, null, 2), { mode: 0o600 });
	}
	return cfg;
}

function findClaude(cfg) {
	if (cfg.claude) return { cmd: cfg.claude, shell: false };
	if (process.env.CLAUDE_BIN) return { cmd: process.env.CLAUDE_BIN, shell: false };
	if (process.platform === 'win32') {
		const npmExe = path.join(process.env.APPDATA ?? '', 'npm', 'node_modules', '@anthropic-ai', 'claude-code', 'bin', 'claude.exe');
		if (fs.existsSync(npmExe)) return { cmd: npmExe, shell: false };
		const local = path.join(os.homedir(), '.local', 'bin', 'claude.exe');
		if (fs.existsSync(local)) return { cmd: local, shell: false };
		try {
			const found = execFileSync('where.exe', ['claude.exe'], { encoding: 'utf8' }).split(/\r?\n/)[0].trim();
			if (found) return { cmd: found, shell: false };
		} catch {
			/* not on PATH */
		}
		return { cmd: 'claude', shell: true };
	}
	return { cmd: 'claude', shell: false };
}

const cfg = loadConfig();
const claude = findClaude(cfg);
const name = cfg.name || os.hostname();
const auth = { Authorization: `Bearer ${cfg.token}` };
fs.mkdirSync(path.join(HOME, 'work'), { recursive: true });
const mcpFile = path.join(HOME, 'mcp.json');
fs.writeFileSync(mcpFile, JSON.stringify({ mcpServers: { thotex: { type: 'http', url: `${cfg.url}/mcp`, headers: auth } } }), { mode: 0o600 });

const log = (...m) => console.log(new Date().toLocaleTimeString(), ...m);

/** run id → { child, stopped } */
const runs = new Map();

// ---- events back to ThoTeX, batched ----

class Outbox {
	constructor(run) {
		this.run = run;
		this.queue = [];
		this.timer = null;
		this.chain = Promise.resolve();
	}
	push(ev) {
		this.queue.push(ev);
		if (!this.timer) this.timer = setTimeout(() => this.flush(), 120);
	}
	flush() {
		clearTimeout(this.timer);
		this.timer = null;
		const events = this.queue.splice(0);
		if (!events.length) return this.chain;
		this.chain = this.chain.then(() => post(this.run, events));
		return this.chain;
	}
}

async function post(run, events) {
	for (let attempt = 0; attempt < 5; attempt++) {
		try {
			const res = await fetch(`${cfg.url}/api/v1/agent/runner/events`, {
				method: 'POST',
				headers: { ...auth, 'Content-Type': 'application/json' },
				body: JSON.stringify({ run, events })
			});
			if (res.status === 404) return kill(run);
			if (res.ok) {
				const j = await res.json().catch(() => ({}));
				if (j?.data?.stop) kill(run);
				return;
			}
		} catch {
			/* network: retry */
		}
		await new Promise((r) => setTimeout(r, 1000 * (attempt + 1)));
	}
}

function kill(run) {
	const r = runs.get(run);
	if (!r || r.stopped) return;
	r.stopped = true;
	try {
		if (process.platform === 'win32') execFileSync('taskkill.exe', ['/pid', String(r.child.pid), '/T', '/F'], { stdio: 'ignore' });
		else r.child.kill('SIGTERM');
	} catch {
		/* already gone */
	}
}

// ---- one message: claude -p ----

function resultText(content) {
	if (typeof content === 'string') return content;
	if (Array.isArray(content)) return content.map((c) => (c.type === 'text' ? c.text : `[${c.type}]`)).join('\n');
	return '';
}

function startRun(job, resume = job.session) {
	const out = new Outbox(job.run);
	const sysFile = path.join(HOME, `system-${job.run}.txt`);
	fs.writeFileSync(sysFile, job.system ?? '');
	const argv = [
		'-p',
		'--output-format', 'stream-json',
		'--verbose',
		'--include-partial-messages',
		'--tools', claude.shell ? '""' : '',
		'--strict-mcp-config',
		'--mcp-config', mcpFile,
		'--allowedTools', 'mcp__thotex',
		'--append-system-prompt-file', sysFile
	];
	if (resume) argv.push('--resume', resume);
	if (job.model) argv.push('--model', job.model);
	const child = spawn(claude.cmd, argv, {
		cwd: path.join(HOME, 'work'),
		shell: claude.shell,
		windowsHide: true,
		env: { ...process.env, MCP_TOOL_TIMEOUT: '900000', MCP_TIMEOUT: '30000' }
	});
	const entry = runs.get(job.run) ?? { stopped: false };
	entry.child = child;
	runs.set(job.run, entry);
	log(`run ${job.run.slice(0, 8)} ${resume ? 'resume' : 'new'}${job.model ? ` ${job.model}` : ''}`);

	let buf = '';
	let error = null;
	let gotInit = false;
	let stderr = '';
	child.stdout.setEncoding('utf8');
	child.stdout.on('data', (chunk) => {
		buf += chunk;
		let i;
		while ((i = buf.indexOf('\n')) >= 0) {
			const line = buf.slice(0, i).trim();
			buf = buf.slice(i + 1);
			if (!line) continue;
			let m;
			try {
				m = JSON.parse(line);
			} catch {
				continue;
			}
			if (m.parent_tool_use_id) continue;
			if (m.type === 'system' && m.subtype === 'init') {
				gotInit = true;
				out.push({ type: 'session', id: m.session_id });
				const s = (m.mcp_servers ?? []).find((x) => x.name === 'thotex');
				if (s && s.status !== 'connected') {
					error = `ThoTeX tools not available (${s.status}); check the token`;
					kill(job.run);
				}
			} else if (m.type === 'stream_event') {
				const e = m.event;
				if (e?.type === 'content_block_start' && e.content_block?.type === 'text') out.push({ type: 'break' });
				else if (e?.type === 'content_block_delta' && e.delta?.type === 'text_delta') out.push({ type: 'text', text: e.delta.text });
				else if (e?.type === 'content_block_delta' && e.delta?.type === 'thinking_delta' && e.delta.thinking) out.push({ type: 'thinking', text: e.delta.thinking });
			} else if (m.type === 'assistant') {
				for (const b of m.message?.content ?? []) {
					if (b.type === 'tool_use') out.push({ type: 'tool', id: b.id, name: b.name, input: b.input ?? {} });
				}
			} else if (m.type === 'user') {
				const content = m.message?.content;
				if (!Array.isArray(content)) continue;
				for (const b of content) {
					if (b.type === 'tool_result') out.push({ type: 'tool_result', id: b.tool_use_id, error: b.is_error === true, text: resultText(b.content) });
				}
			} else if (m.type === 'result') {
				if (m.session_id) out.push({ type: 'session', id: m.session_id });
				if (m.is_error || (m.subtype && m.subtype !== 'success')) error = String(m.result || m.subtype || 'Claude Code failed');
			}
		}
	});
	child.stderr.setEncoding('utf8');
	child.stderr.on('data', (c) => (stderr = (stderr + c).slice(-4000)));
	child.on('error', (e) => {
		error = `cannot start Claude Code (${claude.cmd}): ${e.message}`;
	});
	child.stdin.on('error', () => {});
	child.stdin.end(job.prompt);
	child.on('close', async (code) => {
		fs.rm(sysFile, () => {});
		const stopped = runs.get(job.run)?.stopped;
		// A session from another computer (or deleted): start a new one.
		if (!stopped && resume && !gotInit && /no conversation found/i.test(stderr + (error ?? ''))) {
			log(`run ${job.run.slice(0, 8)}: session not found, starting a new one`);
			return startRun(job, null);
		}
		if (!error && code !== 0 && !stopped) error = stderr.trim().split('\n').slice(-3).join('\n') || `Claude Code exited with ${code}`;
		out.push({ type: 'done', error: stopped ? null : error });
		await out.flush();
		runs.delete(job.run);
		log(`run ${job.run.slice(0, 8)} ${stopped ? 'stopped' : error ? `failed: ${error}` : 'done'}`);
	});
}

// ---- the job stream ----

async function connect() {
	const res = await fetch(`${cfg.url}/api/v1/agent/runner?name=${encodeURIComponent(name)}`, { headers: { ...auth, Accept: 'text/event-stream' } });
	if (res.status === 401) {
		console.error('ThoTeX refused the token (401). Create a personal token in ThoTeX and run again with --token.');
		process.exit(1);
	}
	if (!res.ok) throw new Error(`HTTP ${res.status}`);
	log(`connected to ${cfg.url} as "${name}" (Claude Code: ${claude.cmd})`);
	const dec = new TextDecoder();
	let buf = '';
	for await (const chunk of res.body) {
		buf += dec.decode(chunk, { stream: true });
		let i;
		while ((i = buf.indexOf('\n\n')) >= 0) {
			const block = buf.slice(0, i);
			buf = buf.slice(i + 2);
			const data = block
				.split('\n')
				.filter((l) => l.startsWith('data:'))
				.map((l) => l.slice(5).trimStart())
				.join('\n');
			if (!data) continue;
			let job;
			try {
				job = JSON.parse(data);
			} catch {
				continue;
			}
			if (job.type === 'run' && !runs.has(job.run)) startRun(job);
			else if (job.type === 'stop') kill(job.run);
			else if (job.type === 'hello') {
				// Runs ThoTeX thinks we have but we lost (this program restarted).
				for (const id of job.active ?? []) if (!runs.has(id)) void post(id, [{ type: 'done', error: 'Claude Code restarted' }]);
			}
		}
	}
	throw new Error('stream ended');
}

let wait = 2000;
for (;;) {
	const t0 = Date.now();
	try {
		await connect();
	} catch (e) {
		log(`disconnected (${e.message}); retrying`);
	}
	if (Date.now() - t0 > 60_000) wait = 2000;
	await new Promise((r) => setTimeout(r, wait));
	wait = Math.min(wait * 2, 30_000);
}
