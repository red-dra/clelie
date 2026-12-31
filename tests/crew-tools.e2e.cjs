// Run after cargo build -p clelie-cli. Only the optional live check uses the public web.
const assert = require('node:assert/strict')
const { spawn } = require('node:child_process')
const { once } = require('node:events')
const fs = require('node:fs')
const http = require('node:http')
const os = require('node:os')
const { setTimeout: sleep } = require('node:timers/promises')

async function check() {
  const dir = fs.mkdtempSync(os.tmpdir() + '/clelie-tools-')
  const live = process.env.CLELIE_LIVE_WEB === '1'
  const mac = process.platform === 'darwin' && fs.existsSync('/usr/bin/sandbox-exec')
  const marker = 'scratch-' + process.pid + '.txt'
  const calls = [
    ['write_file', { path: marker, content: 'hello snapshot' }],
    ['read_file', { path: marker }],
    ...(mac ? [['run_command', {
      command: 'test -z "$OPENAI_API_KEY" && test ! -f .git/config && ! cat "' +
        dir + '/private.txt" && node --test tests/circuit.test.mjs',
    }]] : []),
    ['web_fetch', { url: 'http://127.0.0.1/private' }],
    ...(live ? [['web_search', { query: 'site:doc.rust-lang.org cargo test Rust' }]] : []),
  ]
  const replies = []
  let offered, answers, plan
  const rounds = []
  const finals = []
  let attempts = 0
  let peerAttempts = 0
  const mock = http.createServer(async (req, res) => {
    let data = ''
    for await (const part of req) data += part
    const { messages, tools = [] } = JSON.parse(data)
    const names = tools.map((t) => t.function.name)
    let delta
    if (data.includes('retry fixture') && !data.includes('Choose how to complete')) {
      if (names.length) {
        const step = messages.filter((m) => m.role === 'tool').length
        delta = { tool_calls: [{ index: 0, id: 'inspect' + step, type: 'function',
          function: { name: 'read_task', arguments: '{"id":1}' } }] }
      } else {
        finals.push({ last: messages.at(-1), data })
        delta = { content: finals.length === 1 ? '<｜｜DSML｜｜ calls>' : 'recovered answer' }
      }
    } else if (data.includes('stuck peer fixture') && data.includes('Contribute your own verified findings')) {
      peerAttempts++
      delta = { content: '<||DSML||calls>' }
    } else if (data.includes('broken fixture')) {
      attempts++
      delta = { content: '<｜｜DSML｜｜tool_calls><｜｜DSML｜｜invoke name="write_file">' }
    } else if (data.includes('cross-task fixture')) {
      const role = data.includes('Choose how to complete the assigned task') ? 'planner'
        : data.includes('Contribute your own verified findings') ? 'peer' : 'presenter'
      const seen = messages.filter((m) => m.role === 'tool').map((m) => m.content)
      const steps = [
        ['read_task', { id: 1 }],
        ['read_task', { id: 2 }],
        ['read_file', { path: marker }],
        ['write_file', { path: marker, content: role }],
      ]
      const step = steps[seen.length]
      if (step) {
        if (!seen.length) rounds.push({ role, names, data })
        delta = { tool_calls: [{ index: 0, id: 'scope' + seen.length, type: 'function',
          function: { name: step[0], arguments: JSON.stringify(step[1]) } }] }
      } else {
        rounds.find((r) => r.role === role).seen = seen
        delta = { content: role === 'planner' ? '{"action":"answer"}' : role + ' checked task 1' }
      }
    } else if (data.includes('Choose how to complete the assigned task')) {
      plan = names
      delta = { content: JSON.stringify(data.includes('public page fixture')
        ? { action: 'research', reads: [{ url: 'https://doc.rust-lang.org/cargo/commands/cargo-test.html' }] }
        : { action: 'answer' }) }
    } else if (data.includes('public page fixture')) {
      delta = { content: data.includes('cargo-test(1)') ? 'page evidence delivered' : 'missing evidence' }
    } else if (data.includes('plain fixture')) {
      answers = names
      delta = { content: 'plain response' }
    } else {
      offered ??= names
      const last = messages.filter((m) => m.role === 'tool').at(-1)
      if (last) replies.push(last.content)
      const n = replies.length
      delta = n < calls.length
        ? { tool_calls: [{ index: 0, id: 'c' + n, type: 'function',
            function: { name: calls[n][0], arguments: JSON.stringify(calls[n][1]) } }] }
        : { content: 'workspace response' }
    }
    res.writeHead(200, { 'content-type': 'text/event-stream' })
    const choice = { index: 0, delta, finish_reason: delta.tool_calls ? 'tool_calls' : 'stop' }
    res.end('data: ' + JSON.stringify({ choices: [choice] }) + '\n\ndata: [DONE]\n\n')
  })
  mock.listen(0, '127.0.0.1')
  await once(mock, 'listening')
  fs.mkdirSync(dir + '/cards')
  fs.writeFileSync(dir + '/private.txt', 'outside fixture marker')
  fs.writeFileSync(dir + '/cards/test.toml', fs.readFileSync('cards/gpt.toml', 'utf8')
    .replace('https://api.openai.com', 'http://127.0.0.1:' + mock.address().port)
    .replaceAll('gpt-5', 'test'))
  fs.writeFileSync(dir + '/cards/test2.toml',
    fs.readFileSync(dir + '/cards/test.toml', 'utf8').replaceAll('"test"', '"test2"'))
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
    async function run(access, text) {
      await board('add', { mode: 'once', text })
      let b = await board('start', { limit: 1, access })
      for (let tries = 0; b.running && tries < 450; tries++) {
        await sleep(100)
        b = await board('read')
      }
      assert(!b.running)
      return JSON.stringify(b)
    }
    const result = await run('research', 'workspace fixture')
    assert(plan.includes('read_task') && plan.includes('read_file'))
    for (const name of ['web_search', 'web_fetch', 'list_files', 'read_file', 'write_file'])
      assert(offered?.includes(name), JSON.stringify(offered))
    assert.equal(offered.includes('run_command'), mac)
    assert.equal(replies.length, calls.length, JSON.stringify(replies))
    assert.match(replies[1], /hello snapshot/)
    assert(!fs.existsSync(marker))
    if (mac) {
      assert(!replies[2].includes('outside fixture marker'))
      assert.match(replies[2], /pass 4|4 pass/)
    }
    assert.match(replies[mac ? 3 : 2], /unsafe input/)
    if (live) {
      assert.match(replies.at(-1), /rust-lang\.org/)
      assert.match(result, /Web sources/)
      const planned = await run('research', 'public page fixture')
      assert(planned.includes('page evidence delivered'))
      assert(planned.includes('https://doc.rust-lang.org/cargo/commands/cargo-test.html'))
    }
    assert.match(result, /workspace response/)
    await run('answers', 'plain fixture')
    assert.deepEqual(answers, [])
    const recovered = await run('research', 'retry fixture')
    assert.match(recovered, /recovered answer/)
    assert.equal(finals.length, 2)
    for (const { last, data } of finals) {
      assert.equal(last.role, 'user')
      assert.doesNotMatch(data, /DSML/)
    }
    await board('select_models', { ids: ['test', 'test2'], previous: ['test'] })
    const joined = await run('research', 'cross-task fixture. Continue Task 1.')
    assert.deepEqual(rounds.map((r) => r.role), ['planner', 'peer', 'presenter'])
    for (const { role, names, data, seen } of rounds) {
      assert(!data.includes('Only conversation is available'), role)
      assert(!data.includes('No tools are available on this turn'), role)
      assert(data.includes('workspace response'), role)
      for (const tool of ['read_task', 'read_file', 'write_file', 'web_search', 'web_fetch'])
        assert(names.includes(tool), role + ' missing ' + tool)
      assert.equal(names.includes('run_command'), mac)
      assert.match(seen[0], /workspace response/)
      assert.match(seen[1], /No such task/)
      assert.doesNotMatch(seen[2], /hello snapshot|planner|presenter|peer/)
      assert.match(seen[3], /wrote|written|success/i)
    }
    assert(joined.includes('presenter checked task 1'))
    assert(!fs.existsSync(marker))
    const failedPeer = JSON.parse(await run('research', 'stuck peer fixture'))
    const peerTask = failedPeer.items.find((i) => i.text === 'stuck peer fixture')
    assert.match(failedPeer.message, /after one retry/)
    assert.equal(peerAttempts, 2)
    assert.equal(peerTask.passes, 0)
    await board('control', { task: peerTask.id, action: 'pause' })
    const readOnly = JSON.parse(await run('research', 'Improve the lighting and submit PRs'))
    assert.match(readOnly.message, /Select Auto/)
    const prTask = readOnly.items.find((i) => i.text.includes('submit PRs'))
    assert.equal(prTask.passes, 0)
    await board('control', { task: prTask.id, action: 'pause' })
    await board('add', { mode: 'permanent', text: 'broken fixture' })
    let stopped = await board('start', { limit: null, access: 'research' })
    for (let i = 0; stopped.running && i < 150; i++) {
      await sleep(100)
      stopped = await board('read')
    }
    assert.equal(stopped.running, false)
    assert.match(stopped.message, /after one retry/)
    assert.equal(attempts, 2)
    assert.equal(stopped.items.find((i) => i.text === 'broken fixture').passes, 0)
    assert.doesNotMatch(JSON.stringify(stopped), /DSML/)
    assert.doesNotMatch(fs.readFileSync(dir + '/world/town-square-v2.jsonl', 'utf8'), /DSML/)
    console.log('Crew tools passed', { mac, live })
  } finally {
    host.kill()
    mock.close()
    fs.rmSync(dir, { recursive: true, force: true })
  }
}
check().catch((error) => { console.error(error); process.exitCode = 1 })
