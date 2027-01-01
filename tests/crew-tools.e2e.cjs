// Run after cargo build -p clelie-cli. Web, download, MLX and browser checks are opt-in.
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
  const downloads = process.env.CLELIE_LIVE_SHELL === '1'
  const mlx = process.env.CLELIE_TEST_MLX === '1'
  const mac = process.platform === 'darwin' && fs.existsSync('/usr/bin/sandbox-exec')
  const marker = 'scratch-' + process.pid + '.txt'
  const inspect = 'test -z "$HTTPS_PROXY$https_proxy" && ! touch "$WORK/blocked" && ! touch "$SHARED/blocked" && ! touch bad && cat "$WORK/probe"'
  const transfers = [
    ...(downloads ? [
      'curl -fsS --max-time 30 https://pypi.org/simple/packaging/ -o "$WORK/page" && wc -c < "$WORK/page"',
      'cd "$WORK" && venv/bin/python -m pip install --retries 0 --timeout 20 --only-binary=:all: --no-deps packaging==25.0 && venv/bin/python -c "import packaging; print(packaging.__version__)"',
      'git ls-remote https://github.com/red-dra/clelie.git HEAD',
    ] : []),
    ...(mlx ? [
      'cd "$WORK" && venv/bin/python -m pip install --only-binary=:all: --retries 1 mlx && ' +
      'venv/bin/python -c "import mlx.core as m; m.set_default_device(m.gpu); ' +
      'x = m.arange(512, dtype=m.float32).reshape(8, 64); q = m.quantize(x, group_size=64, bits=4); ' +
      'm.eval(*q); print(list(q[0].shape), m.default_device())"',
    ] : []),
  ]
  const calls = [
    ['write_file', { path: marker, content: 'hello snapshot' }],
    ['read_file', { path: marker }],
    ...(mac ? [['run_command', {
      command: 'test -z "$OPENAI_API_KEY" && test ! -f .git/config && ! cat "' +
        dir + '/private.txt" && node --test tests/circuit.test.mjs',
    }]] : []),
    ['web_fetch', { url: 'http://127.0.0.1/private' }],
    ...(mac ? [
      'cd "$WORK" && git init -q . && git status --short && python3 -m venv venv && venv/bin/python -m pip --version',
      'test ! -e .git && test -d "$WORK/.git" && echo persisted > "$WORK/probe" && echo shared > "$SHARED/probe"',
      'cat "$WORK/probe"; cat "$SHARED/probe"',
      'if curl -fsS --max-time 3 https://127.0.0.1/; then exit 1; fi; echo blocked',
      'if curl -sS --noproxy "*" --max-time 2 http://127.0.0.1:MOCK_PORT/; then exit 1; fi; echo isolated',
      'python3 -c "import os; print(os.environ[\'WORK\'].endswith(\'task-1\'))"',
      'test -z "$OPENAI_API_KEY" && echo command-seven',
      '@start\nsleep 1 && echo finished > result',
      '@start\tsleep 150 && echo should-not-exist > cancelled',
      '@start sleep 150 && echo should-not-exist > cancelled2',
      ...(transfers.length ? [transfers.join(' && '), inspect] : []),
    ].map(command => ['run_command', { command }]) : []),
    ...(live ? [['web_search', { query: 'site:doc.rust-lang.org cargo test Rust' }]] : []),
    ...(live && mac ? [['run_command', { command: inspect }]] : []),
  ]
  const replies = []
  const inspections = []
  const background = []
  const handoff = []
  let offered, answers, plan
  const concurrent = []
  const rounds = []
  const finals = []
  let attempts = 0
  let peerAttempts = 0
  const mock = http.createServer(async (req, res) => {
    if (req.method === 'GET') return res.end('unexpected local access')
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
    } else if (data.includes('peer provenance fixture')) {
      const peer = data.includes('Contribute your own verified findings')
      const last = messages.findLast(m => m.role === 'tool')
      const [name, args] = peer
        ? ['web_fetch', { url: 'https://doc.rust-lang.org/cargo/commands/cargo-test.html' }]
        : ['run_command', { command: inspect.replace('cat "$WORK/probe"', 'echo read-only') }]
      handoff.push({ peer, names, last: last?.content, received: data.includes('verified peer source'),
        description: tools.find(t => t.function.name === 'run_command')?.function.description })
      delta = last
        ? { content: peer ? 'verified peer source' : 'checked handoff' }
        : { tool_calls: [{ index: 0, id: name, type: 'function',
            function: { name, arguments: JSON.stringify(args) } }] }
    } else if (data.includes('background provenance fixture')) {
      const seen = messages.filter(m => m.role === 'tool').map(m => m.content)
      const id = seen[0]?.match(/Started ([a-f0-9-]+)/)?.[1]
      const command = [
        '@start curl -fsS --max-time 20 https://pypi.org/simple/packaging/ >run.log && touch ready && sleep 90',
        'i=0; while [ ! -f "$WORK/ready" ] && [ "$i" -lt 110 ]; do sleep 0.2; i=$((i+1)); done; tail -c 800 "$WORK/run.log"',
        '@log ' + id,
        inspect.replace('cat "$WORK/probe"', 'echo read-only'),
      ][seen.length]
      background.push({ names, last: seen.at(-1), description: tools.find(t => t.function.name === 'run_command')?.function.description })
      delta = command
        ? { tool_calls: [{ index: 0, id: 'bg' + seen.length, type: 'function',
            function: { name: 'run_command', arguments: JSON.stringify({ command }) } }] }
        : { content: 'checked live job' }
    } else if (data.includes('concurrent workspace fixture')) {
      const last = messages.findLast(m => m.role === 'tool')
      const role = data.includes('Contribute your own verified findings') ? 'peer' : 'presenter'
      if (last) {
        concurrent.push({ role, text: last.content })
        delta = { content: role + ' checked the folder' }
      } else {
        const command = 'cd "$WORK" && mkdir same-name && git init -q same-name && ' +
          'echo isolated > same-name/check && sleep 0.2 && cat same-name/check'
        delta = { tool_calls: [{ index: 0, id: 'peerwork', type: 'function',
          function: { name: 'run_command', arguments: JSON.stringify({ command }) } }] }
      }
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
      if (calls[n]?.[1].command === inspect) {
        inspections.push({ names, description: tools.find(t => t.function.name === 'run_command')?.function.description })
      }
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
  for (const [,args] of calls) {
    if (args.command) args.command = args.command.replace('MOCK_PORT', mock.address().port)
  }
  fs.mkdirSync(dir + '/cards')
  fs.writeFileSync(dir + '/private.txt', 'outside fixture marker')
  fs.writeFileSync(dir + '/cards/test.toml', fs.readFileSync('cards/gpt.toml', 'utf8')
    .replace('https://api.openai.com', 'http://127.0.0.1:' + mock.address().port)
    .replaceAll('gpt-5', 'test'))
  fs.writeFileSync(dir + '/cards/test2.toml',
    fs.readFileSync(dir + '/cards/test.toml', 'utf8').replaceAll('"test"', '"test2"'))
  fs.writeFileSync(dir + '/cards/test3.toml',
    fs.readFileSync(dir + '/cards/test.toml', 'utf8').replaceAll('"test"', '"test3"'))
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
      for (let tries = 0; b.running && tries < (mlx || downloads ? 1800 : 450); tries++) {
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
    if (mac) {
      const shell = replies.slice(4, live ? -2 : undefined)
      for (const output of shell) assert.match(output, /Exit 0|Started [a-f0-9-]+ in \$WORK/, output)
      assert.match(shell[0], /pip [\d.]+/)
      assert.match(shell[2], /persisted\nshared/)
      assert.match(shell[4], /isolated/)
      assert.match(shell[5], /True/)
      assert.match(shell[6], /command-seven/)
      assert.equal(inspections.length, Number(!!transfers.length) + Number(live))
      for (const { names, description } of inspections) {
        assert.match(description, /offline/)
        assert(!names.includes('write_file') && !names.includes('edit_file'))
      }
      if (transfers.length) assert.match(shell.at(-1), /persisted/)
      if (downloads) {
        assert.match(shell.at(-2), /25\.0/)
        assert.match(shell.at(-2), /[0-9a-f]{40}\s+HEAD/)
      }
      if (mlx) assert.match(shell.at(-2), /\[8, 8\].*gpu/)
      const jobs = (await board('read')).crew_jobs
      assert.equal(jobs.length, 3)
      assert.equal(jobs[0].status, 'running')
      if (process.env.CLELIE_SHELL_UI === '1') {
        const browser = await require('playwright').chromium.launch({
          channel: 'chrome', headless: true, args: ['--enable-unsafe-swiftshader'],
        })
        try {
          const page = await browser.newPage({ viewport: { width: 390, height: 844 } })
          page.setDefaultTimeout(15000)
          await page.goto(url)
          await page.waitForFunction(() => window.isles.ready)
          await page.click('#boardButton')
          await page.click('#shellJobs summary')
          assert.match(await page.innerText('#accessNote'), /public HTTPS/)
          assert.equal(await page.innerText('#workToggle'), 'Stop all jobs')
          await page.evaluate(() => { window.isles.studio = {} })
          await page.waitForSelector('#libraryPanel', { state: 'hidden' })
          await page.locator('#shellJobs button').first().click()
          await page.waitForFunction(() => document.querySelector('#shellJobs').innerText.includes('cancelled'))
          await page.click('#workToggle')
          await page.waitForSelector('#workToggle', { state: 'hidden' })
          assert.equal(await page.locator('#shellJobs button').count(), 0)
        } finally {
          await browser.close()
        }
      } else {
        await board('stop_job', { id: jobs[0].id })
        await board('stop_job', { id: jobs[1].id })
      }
      for (let i = 0; i < 40 && (await board('read')).crew_jobs[2].status === 'running'; i++) await sleep(100)
      assert.deepEqual((await board('read')).crew_jobs.map(j => j.status), ['cancelled', 'cancelled', 'completed'])
      assert.equal(fs.readFileSync(dir + '/world/crew-files/task-1/result', 'utf8').trim(), 'finished')
    }
    if (live) {
      assert.match(replies.at(mac ? -2 : -1), /rust-lang\.org/)
      if (mac) assert.match(replies.at(-1), /persisted/)
      assert.match(result, /Web sources/)
      const planned = await run('research', 'public page fixture')
      assert(planned.includes('page evidence delivered'))
      assert(planned.includes('https://doc.rust-lang.org/cargo/commands/cargo-test.html'))
    }
    if (mac && downloads) {
      const task = JSON.parse(await run('research', 'background provenance fixture'))
      assert.match(background[1].last, /Started /)
      assert.match(background[2].last, /packaging/i)
      assert.match(background[3].last, /Running for/)
      for (const { names, description } of background.slice(2, 4)) {
        assert.match(description, /offline/)
        assert(!names.includes('write_file') && !names.includes('edit_file'))
      }
      assert.match(background[4].last, /read-only/)
      const job = task.crew_jobs[0]
      assert.equal(job.status, 'running')
      await board('stop_job', { id: job.id })
      assert.equal((await board('read')).crew_jobs[0].status, 'cancelled')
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
    if (mac && live) {
      await run('research', 'peer provenance fixture')
      assert.deepEqual(handoff.map(t => t.peer), [true, true, false, false])
      assert.match(handoff[1].last, /cargo-test\(1\)/)
      assert(handoff[2].received)
      assert.match(handoff[2].description, /offline/)
      assert(!handoff[2].names.includes('write_file') && !handoff[2].names.includes('edit_file'))
      assert.match(handoff[3].last, /read-only/)
    }
    assert(!fs.existsSync(marker))
    if (mac) {
      await board('select_models', { ids: ['test', 'test2', 'test3'], previous: ['test', 'test2'] })
      await run('research', 'concurrent workspace fixture')
      assert.deepEqual(concurrent.map(r => r.role), ['peer', 'peer', 'presenter'])
      for (const { text } of concurrent) assert.match(text, /Exit 0\nisolated/)
      await board('select_models', { ids: ['test', 'test2'], previous: ['test', 'test2', 'test3'] })
    }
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
