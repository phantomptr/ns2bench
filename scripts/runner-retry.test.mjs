import test from 'node:test';
import assert from 'node:assert/strict';
import { decide } from './runner-retry.mjs';

const ok = { name: 'linux', conclusion: 'success', steps: 9, notes: [] };
const starved = { name: 'mac', conclusion: 'cancelled', steps: 0,
  notes: ['The job was not acquired by Runner of type hosted even after multiple attempts'] };

test('a job that never got a machine is asked for again', () => {
  assert.equal(decide([ok, starved], 1).again, true);
  assert.equal(decide([ok, { ...starved, conclusion: 'failure' }], 3).again, true);
});
test('a real failure, a cancelled run and a good run are left alone', () => {
  assert.equal(decide([starved, { name: 'win', conclusion: 'failure', steps: 7, notes: [] }], 1).again, false);
  assert.equal(decide([{ name: 'mac', conclusion: 'cancelled', steps: 0, notes: ['Canceling since a higher priority waiting request exists'] }], 1).again, false);
  assert.equal(decide([ok], 1).again, false);
});
test('it stops asking after some attempts', () => assert.equal(decide([starved], 4).again, false));
