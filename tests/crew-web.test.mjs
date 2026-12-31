import test from 'node:test'
import assert from 'node:assert/strict'
import { citation, publicURL, readWeb, webRead } from '../distribution/studio/web.mjs'
import { runTask } from '../distribution/studio/library.mjs'

const page = 'https://doc.rust-lang.org/cargo/commands/cargo-test.html'
const topic = 'Cargo test documentation'
const response = (text, stream = false) => {
  const json = JSON.stringify({ result: { content: [{ type: 'text', text }] } })
  return new Response(stream ? 'event: message\ndata: ' + json + '\n\n' : json)
}

test('reject private, signed, malformed and oversized requests before network access', async () => {
  for (const url of [
    'http://example.org', 'file:///private', 'https://localhost', 'https://0x7f000001',
    'https://[::1]/', 'https://host.internal', 'https://example.org:8000',
    'https://user:secret@example.org/', page + '?%74oken=sensitive', page + '?X-Amz-Signature=test',
  ]) assert.equal(publicURL(url), undefined, url)
  let sent = false
  for (const query of [
    'private@example.org', 'api_key=sample', 'Bearer private', 'https://localhost/path',
    '192.168.1.2', 'sk-thisIsADummyToken', 'private\ntext', 'a'.repeat(241),
  ]) await assert.rejects(readWeb({ query }, () => { sent = true }), /private data/)
  assert.equal(sent, false)
  assert.equal(webRead({ query: topic, data: 'extra' }), false)
  assert.equal(publicURL(page + '#tests'), page)
})

test('public search uses one service, bounded plain text and actual source links', async () => {
  const results = await readWeb({ query: topic }, async (url, options) => {
    assert.equal(new URL(url).origin, 'https://mcp.exa.ai')
    assert.equal(options.redirect, 'error')
    const { params } = JSON.parse(options.body)
    assert.equal(params.name, 'web_search_exa')
    assert.equal(params.arguments.query, topic)
    return response([
      'Title: bad\nURL: https://127.0.0.1\nText: private',
      'Title: Cargo [test](x)\nURL: ' + page + '\nText: ' + 'a'.repeat(5000),
      'Title: Duplicate\nURL: ' + page + '\nText: duplicate',
    ].join('\n'), true)
  })
  assert.equal(results.length, 1)
  assert.equal(results[0].excerpt.length, 1100)
  assert.equal(citation(results[0]), '[Cargo testx](' + page + ')')
  const [read] = await readWeb({ url: page }, async (_url, options) => {
    const { params } = JSON.parse(options.body)
    assert.equal(params.name, 'crawling_exa')
    assert.deepEqual(params.arguments.urls, [page])
    return response('# Cargo\nURL: ' + page + '\n\nRuns unit tests.')
  })
  assert.equal(read.title, 'Cargo')
  assert.match(read.excerpt, /Runs unit tests/)
  await assert.rejects(readWeb({ url: page }, async () => response('Unavailable')), /No usable/)
  await assert.rejects(readWeb({ query: topic }, async () => new Response('x'.repeat(256001))), /too large/)
})

async function research(reads, web) {
  return runTask({ text: 'Research Cargo tests', access: 'research', models: ['one'], passes: 0 }, {
    library: { notes: [], read: () => assert.fail('unexpected project lookup') },
    send: async ({ brief, planning }) => {
      assert.equal(planning, true)
      assert.match(brief, /public web/)
      return { text: JSON.stringify({ action: 'research', reads }) }
    },
    status: () => {},
    web,
  })
}

test('planner delivers public evidence and deduplicated citations without GitHub', async () => {
  const requests = [{ query: topic }, { url: page }]
  const evidence = { title: 'Cargo', url: page, excerpt: 'Run tests.' }
  const result = await research(requests, async (read) => {
    assert(requests.some((r) => JSON.stringify(r) === JSON.stringify(read)))
    return [evidence]
  })
  assert.deepEqual(result.artifacts.research.queries, requests)
  assert.deepEqual(result.citations, [citation(evidence)])
  assert.deepEqual(result.artifacts.research.sources, result.citations)
  assert.deepEqual(result.research[1].results, [evidence])
  assert.equal(result.action, 'answer')
})

test('failed requests carry a visible warning and no invented source', async () => {
  const result = await research([{ query: topic }], async () => { throw Error('rate limit') })
  assert.equal(result.action, 'answer')
  assert.match(result.warning, /web sources were unavailable/)
  assert.deepEqual(result.citations, [])
  assert.equal(result.research[0].unavailable, true)
})

test('a native planner lookup survives the answer handoff with source receipts', async () => {
  const result = {title:'Cargo', url:page, excerpt:'An observation.'}
  const task = await runTask({text:'Look this up', access:'research', models:['one'], passes:0}, {
    send: async () => ({
      text: '{"action":"answer"}',
      evidence: [{result}, {result}],
    }),
    status: () => {},
  })
  assert.deepEqual(task.research, [{key:'web', results:[result]}])
  assert.deepEqual(task.artifacts.research.sources, [citation(result)])
})
