// Local loopback only. Uses the real host, real offline weights and a scripted main speaker.
const { spawn, execFileSync } = require('node:child_process')
const { once } = require('node:events')
const { setTimeout: sleep } = require('node:timers/promises')
const assert = require('node:assert/strict')
const fs = require('node:fs')
const http = require('node:http')
const os = require('node:os')
const path = require('node:path')
const pack = fs.realpathSync(process.argv[2])
assert(fs.existsSync(path.join(pack, 'READY')))
const goal = 'Repair player movement across bridges'
const useful = 'Sprinting can clip through the walkway railing.'
const unrelated = 'The background sky has a new color.'
const result = ['Overview', useful, 'Maybe some noise.\n'.repeat(90), 'Verified tests ran.',
  'Next check slopes.', unrelated, 'End of report.'].join('\n')
// Kept separate from the calibration pairs in verification/context_models.py.
// The same two complete board passes run in both orders, with and without a pack.
const unseen = [
  ['Fix rapid energy depletion', 'Each cast drains two units from the tower.', 'The snow is tinted blue.'],
  ['Find why shadows disappear', 'The light camera frustum excludes distant objects.', 'The ground has a painted dark patch.'],
  ['Reduce startup crashes', 'Initialization dereferences a missing configuration.', 'Reefs have different coral shapes.'],
  ['Repair slow searches', 'The database scans every row without an index.', 'The query box is grey.'],
  ['Fix intermittent sign out', 'Refresh tokens expire after thirty seconds.', 'The logout button is near the header.'],
  ['Diagnose failed uploads', 'The server refuses large attachments.', 'The village contains a fountain.'],
  ['Restore keyboard navigation', 'Focus gets trapped inside the dialog.', 'The menu lists hotkeys.'],
  ['Improve speech recognition', 'The microphone input clips at loud volumes.', 'The clouds move horizontally.'],
  ['Fix invisible teammates', 'The multiplayer renderer culls nearby avatars.', 'Friends can select character portraits.'],
  ['Investigate stuttering playback', 'Buffer underruns delay the decoder.', 'The platform rotates slowly.'],
  ['Explain disappearing votes', 'The tally is reset when a guest leaves.', 'The ballot icon is square.'],
  ['Prevent infinite retries', 'The attempt counter resets at every callback.', 'Some flowers open during daylight.'],
]
const requests = []
let answer = result
const mock = http.createServer(async (req, res) => {
  let data = ''
  for await (const b of req) data += b
  requests.push(JSON.parse(data))
  res.writeHead(200, { 'Content-Type': 'text/event-stream' })
  const frame = { choices: [{ index: 0, delta: { content: answer }, finish_reason: 'stop' }] }
  res.end('data: ' + JSON.stringify(frame) + '\n\ndata: [DONE]\n\n')
})
function children(pid) {
  return execFileSync('pgrep', ['-P', String(pid)], { encoding: 'utf8' }).trim().split(/\s+/).map(Number)
}
async function gone(pid) {
  // Cancellation releases the request immediately, then Tokio reaps the process.
  for (let tries = 0; tries < 80; tries++) {
    try { process.kill(pid, 0) } catch (e) {
      assert.equal(e.code, 'ESRCH')
      return
    }
    await sleep(25)
  }
  assert.fail('helper still alive')
}
async function run(mode) {
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), 'context-e2e-'))
  const root = dir + '/.clelie/context/v1'
  fs.mkdirSync(path.dirname(root), { recursive: true })
  if (mode === 'models') fs.symlinkSync(pack, root)
  if (mode === 'duplicate') {
    // A simulated helper emits two plausible answers for the same request.
    // The delayed second frame must not apply to any later request.
    fs.mkdirSync(root + '/env/bin', { recursive: true })
    fs.writeFileSync(root + '/READY', '')
    fs.writeFileSync(root + '/env/bin/python', [
      '#!/bin/sh',
      'IFS= read -r frame',
      'id=$' + '{frame#*\\"id\\":\\"}',
      'id=$' + '{id%%\\"*}',
      'printf \'{"id":"%s","swap":null}\\n{"id":"%s","swap":{"drop":0,"take":1}}\\n\' "$id" "$id"',
      'IFS= read -r frame',
    ].join('\n'), { mode: 0o700 })
  }
  if (mode === 'corrupt') {
    fs.mkdirSync(root + '/TS-Ettin-68M/onnx', { recursive: true })
    fs.symlinkSync(pack + '/env', root + '/env')
    fs.writeFileSync(root + '/TS-Ettin-68M/onnx/model_8bit.onnx', 'wrong bytes')
    fs.writeFileSync(root + '/READY', '')
  }
  fs.mkdirSync(dir + '/cards')
  fs.writeFileSync(dir + '/cards/test.toml', fs.readFileSync('cards/gpt.toml', 'utf8')
    .replace('https://api.openai.com', 'http://127.0.0.1:' + mock.address().port)
    .replaceAll('gpt-5', 'test'))
  const host = spawn(process.env.CLELIE_BIN || 'target/debug/clelie', [
    '--cards-dir', dir + '/cards', '--traces-dir', dir + '/traces',
    'world', 'explore', '--state-dir', dir + '/world', '--model', 'test',
  ], { env: { PATH: process.env.PATH, HOME: dir, CLELIE_LIBRARY_ROOT: process.cwd(),
    OPENAI_API_KEY: 'dummy', OLLAMA_HOST: 'http://127.0.0.1:1' } })
  host.stderr.pipe(process.stderr)
  try {
    const url = String((await once(host.stdout, 'data'))[0]).match(/http:\S+/)[0]
    const board = async (op, args = {}) => {
      const response = await fetch(url + 'board', {
        method: 'POST', headers: { Origin: new URL(url).origin, 'Content-Type': 'application/json' },
        body: JSON.stringify({ op, ...args }),
      })
      assert.equal(response.status, 200)
      return response.json()
    }
    async function finish() {
      for (let i = 0; i < 500; ++i) {
        const b = await board('read')
        if (!b.running) return b
        await sleep(20)
      }
      assert.fail('worker did not finish')
    }
    async function pass(task = 1) {
      const count = requests.length
      await board('start', { limit: 1, access: 'answers' })
      const b = await finish()
      assert.equal(requests.length, count + 1)
      assert.equal(b.items.find(t => t.id === task).result, answer)
      return JSON.stringify(requests.at(-1).messages)
    }
    const inspect = (text, improved) => {
      for (const anchor of [goal, 'Overview', 'End of report.', 'Next check slopes.', 'Verified tests ran.'])
        assert(text.includes(anchor), 'missing ' + anchor)
      assert.equal(text.includes(useful), improved)
      assert.equal(text.includes(unrelated), !improved)
    }
    answer = result
    await board('add', { mode: 'permanent', text: goal })
    const initial = await pass()
    assert(!initial.includes(useful))
    inspect(await pass(), mode === 'models')
    if (mode === 'duplicate') {
      assert.equal(children(host.pid).length, 1)
      inspect(await pass(), false)
    }
    const original = await board('read')
    assert.equal(original.items[0].result, result)
    if (mode === 'absent' || mode === 'models') {
      let task = 1
      let wins = 0
      let losses = 0
      await board('control', { task, action: 'pause' })
      for (const [text, evidence, distractor] of unseen) {
        for (const [older, recent] of [[evidence, distractor], [distractor, evidence]]) {
          task++
          answer = result.replace(useful, older).replace(unrelated, recent)
          await board('add', { mode: 'permanent', text })
          assert(!(await pass(task)).includes(evidence))
          const prompt = await pass(task)
          assert(prompt.includes(evidence) !== prompt.includes(distractor))
          if (prompt.includes(older)) {
            if (older === evidence) wins++
            else losses++
          }
          await board('control', { task, action: 'pause' })
        }
      }
      console.log(mode, 'new pairs', { wins, losses, correct: unseen.length + wins - losses })
      if (mode === 'absent') assert.equal(wins + losses, 0)
      else assert(wins > losses && losses === 0)
      await board('control', { task: 1, action: 'resume' })
    }
    if (mode === 'models') {
      const ref = 2 * unseen.length + 2
      // Named records keep the opening and use an unseen line from the tail.
      answer = 'P'.repeat(563) + '\n' + unrelated.padEnd(136) + '\n' + useful
      await board('add', { mode: 'once', text: 'Describe controls' })
      await pass(ref)
      const source = answer
      answer = 'Isolated marker'
      await board('add', { mode: 'once', text: 'Unrelated request' })
      await pass(ref + 1)
      answer = 'Received'
      await board('add', { mode: 'once', text: goal + ' based on Task ' + ref })
      const prompt = await pass(ref + 2)
      assert(prompt.includes('P'.repeat(563)) && prompt.includes(useful))
      assert(!prompt.includes(unrelated) && !prompt.includes('Isolated marker'))
      assert.equal((await board('read')).items[ref - 1].result, source)
      answer = result
      const pids = children(host.pid)
      assert.equal(pids.length, 1)
      inspect(await pass(), true)
      assert.deepEqual(children(host.pid), pids)
      console.log('worker KiB after repeated handoffs', execFileSync('ps', ['-o', 'rss=', '-p', String(pids[0])], { encoding: 'utf8' }).trim())
      // Even an attractive older note must not displace a correction.
      answer = result.replace(unrelated, 'Correction: the railing is fixed.')
      inspect(await pass(), true)
      answer = result
      const guarded = await pass()
      assert(guarded.includes('Correction: the railing is fixed.') && !guarded.includes(useful))
      process.kill(pids[0], 'SIGSTOP')
      const before = requests.length
      await board('start', { limit: 1, access: 'answers' })
      await sleep(150)
      assert((await board('read')).active)
      await board('stop')
      await finish()
      assert.equal(requests.length, before)
      await gone(pids[0])
      inspect(await pass(), true)
      let [newPid] = children(host.pid)
      assert.notEqual(newPid, pids[0])
      if (!process.env.CLELIE_SKIP_IDLE) {
        await sleep(62000)
        await gone(newPid)
        inspect(await pass(), true)
        newPid = children(host.pid)[0]
        console.log('idle release and cold reload passed')
      }
      process.kill(newPid, 'SIGSTOP')
      inspect(await pass(), false)
      inspect(await pass(), false)
      await gone(newPid)
    }
    console.log(mode, 'passed')
  } finally {
    host.kill()
    await once(host, 'exit')
    fs.rmSync(dir, { recursive: true, force: true })
  }
}
async function main() {
  mock.listen(0, '127.0.0.1')
  await once(mock, 'listening')
  try {
    for (const mode of ['absent', 'corrupt', 'duplicate', 'models']) await run(mode)
  } finally { mock.close() }
}
main().catch(error => { console.error(error); process.exitCode = 1 })
