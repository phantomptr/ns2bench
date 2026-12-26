import { test } from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { fold, render } from './site-build.mjs';

test('the FAQ folds into one entry per question, with the links it always had', () => {
  const { html, ids } = render(readFileSync(new URL('../FAQ.md', import.meta.url), 'utf8'));
  const folded = fold(html);
  const questions = [...html.matchAll(/<h2 id="([^"]+)">/g)].map((m) => m[1]);
  assert.ok(questions.length > 40);
  assert.deepEqual([...folded.matchAll(/<details id="([^"]+)"><summary>/g)].map((m) => m[1]), questions);
  assert.equal((folded.match(/<\/details>/g) || []).length, questions.length);
  assert.ok(ids.includes('theres-no-sound'), 'the same link as on GitHub');
  assert.equal(new Set(ids).size, ids.length);
  // sections stay headings between the entries, and no answer is lost
  assert.doesNotMatch(folded, /<h2 id=/);
  const text = (h) => h.replace(/<[^>]+>/g, '').replace(/\s+/g, '');
  assert.equal(text(folded), text(html));
});
