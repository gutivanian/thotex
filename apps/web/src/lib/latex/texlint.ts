// Server-side TeX helpers in the editor: ChkTeX warnings as lint
// diagnostics, package-name completion in \usepackage{…} / \documentclass{…},
// and a hover card with a package's CTAN description and documentation.

import { EditorState, type Extension } from '@codemirror/state';
import { hoverTooltip } from '@codemirror/view';
import { linter, type Diagnostic } from '@codemirror/lint';
import type { CompletionContext, CompletionResult } from '@codemirror/autocomplete';
import { installedPackages, lintText, packageInfo, type LintItem, type PackageInfo } from '$lib/api';

/** ChkTeX diagnostics, checked a moment after typing stops. */
export function chktexLinter(projectId: () => string): Extension {
	return linter(
		async (view) => {
			const doc = view.state.doc;
			let items: LintItem[];
			try {
				items = await lintText(projectId(), doc.toString());
			} catch {
				return [];
			}
			// The document may have changed while the check ran.
			if (view.state.doc !== doc) return [];
			const out: Diagnostic[] = [];
			for (const it of items) {
				if (it.line < 1 || it.line > doc.lines) continue;
				const line = doc.line(it.line);
				const from = Math.min(line.to, line.from + Math.max(0, it.column - 1));
				const to = Math.min(line.to, from + Math.max(1, it.length));
				out.push({
					from,
					to: Math.max(to, from),
					severity: it.severity,
					source: `ChkTeX ${it.code}`,
					message: it.message
				});
			}
			return out;
		},
		{ delay: 1500 }
	);
}

let installed: Promise<{ packages: string[]; classes: string[] }> | null = null;
function installedList() {
	installed ??= installedPackages().catch(() => {
		installed = null;
		return { packages: [], classes: [] };
	});
	return installed;
}

const infoCache = new Map<string, Promise<PackageInfo | null>>();
function info(name: string): Promise<PackageInfo | null> {
	let p = infoCache.get(name);
	if (!p) {
		p = packageInfo(name).catch(() => null);
		infoCache.set(name, p);
	}
	return p;
}

const PKG = /\\(usepackage|RequirePackage|documentclass|LoadClass)(?:\[[^\]]*\])?\{([^}]*)$/;

/** Installed packages (or classes) inside \usepackage{…} / \documentclass{…}. */
export function packageCompletion(): Extension {
	const source = async (ctx: CompletionContext): Promise<CompletionResult | null> => {
		const line = ctx.state.doc.lineAt(ctx.pos);
		const m = PKG.exec(line.text.slice(0, ctx.pos - line.from));
		if (!m) return null;
		const current = m[2].slice(m[2].lastIndexOf(',') + 1).trimStart();
		const list = await installedList();
		const names = /class$/i.test(m[1]) ? list.classes : list.packages;
		return {
			from: ctx.pos - current.length,
			options: names.map((n) => ({ label: n, type: 'namespace' })),
			validFor: /^[\w.-]*$/
		};
	};
	return EditorState.languageData.of(() => [{ autocomplete: source }]);
}

/** Hover over a package name: description, installed state, documentation. */
export function packageHover(): Extension {
	return hoverTooltip(async (view, pos) => {
		const line = view.state.doc.lineAt(pos);
		const re = /\\(?:usepackage|RequirePackage|documentclass|LoadClass)(?:\[[^\]]*\])?\{([^}]*)\}/g;
		for (let m; (m = re.exec(line.text)); ) {
			const start = line.from + m.index + m[0].length - 1 - m[1].length;
			if (pos < start || pos > start + m[1].length) continue;
			// The name under the cursor (lists like {amsmath,amssymb}).
			let offset = start;
			const name = m[1].split(',').find((part) => {
				const ok = pos >= offset && pos <= offset + part.length;
				offset += part.length + 1;
				return ok;
			})?.trim();
			if (!name || !/^[\w.-]+$/.test(name)) return null;
			const pkg = await info(name);
			if (!pkg) return null;
			return {
				pos: start,
				end: start + m[1].length,
				above: true,
				create: () => ({ dom: card(pkg) })
			};
		}
		return null;
	});
}

function card(p: PackageInfo): HTMLElement {
	const el = document.createElement('div');
	el.className = 'cm-pkg-card';
	const head = document.createElement('div');
	head.className = 'cm-pkg-head';
	const name = document.createElement('strong');
	name.textContent = p.name;
	head.append(name);
	const state = document.createElement('span');
	state.className = p.installed ? 'cm-pkg-ok' : 'cm-pkg-missing';
	state.textContent = p.installed ? 'installed' : 'not installed';
	head.append(state);
	if (p.version) {
		const v = document.createElement('span');
		v.className = 'cm-pkg-version';
		v.textContent = p.version;
		head.append(v);
	}
	el.append(head);
	if (p.caption) {
		const c = document.createElement('div');
		c.className = 'cm-pkg-caption';
		c.textContent = p.caption;
		el.append(c);
	}
	if (p.description) {
		const d = document.createElement('div');
		d.className = 'cm-pkg-desc';
		d.textContent = p.description.length > 320 ? `${p.description.slice(0, 320)}…` : p.description;
		el.append(d);
	}
	const links = document.createElement('div');
	links.className = 'cm-pkg-links';
	for (const [label, href] of [
		['Documentation', p.doc_url],
		['CTAN', p.ctan_url]
	]) {
		const a = document.createElement('a');
		a.href = href;
		a.target = '_blank';
		a.rel = 'noopener noreferrer';
		a.textContent = label;
		links.append(a);
	}
	el.append(links);
	return el;
}
