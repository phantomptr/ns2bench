import { test } from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { fold, news, render } from './site-build.mjs';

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
  const text = (h) => h.split(/<[^>]+>/).join('').replace(/\s+/g, '');
  assert.equal(text(folded), text(html));
});

test('news shows released versions only, newest first', () => {
  const log = '## Unreleased\n\n- **Secret.** x\n\n## 0.0.10\n\n- **Too new.** x\n\n## 0.0.9\n\n- **A whole sentence that says everything there is to say.** And more.\n- **Macros.** One key plays them. And that.\n- **Name:** does this. And that.\n- **Updated parts:** a\n\n## 0.0.8\n\n- One\n- Two\n- Three\n';
  const html = news(log, '0.0.9', { changes: 2 });
  assert.doesNotMatch(html, /Secret|Too new|Updated parts/);
  assert.match(html, /v0\.0\.9"[\s\S]*<li>A whole sentence that says everything there is to say\.<\/li><li>Macros\. One key plays them\.<\/li>[\s\S]*v0\.0\.8"/);
  assert.match(html, /\+ 1 more[\s\S]*\+ 1 more/);
});
