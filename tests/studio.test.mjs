import test from 'node:test'
import assert from 'node:assert/strict'
import { areas, revise } from '../docs/aether/proposal.js'
import { selectArea, review, submit } from '../distribution/studio/review.mjs'
import { launch } from '../distribution/studio/server.mjs'

const edits = [
  [{ find: '0xf0bdca', replace: '0xffaabb' }],
  [{ find: '0xffaabb', replace: '0xffbb88' }],
]
test('studio limits edits to one section and never evaluates model output', () => {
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

test('the publisher detects stale main, uses fixed file and draft only', () => {
  const sky = selectArea('sky')
  const pr = review(sky, edits)
  const repo = { id: 1503745311, full_name: 'red-dra/clelie', private: true }
  assert.throws(() => submit(pr, () => ({ ...repo, id: 3 })), /repository/)
  assert.throws(() => submit(pr, () => ({ ...repo, private: false })), /visibility/)
  assert.throws(
    () => submit(pr, (path) => (path ? { object: { sha: 'outdated' } } : repo)),
    /changed/,
  )
  const calls = []
  function fixture(path, method, body) {
    if (!path) return repo
    calls.push({ path, method, body })
    if (method === 'PUT')
      return { commit: { sha: 'reviewed' }, content: { path: 'docs/aether/scene.js' } }
    if (path === 'pulls')
      return {
        draft: true,
        number: 31,
        base: { repo, ref: 'main', sha: sky.base },
        head: { repo, ref: body.head, sha: 'reviewed' },
      }
    return { object: { sha: sky.base } }
  }
  const url = submit(pr, fixture)
  assert.equal(url, 'https://github.com/red-dra/clelie/pull/31')
  assert.deepEqual(
    calls.map((c) => c.path),
    ['git/ref/heads/main', 'git/refs', 'contents/docs/aether/scene.js', 'pulls'],
  )
  assert.match(calls[1].body.ref, /^refs\/heads\/crew\/sky-/)
  assert.equal(calls[1].body.ref, 'refs/heads/' + calls[3].body.head)
  assert.equal(calls[2].body.branch, calls[3].body.head)
  assert.equal(Buffer.from(calls[2].body.content, 'base64').toString(), pr.content)
  assert.equal(calls[3].body.draft, true)
  assert.equal(calls[3].body.base, 'main')
  for (const wrong of [{ sha: 'stale' }, { repo: { id: 4 } }, { ref: 'wrong-branch' }]) {
    assert.throws(
      () =>
        submit(pr, (...args) => {
          const result = fixture(...args)
          if (args[0] === 'pulls') Object.assign(result.head, wrong)
          return result
        }),
      /could not be verified/,
    )
  }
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
  assert.equal((await post('submit', {})).status, 404)
  assert.equal((await post('select', { area: 'sky' })).status, 200)
  const { id } = await (await post('review', { changes: edits })).json()
  assert.equal((await post('submit', { id: 'other' })).status, 404)
  assert.equal(sent, 0)
  assert.equal((await post('submit', { id })).status, 200)
  assert.equal((await post('submit', { id })).status, 404)
  assert.equal(sent, 1)
})
