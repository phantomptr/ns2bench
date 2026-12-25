// Asks GitHub again for machines it never gave: re-runs the failed jobs of a finished run, but only
// when every one of them ended without a machine. A job that failed for a real reason is left for a
// person, and so is a run that was simply cancelled.
//   node scripts/runner-retry.mjs RUN_ID ATTEMPT      (GH_TOKEN and GITHUB_REPOSITORY set; DRY_RUN=1 only says it)
import { execFileSync } from 'node:child_process';
import { pathToFileURL } from 'node:url';

const NO_MACHINE = /not acquired by Runner/i;

// jobs: [{ name, conclusion, steps, notes: [text] }] -> { again, why }
export function decide(jobs, attempt, max = 4) {
  if (attempt >= max) return { again: false, why: `attempt ${attempt} of ${max}: left for a person` };
  const bad = jobs.filter((j) => ['failure', 'cancelled', 'timed_out', 'startup_failure'].includes(j.conclusion));
  if (!bad.length) return { again: false, why: 'no job failed' };
  const real = bad.filter((j) => j.steps || !j.notes.some((n) => NO_MACHINE.test(n)));
  if (real.length) return { again: false, why: `not for want of a machine: ${real.map((j) => j.name).join(', ')}` };
  return { again: true, why: `no machine for: ${bad.map((j) => j.name).join(', ')}` };
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  const [run, attempt] = process.argv.slice(2);
  const repo = process.env.GITHUB_REPOSITORY;
  const gh = (...a) => execFileSync('gh', a, { encoding: 'utf8' });
  const lines = (s) => s.split('\n').filter(Boolean).map((l) => JSON.parse(l));
  const jobs = lines(gh('api', '--paginate', `repos/${repo}/actions/runs/${run}/attempts/${attempt}/jobs?per_page=100`,
    '--jq', '.jobs[] | {id, name, conclusion, steps: (.steps | length)}'));
  for (const j of jobs) {
    j.notes = j.conclusion === 'success' || j.conclusion === 'skipped' || j.steps ? []
      : lines(gh('api', `repos/${repo}/check-runs/${j.id}/annotations`, '--jq', '.[] | .message | tojson'));
  }
  const { again, why } = decide(jobs, Number(attempt));
  console.log(`${again ? 'asking again' : 'nothing to do'}: ${why}`);
  if (!again) process.exit(0);
  // only one check runs per branch: re-running an old one would cancel what was pushed since
  const r = JSON.parse(gh('api', `repos/${repo}/actions/runs/${run}`, '--jq', '{workflow_id, head_branch, event}'));
  const newest = gh('run', 'list', '--repo', repo, '--workflow', String(r.workflow_id), '--branch', r.head_branch,
    '--event', r.event, '--limit', '1', '--json', 'databaseId', '--jq', '.[0].databaseId // empty').trim();
  if (newest && newest !== run) console.log(`left alone: run ${newest} is newer on ${r.head_branch}`);
  else if (process.env.DRY_RUN) console.log('dry run: not re-run');
  else gh('run', 'rerun', run, '--repo', repo, '--failed');
}
