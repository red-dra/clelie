import test from 'node:test'
import assert from 'node:assert/strict'
import { areas, revise } from '../docs/aether/proposal.js'
import { selectArea, review, submit, availableAreas } from '../distribution/studio/review.mjs'
import { launch } from '../distribution/studio/server.mjs'

import { Automation } from '../distribution/studio/automation.mjs'
import { validate } from '../distribution/studio/validate.mjs'

const edits = [
  [{ find: '0xf0bdca', replace: '0xffaabb' }],
  [{ find: '0xffaabb', replace: '0xffbb88' }],
]
test('manual review limits edits to one section and checks syntax without execution', () => {
  for (const area of Object.keys(areas)) {
    const selected = selectArea(area)
    assert(selected.code.length > 1000 && selected.code.length < 13000)
  }
  assert.throws(() => selectArea('../../.env'))
  assert.throws(() => selectArea('constructor'))
  assert.throws(() => revise('x + x', [{ find: 'x', replace: 'y' }]))
  const sky = selectArea('sky')
  assert.throws(() => review(sky, [[{ find: '  building(pad, id) {', replace: 'foo' }]]))
  assert.throws(() => review(sky, [[{ find: '0xf0bdca', replace: '!@' }]]), /syntax/)
  const patch = review(sky, edits)
  assert(patch.diff.includes('0xffbb88'))
  assert.equal(patch.content, sky.source.replace('0xf0bdca', '0xffbb88'))
})

test('the publisher detects stale main, uses fixed file and requires a ready PR', async () => {
  const sky = selectArea('sky')
  const pr = review(sky, edits)
  const repo = { id: 1503745311, full_name: 'red-dra/clelie', private: true }
  await assert.rejects(() => submit(pr, () => ({ ...repo, id: 3 })), /repository/)
  await assert.rejects(() => submit(pr, () => ({ ...repo, private: false })), /visibility/)
  await assert.rejects(
    () => submit(pr, (path) => (path ? { object: { sha: 'outdated' } } : repo)),
    /changed/,
  )
  const calls = []
  function fixture(path, method, body) {
    if (!path) return repo
    if (path.startsWith('pulls?')) return []
    calls.push({ path, method, body })
    if (method === 'PUT')
      return { commit: { sha: 'reviewed' }, content: { path: 'docs/aether/scene.js' } }
    if (path === 'pulls')
      return {
        draft: false,
        state: 'open',
        number: 31,
        base: { repo, ref: 'main', sha: sky.base },
        head: { repo, ref: body.head, sha: 'reviewed' },
      }
    return { object: { sha: sky.base } }
  }
  const url = await submit(pr, fixture)
  assert.equal(url, 'https://github.com/red-dra/clelie/pull/31')
  assert.deepEqual(
    calls.map((c) => c.path),
    ['git/ref/heads/main', 'git/refs', 'contents/docs/aether/scene.js', 'pulls'],
  )
  assert.match(calls[1].body.ref, /^refs\/heads\/crew\/sky-/)
  assert.equal(calls[1].body.ref, 'refs/heads/' + calls[3].body.head)
  assert.equal(calls[2].body.branch, calls[3].body.head)
  assert.equal(Buffer.from(calls[2].body.content, 'base64').toString(), pr.content)
  assert.equal(calls[3].body.draft, false)
  assert.equal(calls[3].body.base, 'main')
  for (const wrong of [{ sha: 'stale' }, { repo: { id: 4 } }, { ref: 'wrong-branch' }]) {
    await assert.rejects(
      () =>
        submit(pr, (...args) => {
          const result = fixture(...args)
          if (args[0] === 'pulls') Object.assign(result.head, wrong)
          return result
        }),
      /could not be verified/,
    )
  }

  const duplicate = (...args) =>
    args[0].startsWith('pulls?') ? [{ head: { repo, ref: 'crew/sky-existing' } }] : fixture(...args)
  assert(!(await availableAreas(sky.base, duplicate)).includes('sky'))
  await assert.rejects(submit(pr, duplicate), /already has/)
  for (const wrong of [{ draft: true }, { draft: undefined }, { state: 'closed' }, { number: 0 }]) {
    await assert.rejects(
      submit(pr, (...args) => {
        const result = fixture(...args)
        return args[0] === 'pulls' ? { ...result, ...wrong } : result
      }),
      /could not be verified/,
    )
  }
  const before = calls.length
  await assert.rejects(
    submit(pr, fixture, () => {
      throw Error('Stopped.')
    }),
    /Stopped/,
  )
  assert(!calls.slice(before).some((c) => c.method))
})

test('reject cross-origin writes, bypass, substitution and replay', async (t) => {
  let sent = 0
  const { server, url } = await launch(() => {
    sent++
    return 'fixture'
  })
  t.after(() => server.close())
  const post = (path, data, origin = new URL(url).origin) =>
    fetch(url + path, {
      method: 'POST',
      headers: { origin, 'content-type': 'application/json' },
      body: JSON.stringify(data),
    })
  assert.equal((await post('select', { area: 'sky' }, 'https://example.test')).status, 404)
  assert.equal((await post('start', {})).status, 404)
  assert.equal((await post('submit', {})).status, 404)
  assert.equal((await post('select', { area: 'sky' })).status, 200)
  const { id } = await (await post('review', { changes: edits })).json()
  assert.equal((await post('submit', { id: 'other' })).status, 404)
  assert.equal(sent, 0)
  assert.equal((await post('submit', { id })).status, 200)
  assert.equal((await post('submit', { id })).status, 404)
  assert.equal(sent, 1)
})

function fixtureRun({ respond, failCheck, available = ['sky', 'rules'] } = {}) {
  const prompts = [],
    reports = [],
    uploads = [],
    ops = []
  const members = ['one', 'two', 'three'].map((id) => ({ id, model: id, name: id }))
  const data = { task: 5, limit: 2, roster: members.map((p) => p.id) }
  const item = { id: 5, text: 'Improve this world', passes: 0, status: 'permanent' }
  const game = async (cmd) => {
    ops.push(cmd.op)
    if (cmd.op === 'read') return { items: [item] }
    if (cmd.op === 'crew') return { members }
    if (cmd.op === 'studio_begin') return { token: 'local' }
    if (cmd.op === 'studio_step') {
      assert.equal(cmd.token, 'local')
      if (cmd.end) ops.push('released')
      else if (failCheck?.(prompts)) throw Error('Task changed.')
      if (cmd.report) reports.push(cmd.report)
      return {}
    }
    assert.equal(cmd.op, 'design')
    assert.equal(cmd.expected, members[cmd.slot].id)
    const [instruction, json] = cmd.brief.split('\n')
    const input = JSON.parse(json)
    const kind = instruction.startsWith('Choose')
      ? 'plan'
      : instruction.startsWith('Propose')
        ? 'edit'
        : 'review'
    const request = { kind, slot: cmd.slot, ...input }
    prompts.push(request)
    const custom = await respond?.(request)
    let result
    if (custom) result = custom
    else if (kind === 'plan')
      result = { area: Object.keys(input.available)[0], focus: 'Make an improvement.' }
    else if (kind === 'review')
      result = {
        approve: input.code.includes('0x112233') || input.code.includes('spark path'),
        finding: 'Review contrast',
      }
    else if (cmd.slot === 2) result = { pass: true }
    else if (input.feedback) result = { edits: [{ find: '0xffaabb', replace: '0x112233' }] }
    else
      result = {
        edits: input.area.startsWith('Sky')
          ? edits[0]
          : [{ find: 'spark trail', replace: 'spark path' }],
      }
    return { text: JSON.stringify(result) }
  }
  const auto = new Automation(
    game,
    async (proposal, _, beforeWrite) => {
      await beforeWrite()
      uploads.push(proposal)
      return 'https://github.com/red-dra/clelie/pull/' + uploads.length
    },
    async () => available,
  )
  return { auto, data, ops, reports, prompts, uploads }
}

test('two autonomous improvements rotate review, recheck the revision, run game tests and save verified links', async () => {
  const { auto, data, ops, reports, prompts, uploads } = fixtureRun()
  auto.start(data)
  assert.throws(() => auto.start(data), /already/)
  await auto.done
  assert.equal(auto.state.error, undefined)
  assert.equal(auto.state.running, false)
  assert.equal(ops.at(-1), 'released')
  assert.equal(uploads.length, 2)
  assert.equal(auto.state.calls, 10)
  assert.equal(auto.state.maxCalls, 12)
  const reviews = prompts.filter((p) => p.kind === 'review')
  assert.deepEqual(
    reviews.map((p) => p.slot),
    [0, 0, 1],
  )
  assert.deepEqual(
    prompts.filter((p) => p.kind === 'edit').map((p) => p.slot),
    [1, 2, 1, 0, 2],
  )
  assert(reviews[0].code.includes('0xffaabb'))
  assert(reviews[1].code.includes('0x112233'))
  assert(uploads[0].content.includes(reviews[1].code))
  assert.match(uploads[0].test, /movement/)
  assert.match(uploads[1].test, /save round trip/)
  assert.match(reports[1], /pull\/1/)
  assert.match(reports[1], /pull\/2/)
  assert.equal(prompts.filter((p) => p.kind === 'plan')[1].taskNotes, reports[0])
})

test('a stop, changed task, stale roster, invalid plan or unresolved review never publishes', async () => {
  for (const mode of [
    'stop',
    'task',
    'roster',
    'plan',
    'reject',
    'closed',
    'runtime',
    'mismatch',
  ]) {
    const { auto, data, uploads, ops } = fixtureRun({
      failCheck: (prompts) => mode === 'task' && prompts.length > 1,
      available: mode === 'closed' ? [] : undefined,
      respond: ({ kind }) => {
        if (mode === 'plan') return { area: '../../other', focus: 'bad' }
        if (mode === 'stop' && kind === 'review') auto.stop()
        if (mode === 'reject' && kind === 'review')
          return { approve: false, finding: 'Still wrong' }
        if (mode === 'runtime' && kind === 'edit')
          return { edits: [{ find: '0xf0bdca', replace: 'unknownColor' }] }
        if (mode === 'runtime' && kind === 'review') return { approve: true, finding: 'Looks good' }
        if (mode === 'mismatch' && kind === 'review') return { approve: 'yes' }
      },
    })
    if (mode === 'roster') data.roster.reverse()
    auto.start(data)
    await auto.done
    assert.equal(uploads.length, 0, mode)
    if (mode === 'closed' || mode === 'roster') assert.equal(auto.state.calls, 0)
    if (mode !== 'closed') assert(auto.state.error, mode)
    if (mode === 'runtime') assert.match(auto.state.error, /smoke test/)
    if (mode !== 'roster') assert.equal(ops.at(-1), 'released')
  }
})

test('automation fails closed for invalid limits, changed approved code and added capabilities', () => {
  const { auto, data } = fixtureRun()
  for (const limit of [-1, 0, 1.5, 8, null, '2'])
    assert.throws(() => auto.start({ ...data, limit }), /limit/)
  const sky = selectArea('sky')
  assert.throws(() => validate(review(sky, edits), sky.code), /differs/)
  const network = [[{ find: '0xf0bdca', replace: 'fetch("x")' }]]
  assert.throws(() => validate(review(sky, network), revise(sky.code, network[0])), /capability/)
})

test('a running discussion worker identifies the owning window without triggering a call', async () => {
  const auto = new Automation(async ({ op }) => {
    if (op === 'crew') return { members: [] }
    assert.equal(op, 'read')
    return { items: [], other_worker: { port: 44123, active: 5 } }
  })
  auto.start({ task: 5, limit: 1, roster: [] })
  await auto.done
  assert.match(auto.state.error, /port 44123/)
  assert.equal(auto.state.calls, 0)
})
