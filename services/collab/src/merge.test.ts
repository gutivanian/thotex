// Run: npx tsx --test src/merge.test.ts
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { diffLines, merge3, spanEdit, undouble } from './merge.js';

const L = (...l: string[]) => l.join('\n');

test('diffLines finds a replaced line', () => {
	assert.deepEqual(diffLines(['a', 'b', 'c'], ['a', 'X', 'c']), [{ start: 1, end: 2, lines: ['X'] }]);
});

test('diffLines insert and delete', () => {
	assert.deepEqual(diffLines(['a', 'c'], ['a', 'b', 'c']), [{ start: 1, end: 1, lines: ['b'] }]);
	assert.deepEqual(diffLines(['a', 'b', 'c'], ['a', 'c']), [{ start: 1, end: 2, lines: [] }]);
});

test('merge3 keeps non-overlapping changes from both sides', () => {
	const base = L('one', 'two', 'three', 'four');
	const ours = L('one', 'two', 'three', 'four', 'ours added');
	const theirs = L('ONE', 'two', 'three', 'four');
	assert.equal(merge3(base, ours, theirs), L('ONE', 'two', 'three', 'four', 'ours added'));
});

test('merge3 conflict: theirs wins in the overlapping region only', () => {
	const base = L('a', 'b', 'c', 'd');
	const ours = L('a', 'B-ours', 'c', 'd-ours');
	const theirs = L('a', 'B-theirs', 'c', 'd');
	assert.equal(merge3(base, ours, theirs), L('a', 'B-theirs', 'c', 'd-ours'));
});

test('merge3 trivial cases', () => {
	assert.equal(merge3('x', 'x', 'y'), 'y');
	assert.equal(merge3('x', 'y', 'x'), 'y');
	assert.equal(merge3('x', 'y', 'y'), 'y');
});

test('merge3 insertions at the same spot keep both (theirs first)', () => {
	const base = L('a', 'z');
	const r = merge3(base, L('a', 'ours', 'z'), L('a', 'theirs', 'z'));
	assert.ok(r.includes('theirs'));
	assert.equal(r.split('\n')[0], 'a');
	assert.equal(r.split('\n').at(-1), 'z');
});

test('merge3 never duplicates the document', () => {
	const base = L('\\documentclass{article}', '\\begin{document}', 'Base line.', '\\end{document}', '');
	const ours = base.replace('\\end{document}', '% owner typed\n\\end{document}');
	const theirs = base.replace('Base line.', 'Base line. API-SAVED');
	const m = merge3(base, ours, theirs);
	assert.equal(m.split('\\begin{document}').length, 2);
	assert.ok(m.includes('API-SAVED') && m.includes('% owner typed'));
});

test('merge3 adjacent edits are independent', () => {
	const base = L('a', 'b', 'c');
	assert.equal(merge3(base, L('a', 'b', 'NEW', 'c'), L('a', 'B', 'c')), L('a', 'B', 'NEW', 'c'));
	assert.equal(merge3(base, L('A', 'b', 'c'), L('a', 'B', 'c')), L('A', 'B', 'c'));
});

test('merge3 restore over edits: theirs replaces, unrelated ours kept', () => {
	const base = L('h', 'x1', 'x2', 'x3', 't');
	const ours = L('h', 'x1', 'x2 typed', 'x3', 't', 'tail');
	const theirs = L('h', 'old', 't');
	assert.equal(merge3(base, ours, theirs), L('h', 'old', 't', 'tail'));
});

test('spanEdit', () => {
	assert.deepEqual(spanEdit('hello world', 'hello brave world'), { index: 6, remove: 0, insert: 'brave ' });
	assert.equal(spanEdit('same', 'same'), null);
});

test('undouble keeps the browser copy of a doubled seed', () => {
  const seed = L('\\documentclass{article}', '\\begin{document}', 'Hello world.', '\\end{document}', '');
  const edited = seed.replace('Hello world.', 'Hello world, again.');
  assert.equal(undouble(seed, seed + edited), edited);
  assert.equal(undouble(seed, edited + seed), edited);
  assert.equal(undouble(seed, seed + seed), seed);
  // Not a doubling: ordinary edits, or a different text appended.
  assert.equal(undouble(seed, edited), null);
  assert.equal(undouble(seed, seed + 'x'.repeat(seed.length)), null);
  assert.equal(undouble('', 'abc'), null);
});
