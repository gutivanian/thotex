// Testing only: a scripted stand-in for the Anthropic Messages API, used by
// the QA stack (compose.qa.yml) to test the Claude panel without a key.
//
// Keys starting with "sk-ant-good" are accepted. The reply depends on a
// keyword in the user's latest message and on how many model calls the turn
// already made:
//   EDIT      read_file main.tex, then edit_file "Hello" → "Hello agent", then a reply
//   COMPILE   compile, then a reply quoting the result's first line
//   SLOW      a reply streamed slowly (about 20 s), for the Stop button
//   BADJSON   a tool call with broken JSON input, then whether it came back as INVALID_JSON
//   OVERLOAD  answers 529 once, then a reply
//   anything else: "Echo: <text> | <open file line of the context>"
// Like the real API, a request that drops or changes an earlier thinking
// block's signature is refused (400). GET /_last returns the last request
// (headers and body) for the tests to inspect.
import http from 'node:http';

let last = null;
let overloaded = 0;

const send = (res, status, obj) => {
	res.writeHead(status, { 'content-type': 'application/json' });
	res.end(JSON.stringify(obj));
};

function textOf(content) {
	if (typeof content === 'string') return [content];
	return content.filter((b) => b.type === 'text').map((b) => b.text);
}

/** The prompt of the current turn and how many model calls it made so far. */
function turnState(messages) {
	let i = messages.length - 1;
	while (i >= 0) {
		const m = messages[i];
		if (m.role === 'user' && textOf(m.content).length) break;
		i--;
	}
	const texts = i >= 0 ? textOf(messages[i].content) : [];
	const ctx = texts.find((t) => t.startsWith('<editor_context>')) ?? '';
	const said = texts.filter((t) => !t.startsWith('<editor_context>')).join('\n');
	const steps = messages.slice(i + 1).filter((m) => m.role === 'assistant').length;
	const lastResult = [...messages].reverse().find((m) => m.role === 'user' && Array.isArray(m.content) && m.content.some((b) => b.type === 'tool_result'));
	return { said, ctx, steps, result: lastResult?.content.find((b) => b.type === 'tool_result') };
}

/** Every thinking block we produced must come back with its signature. */
function thinkingIntact(messages) {
	for (const m of messages) {
		if (m.role !== 'assistant' || !Array.isArray(m.content)) continue;
		for (const b of m.content) if (b.type === 'thinking' && b.signature !== `sig:${b.thinking}`) return false;
	}
	return true;
}

function stream(res, blocks, stopReason, delayMs = 0) {
	res.writeHead(200, { 'content-type': 'text/event-stream', 'cache-control': 'no-cache' });
	const events = [['message_start', { type: 'message_start', message: { id: 'msg_mock', type: 'message', role: 'assistant', content: [], usage: { input_tokens: 10, output_tokens: 0 } } }]];
	blocks.forEach((b, index) => {
		if (b.type === 'text') {
			events.push(['content_block_start', { type: 'content_block_start', index, content_block: { type: 'text', text: '' } }]);
			const parts = b.parts ?? [b.text];
			for (const p of parts) events.push(['content_block_delta', { type: 'content_block_delta', index, delta: { type: 'text_delta', text: p } }]);
		} else if (b.type === 'thinking') {
			events.push(['content_block_start', { type: 'content_block_start', index, content_block: { type: 'thinking', thinking: '', signature: '' } }]);
			events.push(['content_block_delta', { type: 'content_block_delta', index, delta: { type: 'thinking_delta', thinking: b.thinking } }]);
			events.push(['content_block_delta', { type: 'content_block_delta', index, delta: { type: 'signature_delta', signature: `sig:${b.thinking}` } }]);
		} else if (b.type === 'tool_use') {
			events.push(['content_block_start', { type: 'content_block_start', index, content_block: { type: 'tool_use', id: b.id, name: b.name, input: {} } }]);
			const json = b.raw ?? JSON.stringify(b.input);
			// Fragments, as eager input streaming sends them.
			for (let k = 0; k < json.length; k += 7) events.push(['content_block_delta', { type: 'content_block_delta', index, delta: { type: 'input_json_delta', partial_json: json.slice(k, k + 7) } }]);
		}
		events.push(['content_block_stop', { type: 'content_block_stop', index }]);
	});
	events.push(['message_delta', { type: 'message_delta', delta: { stop_reason: stopReason }, usage: { output_tokens: 20 } }]);
	events.push(['message_stop', { type: 'message_stop' }]);
	let n = 0;
	const next = () => {
		if (n >= events.length || res.destroyed) return res.end();
		const [name, data] = events[n++];
		res.write(`event: ${name}\ndata: ${JSON.stringify(data)}\n\n`);
		if (delayMs) setTimeout(next, delayMs);
		else next();
	};
	next();
}

http
	.createServer((req, res) => {
		let body = '';
		req.on('data', (c) => (body += c));
		req.on('end', () => {
			const key = req.headers['x-api-key'] ?? '';
			if (req.method === 'GET' && req.url === '/_last') return send(res, 200, last ?? {});
			if (req.method === 'GET' && req.url === '/health') return send(res, 200, { ok: true });
			if (!String(key).startsWith('sk-ant-good')) return send(res, 401, { type: 'error', error: { type: 'authentication_error', message: 'invalid x-api-key' } });
			if (req.method === 'GET' && req.url.startsWith('/v1/models')) return send(res, 200, { data: [{ id: 'claude-opus-5-5', type: 'model' }], has_more: false });
			if (req.method !== 'POST' || req.url !== '/v1/messages') return send(res, 404, { type: 'error', error: { type: 'not_found_error', message: 'not found' } });
			let b;
			try {
				b = JSON.parse(body);
			} catch {
				return send(res, 400, { type: 'error', error: { type: 'invalid_request_error', message: 'bad json' } });
			}
			last = { headers: { 'anthropic-version': req.headers['anthropic-version'] }, body: b };
			if (!thinkingIntact(b.messages)) return send(res, 400, { type: 'error', error: { type: 'invalid_request_error', message: 'Invalid `signature` in `thinking` block.' } });
			const { said, ctx, steps, result } = turnState(b.messages);
			const resultText = typeof result?.content === 'string' ? result.content : '';
			if (said.includes('OVERLOAD') && overloaded++ % 2 === 0) return send(res, 529, { type: 'error', error: { type: 'overloaded_error', message: 'Overloaded' } });
			if (said.includes('EDIT')) {
				if (steps === 0) return stream(res, [{ type: 'thinking', thinking: 'Read the file first.' }, { type: 'tool_use', id: 'toolu_read', name: 'read_file', input: { path: 'main.tex' } }], 'tool_use');
				if (steps === 1) return stream(res, [{ type: 'tool_use', id: 'toolu_edit', name: 'edit_file', input: { path: 'main.tex', find: 'Hello', replace: 'Hello agent' } }], 'tool_use');
				return stream(res, [{ type: 'text', parts: ['Done, ', 'see main.tex:1. ', `Result: ${resultText.split('\n')[0]}`] }], 'end_turn');
			}
			if (said.includes('COMPILE')) {
				if (steps === 0) return stream(res, [{ type: 'tool_use', id: 'toolu_compile', name: 'compile', input: {} }], 'tool_use');
				return stream(res, [{ type: 'text', text: `Compiled: ${resultText.split('\n')[0]}` }], 'end_turn');
			}
			if (said.includes('SLOW')) return stream(res, [{ type: 'text', parts: Array.from({ length: 60 }, (_, i) => `word${i} `) }], 'end_turn', 330);
			if (said.includes('BADJSON')) {
				if (steps === 0) return stream(res, [{ type: 'tool_use', id: 'toolu_bad', name: 'read_file', raw: '{"path": "main.tex' }], 'tool_use');
				return stream(res, [{ type: 'text', text: `invalid=${result?.is_error === true && resultText.includes('INVALID_JSON')}` }], 'end_turn');
			}
			const file = /^Open file: (.*)$/m.exec(ctx)?.[1] ?? '?';
			const sel = /^Selection: lines (.*)$/m.exec(ctx)?.[1] ?? '-';
			return stream(res, [{ type: 'text', parts: ['Echo: ', said, ` | file=${file} sel=${sel}`] }], 'end_turn');
		});
	})
	.listen(8090, () => console.log('anthropic mock on :8090'));
