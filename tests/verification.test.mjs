import assert from 'node:assert/strict'
import test from 'node:test'
import { mkdtempSync, rmSync, readFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { saveRecord, archiveMerged } from '../distribution/studio/archive.mjs'
import { selectArea, submit, review } from '../distribution/studio/review.mjs'
import { Improvement, publishReviewed } from '../distribution/studio/automation.mjs'
import { specify, completePlan } from '../distribution/studio/specification.mjs'
import { inspect, confirmCrew, confirmManual, publicChecks, requireEvidence } from '../distribution/studio/evidence.mjs'
import { proofs, permit, parseProof } from '../distribution/studio/formal.mjs'
import { validate } from '../distribution/studio/validate.mjs'
import { nextTask, taskExcerpt } from '../docs/aether/tasks.js'

const rules = selectArea('rules')
const harmless = [[{ find: 'spark trail', replace: 'spark path' }]]

test('the browser selects the same ready work as Lean, regardless of a prior cooldown', () => {
  const states = ['queued', 'permanent', 'paused', 'archived', 'done', 'review', 'open']
  const expected = proofs().pick
  assert.equal(expected.length, 882)
  // The second half covers the active worker, which always includes permanent tasks.
  for (let n = 441; n < expected.length; ++n) {
    const items = [1, 2].map((id, i) => ({
      id, status: states[Math.floor(n / 7 ** i) % 7],
      last_pass: Math.floor(n / (49 * 3 ** i)) % 3, available: Number.MAX_SAFE_INTEGER,
    }))
    assert.equal(nextTask(items.reverse())?.id || 0, Number(expected[n]), 'case ' + n)
  }
})

test('the kernel checks all expected theorems and refuses placeholders and missing tools', () => {
  assert.equal(proofs().activate.length, 576)
  assert.throws(() => parseProof("'Clelie.spendMax' depends on axioms: [sorryAx]"), /axiom/)
  assert.throws(() => parseProof("'Clelie.spendMax' depends on axioms: [propext]"), /Missing checked/)
  for (const key of ['CLELIE_LEAN', 'CLELIE_OPENSPEC']) {
    const before = process.env[key]
    try {
      process.env[key] = '/missing/clelie-test-verifier'
      assert.throws(() => key === 'CLELIE_LEAN' ? proofs() : specify(rules), /missing executable/)
    } finally {
      if (before === undefined) delete process.env[key]
      else process.env[key] = before
    }
  }
  for (let mask = 0; mask < 64; mask++) {
    const bit = (i) => !!(mask & (1 << i))
    const [spec, checks, same, manual, approved, independent] = [0,1,2,3,4,5].map(bit)
    assert.equal(permit({ spec, checks, same, manual, approved, independent }),
      spec && checks && same && approved && (manual || independent))
  }
})

test('edited policy predictions fail in the real isolated game checker with a concrete case', () => {
  const cases = [
    [rules, 'this.charge[source]--', 'this.charge[0]--', /charge \[0,1,0,0\]/],
    [rules, 'Math.min(1000000, this.cycles + 1)', 'this.cycles + 1', /chain=3/],
    [selectArea('movement'), 'Math.ceil(distance / 0.2)', '1', /seven allowed samples/],
    [selectArea('guidance'), '  details(j) {', '  details(j) {\n    this.state.next = 0', /circuit mutation/],
  ]
  for (const [s, find, replace, expected] of cases)
    assert.throws(() => validate(review(s, [[{ find, replace }]]), s.code.replace(find, replace)), expected)
})

test('the original checks and the current file bytes are required even with positive review text', async () => {
  const plan = specify(rules, 'private player goal')
  const checked = inspect(review(rules, harmless), plan)
  const author = { name: 'a' }
  const code = rules.code.replace('spark trail', 'spark path')
  assert.throws(() => completePlan(plan, { ...rules, base: 'changed' }), /changed/)
  assert.throws(() => confirmCrew(checked, { code, reviewer: { ...author } }, new Set([author])), /approval/)
  assert.throws(() => confirmCrew(checked, { code: code + ' ', reviewer: { name: 'b' } },
    new Set([author])), /revision/)
  const noVote = inspect(review(rules, harmless), plan, code)
  const invented = { code, reviewer: { name: 'b' }, approve: true }
  assert.throws(() => confirmCrew(noVote, invented, new Set([author])), /approval/)
  assert.throws(() => confirmManual(noVote), /approval/)
  const valid = confirmManual(checked)
  assert(!publicChecks(valid).includes('private player goal'))
  let calls = 0
  for (const bad of [checked, { ...valid }, { ...valid, content: valid.content + ' ' },
    { ...valid, snapshot: { ...rules, base: 'stale' } }])
    await assert.rejects(submit(bad, () => calls++), /evidence/)
  assert.equal(calls, 0)
})

test('a failed implementation is repaired and tested before review, inside the same call budget', async () => {
  const prompts = []
  const round = new Improvement({
    goal: 'Document energy use', task: { pass: 0 }, limit: 4, status() {},
    send: async ({ slot, brief }) => {
      const input = JSON.parse(brief.split('\n').at(-1))
      prompts.push(input)
      assert.match(input.openSpec.invariant, /circuit SHALL/)
      assert.match(input.openSpec.scenarios, /Spend energy/)
      if (slot === 0) {
        assert.match(input.verification.passed, /10,000/)
        assert(!input.code.includes('this.charge[0]--'))
        return { text: '{"approve":true,"finding":"The change preserves spending."}' }
      }
      if (input.feedback) assert.match(input.feedback, /charge \[0,1,0,0\]/)
      return { text: JSON.stringify({ edits: input.feedback
        ? [{ find: 'this.charge[0]--', replace: 'this.charge[source]--' }]
        : [...harmless[0], { find: 'this.charge[source]--', replace: 'this.charge[0]--' }] }) }
    },
  })
  round.prepare(rules, 'Keep the existing highest-balance energy debit.')
  const result = await round.draft([{ id: 1, name: 'b' }, { id: 2, name: 'a' }])
  assert.equal(prompts.length, 3)
  assert.equal(result.proposal.evidence.revision, prompts[2].verification.revision)
  assert.equal(result.proposal.evidence.review, 'Independent crew review')
  const replayed = inspect(review(rules, result.changes),
    specify(rules, 'Keep the existing highest-balance energy debit.'), result.code)
  assert.equal(replayed.revision, round.candidate.revision)
  assert.throws(() => confirmCrew(replayed, result, round.authors), /approval/)
  assert.throws(() => confirmCrew(round.candidate, { ...result, reviewer: { ...result.reviewer } },
    round.authors), /approval/)
  result.changes[0][0].replace = 'other text'
  await assert.rejects(publishReviewed(rules, result, () => {}, () => {}, () => assert.fail()), /changed/)
  // A second verdict during preflight must invalidate an already issued proposal.
  const preflight = (endpoint, method) => {
    assert(!method, 'unexpected write')
    if (!endpoint) return { id: 1503745311, full_name: 'red-dra/clelie', private: true }
    if (endpoint === 'git/ref/heads/main') return { object: { sha: rules.base } }
    if (endpoint.startsWith('pulls?')) return []
    assert.fail(endpoint)
  }
  round.send = async () => ({ text: '{"approve":false,"finding":"Needs another revision."}' })
  await assert.rejects(submit(result.proposal, preflight, () =>
    round.review(result.reviewer, result.code, 1)), /Review changed after approval/)
})

test('an archive needs the exact merged head and file, then syncs once in the private record', async (t) => {
  const dir = mkdtempSync(join(tmpdir(), 'clelie-archive-'))
  t.after(() => rmSync(dir, { recursive: true, force: true }))
  const proposal = confirmManual(inspect(review(rules, harmless), specify(rules, 'Local outcome.')))
  const commit = 'c'.repeat(40)
  saveRecord({ pull: 42, commit }, proposal.evidence, requireEvidence(proposal), dir)
  const repo = { id: 1503745311 }
  const pr = { number: 42, base: { repo, ref: 'main' }, head: { repo, sha: commit },
    merged: false, merge_commit_sha: 'd'.repeat(40) }
  let content = 'different'
  const api = (path) => path === 'pulls/42' ? pr : {
    type: 'file', path: rules.path, encoding: 'base64', content: Buffer.from(content).toString('base64'),
  }
  assert.equal(await archiveMerged(42, api, dir), false)
  pr.merged = true
  assert.equal(await archiveMerged(42, api, dir), false)
  content = proposal.content
  pr.head.sha = 'a'.repeat(40)
  assert.equal(await archiveMerged(42, api, dir), false)
  pr.head.sha = commit
  assert.equal(await archiveMerged(42, api, dir), true)
  assert.equal(await archiveMerged(42, api, dir), false)
  assert.match(readFileSync(join(dir, '42/openspec/specs/island-contracts/spec.md'), 'utf8'), /Local outcome/)
})

test('browser handoffs keep the goal, evidence and next action within the excerpt budget', () => {
  const full = 'Overview\n' + '🌊'.repeat(2200) + '\nBlocked on route tests\n' +
    '🌐'.repeat(3000) + '\nNext check rails'
  const notes = taskExcerpt(full)
  assert(Array.from(notes).length <= 1200)
  assert(!notes.includes('\uFFFD'))
  assert.match(notes, /^Overview[^]*Blocked on route tests[^]*Next check rails$/)
  assert.equal(taskExcerpt('small'), 'small')
})
