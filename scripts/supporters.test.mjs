import { test } from 'node:test';
import assert from 'node:assert/strict';
import { check, tidy, withSupporters } from './supporters.mjs';

test('the README and the app thank the same people', () => { assert.ok(check().names.length > 0); });

test('the order is by name, never the one the list came in', () => {
  assert.deepEqual(tidy({ names: ['zed', 'Bob', 'amy', 'Bob '], anonymous: 2 }), { names: ['amy', 'Bob', 'zed'], anonymous: 2 });
  assert.throws(() => tidy({ names: [], anonymous: 0 }));
});

test('a name cannot change the README around it', () => {
  const out = withSupporters('a\n<!-- supporters:start -->\nold\n<!-- supporters:end -->\nb', { names: ['x_y_', '<b>$&'], anonymous: 0 });
  assert.equal(out, 'a\n<!-- supporters:start (scripts/supporters.mjs) -->\nx\\_y\\_ · \\<b\\>$\\&\n<!-- supporters:end -->\nb');
});
