import test from 'node:test'
import assert from 'node:assert/strict'
import { areas, revise, sectionLimit, ProposalRound } from '../docs/aether/proposal.js'
import { selectArea, review, submit, availableAreas, sourceHead } from '../distribution/studio/review.mjs'
import { inspect, confirmManual } from '../distribution/studio/evidence.mjs'
import { specify } from '../distribution/studio/specification.mjs'
import { launch } from '../distribution/studio/server.mjs'
import { manualSource } from './manual-source.mjs'
import { hostCall } from '../docs/aether/calls.js'

import { Automation } from '../distribution/studio/automation.mjs'
import { checkScope, validate } from '../distribution/studio/validate.mjs'
import { checkSceneAccess } from '../distribution/studio/scene-access.mjs'

const edits = [
  [{ find: '0xf0bdca', replace: '0xffaabb' }],
  [{ find: '0xffaabb', replace: '0xffbb88' }],
]
test('public source reads preserve repository checks and writes require opt-in and push access', async () => {
  const repo = { id: 1503745311, full_name: 'red-dra/clelie', private: false }
  const call = (meta) => (path) => path ? { object: { sha: 'main' } } : meta
  const allowed = { ...repo, permissions: { push: true } }
  assert.equal(await sourceHead(call(repo)), 'main')
  await assert.rejects(sourceHead(call({ ...repo, id: 3 })), /repository/)
  await assert.rejects(sourceHead(call({ ...repo, private: null })), /visibility/)
  await assert.rejects(sourceHead(call(allowed), true, false), /visibility/)
  await assert.rejects(sourceHead(call(repo), true, true), /cannot push/)
  await assert.rejects(sourceHead(call({ ...allowed, archived: true }), true, true), /cannot push/)
  assert.equal(await sourceHead(call(allowed), true, true), 'main')
})

test('manual review limits edits to one section and checks syntax without execution', () => {
  for (const area of Object.keys(areas)) {
    const selected = selectArea(area)
    assert(selected.code.length > 1000 && selected.code.length <= sectionLimit)
    checkScope({ snapshot: selected, content: selected.source }, selected.code)
  }
  assert.throws(() => selectArea('../../.env'))
  assert.throws(() => selectArea('constructor'))
  assert.throws(() => revise('x + x', [{ find: 'x', replace: 'y' }]))
  const sky = selectArea('sky')
  assert.throws(() => review(sky, [[{ find: '  building(pad, id) {', replace: 'foo' }]]))
  assert.throws(() => review(sky, [[{ find: '0xf0bdca', replace: '!@' }]]), /syntax/)
  assert.throws(
    () => review(sky, [[{ find: '  sky() {', replace: '  sky(tint = 0) {' }]]),
    /Source changed/,
  )
  for (const replace of ["window['fet'+'ch']", '\\u0066etch']) {
    assert.throws(() => review(sky, [[{ find: '0xf0bdca', replace }]]), /capability/)
  }
  const patch = review(sky, edits)
  assert(patch.diff.includes('0xffbb88'))
  assert.equal(patch.content, sky.source.replace('0xf0bdca', '0xffbb88'))
})

test('game scope distinguishes local scene objects from browser globals', () => {
  const sky = selectArea('sky')
  const sceneEdit = (code) =>
    review(sky, [[{ find: '  sky() {', replace: '  sky() {\n    ' + code }]])
  for (const code of [
    'const top = this.forms.box(); top.position.y = 2',
    'const mesh = this.sun; const group = mesh.parent',
    'const palette = { dawn: 42 }; const tint = palette["dawn"]',
    "const obj = {key: 5}; const x = obj['key']",
  ])
    assert.doesNotThrow(() => sceneEdit(code))
  for (const code of [
    'parent.frames',
    'top.name',
    'top["name"]',
    'parent?.name',
    'const browser = top',
    'const obj = {}; obj["constructor"]',
    'const obj = {}; obj["a" + "b"]',
    '{ const top = {}; } top.name',
    'const msg = "const top = {}"; top.name',
  ])
    assert.throws(() => sceneEdit(code), /capability/)
})

function sceneSnippet(code) {
  const start = 'class View { sky() {\n'
  checkSceneAccess(start + code + '\n} }', start.length, code.length)
}

test('numeric scene indices allow quoted tests and search arguments without allowing built keys', () => {
  for (const code of [
    "shades[lighting === 'night' ? 0 : 1]",
    "items[order.indexOf('dawn')]",
    "items[order.lastIndexOf('dawn') + 1]",
    "items[0 /* 'first' */]",
    "const k = order.indexOf('dawn'); items[k]",
  ])
    assert.doesNotThrow(() => sceneSnippet(code), code)
  for (const code of [
    "const obj = {}; const k = 'a' + 'b'; obj[k]",
    "const obj = {}; const k = 'a' + 'b'; const alias = k; obj[alias]",
    "const obj = {}; obj[true ? 1 : 'a' + 'b']",
    'items[order.indexOf(top.name)]',
    "items[parent.name === 'night' ? 0 : 1]",
  ])
    assert.throws(() => sceneSnippet(code), /capability/, code)
})

test('loop, catch and destructured locals stay in their lexical scopes', () => {
  for (const code of [
    'for (let top = 0; top < 2; top++) { lights[top].visible = true }',
    "for (const palette of palettes) { paint(palette['dawn']) }",
    'for (const parent in meshes) { draw(parent) }',
    'try { draw() } catch (parent) { log(parent) }',
    'try { draw() } catch ({ detail: top }) { log(top) }',
    'const { parent } = mesh; parent.add(mesh)',
    "const { color: [palette, ...top] } = mesh; paint(palette['dawn'], top.length)",
    'const f = (top = 0, {parent} = mesh) => top + parent.position.y',
    'const f = (...top) => top.length',
  ])
    assert.doesNotThrow(() => sceneSnippet(code), code)
  for (const code of [
    'for (let top = 0; top < 2; top++) {} top.name',
    'for (const { parent } of meshes) {} parent.name',
    'try { draw() } catch (parent) {} parent.name',
    'const { parent: other } = mesh; parent.name',
    'const { [top.name]: value } = mesh',
    'const f = (top = parent) => top',
    'const f = (top = 0) => top; top.name',
  ])
    assert.throws(() => sceneSnippet(code), /capability/, code)
})

test('a reviewed local palette and mesh parent lookup pass the scene smoke test', () => {
  const sky = selectArea('sky')
  const change = [
    {
      find: 'scene.add(this.dome)',
      replace: [
        'scene.add(this.dome)',
        '    const top = this.dome',
        '    const palette = { dawn: 0.05 }',
        "    const order = ['dawn', 'night']",
        "    const shades = [palette['dawn'], 0.2]",
        '    for (const { parent } of [top]) {',
        "      const lighting = order[order.indexOf('dawn')]",
        "      if (parent === scene) top.position.y = shades[lighting === 'night' ? 1 : 0]",
        '    }',
      ].join('\n'),
    },
  ]
  assert.match(validate(review(sky, [change]), revise(sky.code, change)), /Scene construction/)
})

test('briefs size optional context by bytes and never charge a model for oversized source', async () => {
  const sent = []
  const round = new ProposalRound({
    goal: '·'.repeat(980),
    area: 'materials',
    task: { notes: '—'.repeat(1780) },
    send: async ({ brief }) => {
      sent.push(brief)
      return { text: '{}' }
    },
    status: () => {},
  })
  const code = 'a'.repeat(sectionLimit)
  const member = { id: 1 }
  await round.request(member, 'Edit', { code })
  assert(Buffer.byteLength(sent[0]) <= 20000)
  assert.equal(JSON.parse(sent[0].split('\n')[1]).code, code)
  await assert.rejects(
    round.attempt(member, (p) => round.request(p, 'Edit', { code: '—'.repeat(9000) })),
    { fatal: true },
  )
  assert.equal(sent.length, 1)
  assert.equal(round.failed.size, 0)
})

test('the publisher detects stale main, uses fixed file and requires a ready PR', async () => {
  const sky = selectArea('sky')
  const pr = confirmManual(inspect(review(sky, edits), specify(sky)))
  const repo = { id: 1503745311, full_name: 'red-dra/clelie', private: true }
  await assert.rejects(() => submit(pr, () => ({ ...repo, id: 3 })), /repository/)
  await assert.rejects(() => submit(pr, () => ({ ...repo, private: false })), /visibility|cannot push/)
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
  assert(calls[3].body.body.includes(pr.evidence.file))
  assert.match(calls[3].body.body, /Maintainer confirmed the diff/)
  assert(!calls[3].body.body.includes('Independent crew review'))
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

async function reviewHost(t, publish, source = manualSource()) {
  const { server, url } = await launch(publish, null, undefined, source)
  t.after(() => server.close())
  return async (path, data = {}) =>
    (
      await fetch(url + path, {
        method: 'POST',
        headers: { origin: new URL(url).origin, 'content-type': 'application/json' },
        body: JSON.stringify(data),
      })
    ).json()
}

test('failed preflight keeps a pending diff, but an ambiguous write cannot be replayed', async (t) => {
  let attempts = 0
  const post = await reviewHost(t, async (_, __, begin) => {
    if (++attempts === 1) throw Error('Offline')
    if (attempts === 2) throw Object.assign(Error('Stale main'), { stale: true })
    begin()
    throw Error('Write interrupted')
  })
  await post('select', { area: 'sky' })
  const first = await post('review', { changes: edits })
  const key = { id: first.id }
  assert.equal((await post('submit', key)).retryable, true)
  assert.deepEqual(await post('pending'), { ...first, area: 'sky' })
  const refreshed = await post('submit', key)
  assert.equal(refreshed.retryable, true)
  assert.notEqual(refreshed.updated.id, key.id)
  assert.match(refreshed.updated.diff, /0xffbb88/)
  assert((await post('submit', key)).error)
  const latest = { id: refreshed.updated.id }
  assert.equal((await post('submit', latest)).retryable, false)
  assert.equal(await post('pending'), null)
  assert((await post('submit', latest)).error)
  const next = await post('review', { changes: [edits[0]] })
  assert(next.id, next.error)
  assert.notEqual(next.id, latest.id)
  assert.match(next.diff, /\/\/ rebased/)
  assert((await post('submit', latest)).error)
  assert.equal((await post('pending')).id, next.id)
  assert.equal(attempts, 3)
})

test('a conflicting rebase preserves the old diff and selects new main after discard', async (t) => {
  const source = manualSource()
  source.latest = () => 'conflict'
  const post = await reviewHost(
    t,
    () => {
      throw Object.assign(Error('Stale main'), { stale: true })
    },
    source,
  )
  const read = async () => (await post('select', { area: 'sky' })).code
  const original = await read()
  const first = await post('review', { changes: edits })
  const failure = await post('submit', { id: first.id })
  assert.match(failure.error, /Could not reapply/)
  assert.equal(failure.retryable, true)
  assert.deepEqual(await post('pending'), { ...first, area: 'sky' })
  assert.equal(await read(), original)
  await post('discard', { id: first.id })
  assert.equal(source.local(), 'initial')
  assert.match(await read(), /\/\/ conflict/)
  const next = await post('review', { changes: [[{ find: '0x776655', replace: '0xaaaaaa' }]] })
  assert.match(next.diff, /0x776655/)
})

test('manual selection refreshes the same area after submit or discard but pins a pending review', async (t) => {
  const source = manualSource()
  const post = await reviewHost(t, () => 'https://github.com/red-dra/clelie/pull/19', source)
  const read = async () => (await post('select', { area: 'sky' })).code
  for (const action of ['submit', 'discard']) {
    const pinned = await read()
    const { id } = await post('review', { changes: edits })
    source.revision = action
    assert.equal(await read(), pinned)
    await post(action, { id })
    assert((await read()).includes('// ' + action))
  }
})

test('skip waits for the original call to finish and fails closed if the connection drops', async () => {
  for (const disconnected of [false, true]) {
    const controller = new AbortController()
    const events = []
    const pending = Promise.withResolvers()
    const result = hostCall({ op: 'design', call: 'this-turn' }, controller.signal, async (cmd) => {
      events.push(cmd.op)
      assert.equal(cmd.call, 'this-turn')
      if (cmd.op === 'design') return pending.promise
      return {}
    }).finally(() => events.push('finished'))
    controller.abort()
    await new Promise((resolve) => setImmediate(resolve))
    assert.deepEqual(events, ['design', 'cancel_call'])
    if (disconnected) pending.reject(Error('Connection lost'))
    else pending.resolve({ skipped: true })
    await assert.rejects(
      result,
      disconnected ? { fatal: true, cancellationLost: true } : { name: 'AbortError' },
    )
  }
})

function fixtureRun({ respond, failCheck, available = ['sky', 'rules'], count = 3 } = {}) {
  const prompts = [],
    reports = [],
    uploads = [],
    ops = []
  const members = ['one', 'two', 'three', 'four', 'five']
    .slice(0, count)
    .map((id) => ({ id, model: id, name: id }))
  const data = { task: 5, limit: 2, roster: members.map((p) => p.id) }
  const item = {
    id: 5,
    text: 'Improve this world',
    passes: 0,
    status: 'permanent',
    result: 'Prior discussion about contrast',
  }
  const game = async (cmd, signal) => {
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
    const custom = await respond?.(request, signal)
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
  assert.equal(auto.state.calls, 9)
  assert.equal(auto.state.maxCalls, 12)
  const reviews = prompts.filter((p) => p.kind === 'review')
  assert.deepEqual(
    reviews.map((p) => p.slot),
    [0, 0, 1],
  )
  assert.deepEqual(
    prompts.filter((p) => p.kind === 'edit').map((p) => p.slot),
    [2, 1, 1, 0],
  )
  assert(reviews[0].code.includes('0xffaabb'))
  assert(reviews[1].code.includes('0x112233'))
  assert(uploads[0].content.includes(reviews[1].code))
  assert.match(uploads[0].test, /movement/)
  assert.match(uploads[1].test, /save round trip/)
  assert.match(reports[1], /pull\/1/)
  assert.match(reports[1], /pull\/2/)
  const plans = prompts.filter((p) => p.kind === 'plan')
  assert.match(plans[0].taskNotes, /Prior discussion/)
  assert.equal(plans[1].taskNotes, plans[0].taskNotes + '\n' + reports[0])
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
  for (const limit of [-1, 0, 1.5, Object.keys(areas).length + 1, null, '2'])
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

test('a failed planner hands off, a failed editor preserves prior edits and another model reviews', async () => {
  const { auto, data, uploads, prompts } = fixtureRun({
    count: 5,
    respond: ({ kind, slot, code }) => {
      if ((kind === 'plan' && slot === 1) || (kind === 'edit' && slot === 4))
        throw Object.assign(Error('Provider offline.'), { unavailable: true })
      if (kind === 'review') return { approve: true, finding: 'Color matches the plan' }
    },
  })
  auto.start({ ...data, limit: 1 })
  await auto.done
  assert.equal(auto.state.error, undefined)
  assert.deepEqual(
    prompts.map((p) => [p.kind, p.slot]),
    [
      ['plan', 1],
      ['plan', 2],
      ['edit', 3],
      ['edit', 4],
      ['review', 0],
    ],
  )
  assert(uploads[0].content.includes('0xffaabb'))
  assert(auto.state.log.some((s) => s.includes('Provider offline')))
})

test('lost reviewer hands the exact revision to a non-author, with no self-approval', async () => {
  for (const count of [2, 4]) {
    const { auto, data, uploads, prompts } = fixtureRun({
      count,
      respond: ({ kind, slot }) => {
        if (kind === 'review' && slot === 0)
          throw Object.assign(Error('No response.'), { unavailable: true })
      },
    })
    auto.start({ ...data, limit: 1 })
    await auto.done
    const reviews = prompts.filter((p) => p.kind === 'review')
    if (count === 2) {
      assert.equal(uploads.length, 0)
      assert.match(auto.state.error, /No available model/)
    } else {
      assert.equal(auto.state.error, undefined)
      assert.deepEqual(
        reviews.map((p) => p.slot),
        [0, 1, 1],
      )
      assert.equal(reviews[0].code, reviews[1].code)
      assert(uploads[0].content.includes(reviews[2].code))
      assert(prompts.filter((p) => p.kind === 'edit').every((p) => ![0, 1].includes(p.slot)))
    }
  }
})

test('skip only interrupts the intended model, while stop cancels the full run', async () => {
  for (const action of ['skip', 'stop']) {
    const { auto, data, uploads, ops } = fixtureRun({
      count: 4,
      respond: ({ kind, slot }, signal) => {
        if (kind === 'edit' && slot === 2)
          return new Promise((resolve, reject) => {
            signal.addEventListener('abort', () => reject(signal.reason), { once: true })
            auto.skip('obsolete-call')
            assert(!signal.aborted)
            if (action === 'stop') auto.stop()
            else auto.skip(auto.state.currentCall)
          })
      },
    })
    auto.start({ ...data, limit: 1 })
    await auto.done
    assert.equal(ops.at(-1), 'released')
    assert.equal(uploads.length, action === 'stop' ? 0 : 1)
    assert.equal(auto.state.error, action === 'stop' ? 'Stopped.' : undefined)
  }
})

test('a transport failure stops the run without giving the next model the task', async () => {
  const { auto, data, uploads, prompts } = fixtureRun({
    respond: () => {
      throw Error('Disconnected.')
    },
  })
  auto.start(data)
  await auto.done
  assert.equal(uploads.length, 0)
  assert.equal(prompts.length, 1)
  assert.match(auto.state.error, /Disconnected/)
})

test('an invalid edit cannot undo or corrupt the earlier proposal', async () => {
  const { auto, data, uploads, prompts } = fixtureRun({
    count: 5,
    respond: ({ kind, slot }) => {
      if (kind === 'edit' && slot === 4) return { edits: [{ find: '0xffaabb', replace: ')(' }] }
      if (kind === 'review') return { approve: true, finding: 'Valid syntax retained' }
    },
  })
  auto.start({ ...data, limit: 1 })
  await auto.done
  assert.equal(auto.state.error, undefined)
  assert(auto.state.log.some((s) => s.includes('syntax check failed')))
  assert(prompts.at(-1).code.includes('0xffaabb'))
  assert(uploads[0].content.includes('0xffaabb'))
})
