// The people thanked in the app, on the website and in the README: one list, kept by PS5Upload,
// as a gift supports every PhantomPtr project.
//   node scripts/supporters.mjs          fetch it into web/supporters.json and README.md
//   node scripts/supporters.mjs --check  fail if the two differ or the names aren't sorted
// The names are sorted by name: a thank you to everyone alike.
import { readFileSync, writeFileSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';

const root = join(dirname(fileURLToPath(import.meta.url)), '..');
const SOURCE = 'https://raw.githubusercontent.com/phantomptr/ps5upload/main/client/src/data/supporters.json';
const LIST = join(root, 'web/supporters.json'), README = join(root, 'README.md');

/** Only names and the count of the others, by name. */
export function tidy({ names, anonymous }) {
  if (!Array.isArray(names) || !names.length || names.some((n) => typeof n !== 'string' || !n.trim())) throw new Error('the list has no names');
  if (!Number.isInteger(anonymous) || anonymous < 0) throw new Error('the list has no count of anonymous gifts');
  const byName = (a, b) => a.localeCompare(b, 'en', { sensitivity: 'base' }) || (a < b ? -1 : a > b ? 1 : 0);
  return { names: [...new Set(names.map((n) => n.trim()))].sort(byName), anonymous };
}

/** README.md with the list between its two marks. */
export function withSupporters(readme, { names, anonymous }) {
  const marks = /<!-- supporters:start[^>]*-->[\s\S]*?<!-- supporters:end -->/;
  if (!marks.test(readme)) throw new Error('README.md has no supporters marks');
  const plain = (s) => s.replace(/[\\`*_[\]<>|~&#]/g, '\\$&');
  const others = anonymous ? `\n\n…and ${anonymous} more who chose to stay anonymous. Thank you too.` : '';
  return readme.replace(marks, () => `<!-- supporters:start (scripts/supporters.mjs) -->\n${names.map(plain).join(' · ')}${others}\n<!-- supporters:end -->`);
}

export function check() {
  const list = JSON.parse(readFileSync(LIST, 'utf8')), readme = readFileSync(README, 'utf8');
  if (JSON.stringify(tidy(list)) !== JSON.stringify(list)) throw new Error('web/supporters.json is not sorted by name: run node scripts/supporters.mjs');
  if (withSupporters(readme, list) !== readme) throw new Error('README.md has another list than web/supporters.json: run node scripts/supporters.mjs');
  return list;
}

if (process.argv[1] && fileURLToPath(import.meta.url) === process.argv[1]) {
  if (!process.argv.includes('--check')) {
    const r = await fetch(SOURCE);
    if (!r.ok) throw new Error(`${SOURCE}: ${r.status}`);
    const list = tidy(await r.json());
    writeFileSync(LIST, JSON.stringify(list, null, 2) + '\n');
    writeFileSync(README, withSupporters(readFileSync(README, 'utf8'), list));
  }
  const { names, anonymous } = check();
  console.log(`supporters ok: ${names.length} names, ${anonymous} anonymous`);
}
