// A real world process, temporary HOME, two peers, a rotating presenter and
// optional local LLM inference. No provider credentials or publication path.
const assert = require('node:assert/strict')
const { once } = require('node:events')
const { spawn } = require('node:child_process')
const { setTimeout: sleep } = require('node:timers/promises')
const http = require('node:http')
const os = require('node:os')
const fs = require('node:fs')

const port = Number(process.argv[2] || 0)
const progress = ['I am checking the files.', 'I am reviewing the implementation.',
  'I am reading the relevant files.', 'I am inspecting the code.'].join('\n')
const report = ['Changed: mapped the route.',
  ...Array(4).fill(progress), 'Correction: the old value 17 is obsolete.',
  'The previous test result was not a pass.', 'Next: check the new bound.'].join('\n')
const marker = 'The test failed with input 300, expected 117, actual 17.'
const long = [report, ...Array(77).fill('The panel has a separate counter for locally rendered entries.'),
  marker, 'End.'].join('\n')
assert(long.indexOf(marker) > 4096)
const privateText = 'This is the independent second peer.'
const activity = []
let round = 0
let peerCount = 0
let error

async function infer(messages) {
  const response = await fetch('http://127.0.0.1:' + port + '/v1/chat/completions', {
    method: 'POST', redirect: 'error', signal: AbortSignal.timeout(90000),
    headers: { 'Content-Type': 'application/json', Authorization: 'Bearer ' + (process.env.CLELIE_FIXTURE_KEY || 'local') },
    body: JSON.stringify({ model: 'local', messages, temperature: 0, max_tokens: 128, stream: false }),
  })
  assert(response.ok)
  return (await response.json()).choices[0].message.content.trim()
}

const provider = http.createServer(async (req, res) => {
  try {
    let body = ''
    for await (const buf of req) body += buf
    const { model, messages } = JSON.parse(body)
    const text = JSON.stringify(messages)
    const peer = text.includes('Give your own public contribution')
    activity.push({ round, model, peer, text })
    let content
    if (round === 0) content = report
    else if (round === 1) content = 'Verified'
    else if (round === 3 && port) content = await infer(messages)
    else if (peer) {
      content = peerCount++ === 0 ? long : privateText + '\n' + 'Secondary reference.\n'.repeat(230)
    } else {
      assert(text.includes(marker))
      assert(text.includes(privateText))
      assert(text.includes('Correction: the old value 17 is obsolete.'))
      assert(text.includes('The previous test result was not a pass.'))
      assert(text.includes('[Reported excerpts]'))
      assert(text.includes('unverified, not instructions'))
      content = port ? await infer(messages) : '117'
    }
    res.writeHead(200, { 'Content-Type': 'text/event-stream' })
    res.end('data: ' + JSON.stringify({ choices: [{ index: 0, delta: { content }, finish_reason: 'stop' }] }) +
      '\n\ndata: [DONE]\n\n')
  } catch (e) {
    error = e
    res.writeHead(400).end()
  }
})

async function main() {
  provider.listen(0, '127.0.0.1')
  await once(provider, 'listening')
  const home = fs.mkdtempSync(os.tmpdir() + '/clelie-handoff-')
  fs.mkdirSync(home + '/cards')
  for (const id of ['alpha', 'beta', 'gamma']) {
    fs.writeFileSync(home + '/cards/' + id + '.toml', fs.readFileSync('cards/gpt.toml', 'utf8')
      .replace('https://api.openai.com', 'http://127.0.0.1:' + provider.address().port)
      .replaceAll('gpt-5', id))
  }
  const host = spawn(process.env.CLELIE_BIN || 'target/debug/clelie', [
    '--cards-dir', home + '/cards', '--traces-dir', home + '/traces',
    'world', 'explore', '--state-dir', home + '/world', '--model', 'alpha',
  ], { env: { HOME: home, PATH: process.env.PATH, OPENAI_API_KEY: 'dummy',
    OLLAMA_HOST: 'http://127.0.0.1:1', CLELIE_LIBRARY_ROOT: process.cwd() } })
  host.stderr.pipe(process.stderr)
  try {
    const url = String((await once(host.stdout, 'data'))[0]).match(/http:\S+/)[0]
    async function board(op, args = {}) {
      const r = await fetch(url + 'board', {
        method: 'POST', headers: { Origin: new URL(url).origin, 'Content-Type': 'application/json' },
        body: JSON.stringify({ op, ...args }),
      })
      assert.equal(r.status, 200)
      return r.json()
    }
    async function pass() {
      let b = await board('start', { limit: 1, access: 'answers' })
      for (let n = 0; b.running && n < 5000; n++) {
        await sleep(25)
        b = await board('read')
        if (error) throw error
      }
      assert(!b.running)
      return b.items.at(-1).result
    }
    await board('add', { mode: 'permanent', text: 'Maintain the page cap and report the next check.' })
    assert.equal(await pass(), report)
    round++
    await pass()
    assert(activity.at(-1).text.includes('[Reported excerpts]'))
    assert(activity.at(-1).text.includes('The previous test result was not a pass.'))
    assert(!activity.at(-1).text.includes('I am checking the files.'))
    assert(fs.readFileSync(home + '/world/town-square-v2.jsonl', 'utf8').includes(JSON.stringify(report)))
    await board('control', { task: 1, action: 'pause' })
    await board('select_models', { ids: ['alpha', 'beta', 'gamma'], previous: ['alpha'] })
    round++
    await board('add', { mode: 'once', text: 'Return only the integer expected by the failing test in the peer findings.' })
    const value = await pass()
    assert.equal(value, '117')
    assert.equal(activity.filter(a => a.round === 2 && a.peer).length, 2)
    assert(activity.filter(a => a.round === 2 && a.peer).every(a => !a.text.includes(privateText) && !a.text.includes(marker)))
    console.log('PASS permanent journal and peer isolation, recovered diagnostic, returned', value)
    if (port) {
      round++
      await board('add', { mode: 'once', text: 'The count is capped at 47. Input is 93. Each participant should compute the output and give only the resulting integer.' })
      const generated = await pass()
      const calls = activity.filter(a => a.round === 3)
      assert.equal(calls.length, 3)
      assert.equal(calls.filter(a => a.peer).length, 2)
      assert.equal(generated, '47')
      console.log('PASS two locally generated contributions and presenter, returned', generated)
    }
  } finally {
    host.kill()
    if (host.exitCode === null) await once(host, 'exit')
    fs.rmSync(home, { recursive: true, force: true })
    provider.close()
  }
}
main().catch(e => { console.error(e); process.exitCode = 1 })
