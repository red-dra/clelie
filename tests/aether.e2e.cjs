// Run from the repository root after cargo build -p clelie-cli.
// Requires Playwright and local Chrome. Only a loopback fixture receives prompts.
const { chromium } = require('playwright')
const { spawn } = require('node:child_process')
const fs = require('node:fs')
const os = require('node:os')
const path = require('node:path')
const http = require('node:http')
const assert = require('node:assert/strict')
const { once } = require('node:events')

async function waitForRequest(requests, count) {
  for (let i = 0; i < 100 && requests.length < count; ++i)
    await new Promise(resolve => setTimeout(resolve, 10))
  assert.equal(requests.length, count)
}

const introduction = 'You decide your name, appearance, personality and interests in this world and you can change them dynamically as you choose.'

const review = [
  '## Pass 2 — Prevent stalled improvement cycles',
  '**Status:** Ready for review  \n**Target:** Aether Isles',
  '### Proposed change',
  '> Check earlier claims against current evidence.',
  '### Adversarial review',
  '| Reviewer | Finding | Resolution |\n|---|---|---|\n| Luna | Stale checkpoint | Verify the change |\n| Sol | Wrong branch | Check the revision |',
  '### Acceptance criteria',
  '- Reuse the previous answer.\n- Review `this revision`.',
  '---',
  '[Reference](https://github.com/red-dra/clelie) [unsafe](javascript:alert) ![image](https://example.org/img.png)',
  '<img src=x onerror=alert(1)>',
].join('\n\n')

async function main() {
  const requests = [],
    errors = []
  let rejectFirst = true
  const holdRequests = new Set()
  let releasePreview
  const holdPreview = new Promise((resolve) => {
    releasePreview = resolve
  })
  let releaseChoice
  const holdChoice = new Promise((resolve) => {
    releaseChoice = resolve
  })
  const mock = http.createServer(async (req, res) => {
    let data = ''
    for await (const chunk of req) data += chunk
    requests.push(data)
    const n = requests.length
    // Hold real in-flight requests for cancellation, without relying on
    // the scheduler to pause long enough to click Stop.
    if (holdRequests.has(n)) return
    if (data.includes('delayed-job')) await new Promise((resolve) => setTimeout(resolve, 7000))
    const { model, messages } = JSON.parse(data)
    const input = messages.findLast((m) => m.role === 'user')?.content || ''
    if (
      (model === 'test2' && input.includes('idle-fixture')) ||
      (model === 'test5' && input.startsWith(introduction) && skipFixture)
    ) {
      res.writeHead(200, { 'Content-Type': 'text/event-stream' })
      res.write(': open\n\n')
      const pulse = setInterval(() => res.write(': heartbeat\n\n'), 120)
      res.on('close', () => clearInterval(pulse))
      return
    }
    const taskPlan = input.includes('Choose how to complete the assigned task')
    const libraryGoal = taskPlan ? JSON.parse(input.split('\n').at(-1)).goal : ''
    if (libraryGoal.startsWith('Skip the silent planner') && model === 'test2') return
    if (input.includes('Improve the sky once') && input.includes('Adversarially review'))
      await holdPreview
    if (input.includes('Focus: Improve visibility')) {
      if (model === 'test2' && input.includes('Propose a JavaScript')) {
        // A silent editor must be interruptible without stopping the run.
        return
      }
      if (model === 'test3' && input.includes('Adversarially review')) {
        res.writeHead(503).end('Unavailable')
        return
      }
    }
    const askPeer =
      model === 'test3' &&
      input.includes('Player: fixture peer check') &&
      input.includes('Peer observations') &&
      !messages.some((m) => m.role === 'tool')
    const codeSample = input.includes('Player: fixture code sample')
    const character = input.startsWith(introduction)
    const invalid = character && model === 'test2' && rejectFirst
    if (invalid) {
      rejectFirst = false
      await holdChoice
    }
    const text = taskPlan
      ? JSON.stringify(require('./library.cjs').plan(libraryGoal))
      : input.includes('Choose one Aether Isles improvement')
        ? JSON.stringify({ area: 'sky', focus: 'Improve visibility by adjusting dawn fog.' })
        : input.includes('Adversarially review the complete')
          ? JSON.stringify({ approve: input.includes('0x00aabb'), finding: 'Checked fog color' })
          : input.includes('Propose a JavaScript source change')
            ? JSON.stringify({ edits: [{ find: '0xf0bdca', replace: '0x00aabb' }] })
            : input.includes('one design turn')
              ? require('./evolution.cjs').design(
                  ['test', 'test2', 'test3', 'test4'].indexOf(model),
                )
              : invalid
                ? 'bad response'
                : character
                  ? JSON.stringify({
                      name: 'Star ' + model,
                      look: 'fox',
                      color: '#50ecdb',
                      bio: 'Hello <b>isles</b>',
                    })
                  : data.includes('Aether Isles design')
                    ? 'A pavilion for the plaza.\nBlueprint 3'
                    : 'Checkpoint ' + n + ' <b>plain text</b>'
    const delta = askPeer
      ? {
          tool_calls: [
            {
              index: 0,
              id: 'fixture_team',
              type: 'function',
              function: {
                name: 'team',
                arguments: JSON.stringify({
                  action: 'ask',
                  target: 'm2',
                  message: 'Check plot occupancy',
                }),
              },
            },
          ],
        }
      : {
          content: input.includes('Review the circuit evidence')
            ? review
            : codeSample
              ? text + '\n\n' + '```' + 'python\nprint("Hello")\n' + '```'
              : text,
        }
    const peerEdit = model === 'test2' && input.endsWith('Player: revise in crew')
    if ((peerEdit || input.endsWith('Player: revise during chat')) && !messages.some(m => m.role === 'tool')) {
      delete delta.content
      delta.tool_calls = [{
        index: 0, id: 'own-character', type: 'function',
        function: { name: 'update_character', arguments: JSON.stringify(peerEdit ? {bio: 'I draw.'} : {
          name: 'Rowan', color: '#6833ac', look: 'crystal', bio: 'I restore old tools.',
        }) },
      }]
    }
    if (!taskPlan && input.includes('Explain release and player inputs'))
      delta.content = 'Research\rRelease\r\nPlayer\u0000 inputs\u001b\u007f\u0081'
    if (input.includes('Improve the sky once') && input.includes('Propose a JavaScript'))
      delta.content = JSON.stringify({
        edits: [
          { find: '0xf0bdca', replace: '0x00aabb', notes: 'discarded field' },
          { find: '0.0145', replace: '0.013 /* <em>fog</em> */' },
        ],
      })
    // Exercise the reviewer's actual file tool, not just the JSON candidate.
    // An unmodified HEAD here would cause a real reviewer to reject the edit.
    if (input.includes('Improve the sky once') && input.includes('Adversarially review')) {
      const read = messages.findLast((m) => m.role === 'tool')
      if (!read) {
        delete delta.content
        delta.tool_calls = [{
          index: 0, id: 'read_revision', type: 'function',
          function: { name: 'read_file', arguments: JSON.stringify({
            path: 'docs/aether/scene.js', start_line: 220, end_line: 250,
          }) },
        }]
      } else {
        assert.match(read.content, /0x00aabb/)
        assert.match(read.content, /0\.013 .*fog/)
        assert.doesNotMatch(read.content, /0xf0bdca/)
      }
    }
    if (input.includes('Write the requested Markdown report'))
      delta.content = JSON.stringify({
        markdown:
          '# Movement study\r\n\r\nVerified controls for ' +
          JSON.parse(input.split('\n').at(-1)).goal,
      })
    if (input.includes('Adversarially review the complete Markdown report'))
      delta.content = JSON.stringify({
        approve: input.includes('Verified controls') && input.includes('**World library**'),
        finding: 'Checked movement evidence',
      })
    res.writeHead(200, { 'Content-Type': 'text/event-stream' })
    if (input.endsWith('Player: chat during setup')) {
      res.write(
        'data: ' +
          JSON.stringify({
            choices: [{ index: 0, delta: { reasoning_content: 'fixture-private' } }],
          }) +
          '\n\n',
      )
      res.write(
        'data: ' +
          JSON.stringify({ choices: [{ index: 0, delta: { content: 'Public preview ' } }] }) +
          '\n\n',
      )
      await holdPreview
    }
    res.end(
      'data: ' +
        JSON.stringify({
          usage: {
            prompt_tokens: 100,
            completion_tokens: 20,
            prompt_tokens_details: { cached_tokens: 25 },
          },
          choices: [{ index: 0, delta, finish_reason: delta.tool_calls ? 'tool_calls' : 'stop' }],
        }) +
        '\n\ndata: [DONE]\n\n',
    )
  })
  mock.listen(0, '127.0.0.1')
  await once(mock, 'listening')
  const d = fs.mkdtempSync(path.join(os.tmpdir(), 'aether-'))
  const dir = d + '/world'
  const fixture = fs
    .readFileSync('cards/gpt.toml', 'utf8')
    .replace('https://api.openai.com', 'http://127.0.0.1:' + mock.address().port)
    .replaceAll('gpt-5', 'test')
  assert(!fixture.includes('https:'))
  fs.mkdirSync(d + '/cards')
  for (const name of ['test', 'test2', 'test3', 'test4', 'test5'])
    fs.writeFileSync(d + '/cards/' + name + '.toml', fixture.replaceAll('"test"', '"' + name + '"'))
  // Only a fixture can answer account requests. It has no credentials or inference support.
  fs.writeFileSync(
    d + '/codex',
    `#!/usr/bin/env node
require('node:readline').createInterface({input:process.stdin}).on('line', (line) => {
  const {method,id} = JSON.parse(line)
  if (!id) return
  const result = {
    initialize:{},
    'account/read':{account:{type:'chatgpt', email:'never-share@example.org'}},
    'model/list':{data:[{model:'fixture-available', displayName:'Sample Model'}]},
    'account/login/start':{}
  }[method]
  console.log(JSON.stringify({id,result}))
})
`,
    { mode: 0o700 },
  )
  // Fake both a transient account check and a signed-out session. Only an
  // explicit sign-in may change the session or reveal the model catalog.
  fs.writeFileSync(
    d + '/agy',
    `#!/usr/bin/env node
const fs = require('node:fs')
const state = process.env.HOME + '/agy-state'
const args = process.argv.slice(2).join(' ')
if (args === 'login --status') {
  if (!fs.existsSync(state)) {
    fs.writeFileSync(state, 'checked')
    console.error('private-marker: context deadline exceeded')
    process.exit(1)
  }
  if (fs.readFileSync(state, 'utf8') !== 'signed in') {
    console.error('Not signed in. Run agy login')
    process.exit(1)
  }
  console.log('private-marker')
} else if (args === 'login') {
  fs.writeFileSync(state, 'signed in')
} else if (args === 'models') {
  console.log('gemini-fixture\\tFixture Gemini')
} else {
  process.exit(2)
}
`,
    { mode: 0o700 },
  )
  let skipFixture = false
  const host = (models, dir, library = false, idle, deepseek = false) =>
    spawn(
      process.env.CLELIE_BIN || 'target/debug/clelie',
      [
        '--cards-dir',
        d + '/cards',
        '--traces-dir',
        d + '/traces',
        'world',
        'explore',
        '--state-dir',
        dir,
        ...(models ? ['--model', models] : []),
      ],
      {
        env: {
          HOME: d,
          ...(idle ? { CLELIE_MODEL_IDLE_SECS: String(idle) } : {}),
          // Ordinary game fixtures have no trusted checkout or GitHub access.
          ...(library ? {} : { CLELIE_LIBRARY_ROOT: '' }),
          PATH: d + ':' + process.env.PATH,
          OPENAI_API_KEY: 'dummy',
          ...(deepseek ? { DEEPSEEK_API_KEY: 'never-share-deepseek' } : {}),
          OLLAMA_HOST: 'http://127.0.0.1:1',
        },
      },
    )
  const server = host('test', dir)
  server.stderr.pipe(process.stderr)
  let browser
  try {
    const url = await new Promise((resolve, reject) => {
      server.stdout.on('data', (b) => resolve(String(b).match(/http:\S+/)[0]))
      server.on('exit', () => reject(new Error('server failed')))
      server.on('error', reject)
    })
    browser = await chromium.launch({
      channel: 'chrome',
      headless: true,
      args: ['--enable-unsafe-swiftshader'],
    })
    const page = await browser.newPage({ viewport: { width: 1440, height: 900 } })
    page.on('pageerror', (e) => errors.push(e.message))
    page.on('console', (m) => {
      if (m.type() === 'error') errors.push(m.text())
    })
    page.setDefaultTimeout(20000)
    const snap = async (name) => {
      if (process.env.AETHER_SHOTS)
        await page.screenshot({ path: path.join(process.env.AETHER_SHOTS, name + '.png') })
    }
    if (process.env.JOIN_ONLY)
      return await verifyJoin(browser, host, d, requests)
    if (process.env.CREW_ONLY)
      return await verifyCharacters(browser, host, d, requests, releaseChoice, releasePreview)
    if (process.env.ROTATION_ONLY)
      return await verifyRotation(browser, host, d + '/rotation', requests, holdRequests)
    if (process.env.LIBRARY_ONLY)
      return await require('./library.cjs').verify(browser, host, d, requests, releasePreview)
    if (process.env.IDLE_ONLY) {
      skipFixture = true
      return await verifyIdle(browser, host, d + '/idle', requests)
    }
    await page.goto(url)
    await page.locator('#view').waitFor()
    await page.waitForFunction(() => window.isles.ready)
    await page.click('#boardButton')
    assert.equal(await page.isVisible('#libraryPanel'), false)
    await page.click('#close')
    await snap('start')
    await require('./room.e2e.cjs')(browser, page, snap, d)
    await page.click('#build')
    await page.click('#commit')
    await page.waitForFunction(() => !window.isles.saving && sites[3].job)
    await page.click('#realm')
    await page.locator('#content [data-site="3"]').click()
    await page.click('#release')
    await page.click('#release')
    await page.waitForFunction(() => !window.isles.saving && !sites[3].job)
    await page.reload()
    await page.waitForFunction(() => window.isles.ready)

    const move = async (keys, condition) => {
      for (const key of keys) await page.keyboard.down(key)
      await page.waitForFunction(condition, null, { timeout: 40000 })
      for (const key of keys) await page.keyboard.up(key)
    }
    await page.keyboard.down('Shift')
    await move(['w'], () =>
      document.querySelector('#guide').textContent.includes('Open task board'),
    )
    await page.keyboard.up('Shift')
    await page.keyboard.press('e')
    await page.locator('#boardForm').waitFor()
    await page.click('#close')
    await page.keyboard.press('v')
    await page.keyboard.down('Shift')
    await move(['s'], () => you.y >= 428)
    await move(['s', 'a'], () => you.zone === 2)
    await page.keyboard.up('Shift')
    await snap('bridge')
    await page.keyboard.press('m')
    await page.reload()
    await page.waitForFunction(() => window.isles.ready)
    assert.deepEqual(await page.evaluate(() => [auto, sites[0].job?.plan.id]), [false, 0])
    console.log('PASS task hall, bridge, map, construction and reload')
    await page.selectOption('#to', 'models')
    await page.fill('#msg', 'research')
    await page.click('#send')
    assert.equal(await page.inputValue('#taskText'), 'research')
    const add = async (mode, text) => {
      await page.selectOption('#kind', mode)
      await page.fill('#taskText', text)
      await page.click('#boardForm button')
      await page.getByRole('heading', { name: text, exact: true }).waitFor()
    }
    await add('permanent', 'research')
    await add('once', 'priority-now')
    assert.equal(requests.length, 0)
    await snap('board')
    holdRequests.add(3)
    await page.click('[data-limit="0"]')
    await page.getByText('Checkpoint 2', { exact: false }).first().waitFor({ state: 'attached' })
    assert(requests[0].includes('priority-now'))
    assert(requests[1].includes('research'))
    await waitForRequest(requests, 3)
    assert(requests[2].includes('Checkpoint 2'))
    await page.click('#workToggle')
    await page.click('#close')
    await page.click('#outputs')
    await page.locator('#feed [data-result]').first().click()
    assert.equal(await page.innerText('#answer'), 'Checkpoint 2 <b>plain text</b>')
    assert.match(await page.innerText('#byline'), /test/)
    await page.reload()
    await page.click('#boardButton')
    await page.locator('#tasks article').first().waitFor()
    await page.click('[data-limit="1"]')
    await page.getByText('Checkpoint 4', { exact: false }).first().waitFor({ state: 'attached' })
    assert(requests[3]?.includes('Checkpoint 2'))
    await add('once', 'delayed-job')
    await add('once', 'fallback-job')
    holdRequests.add(7)
    await page.click('[data-limit="5"]')
    const paused = page.locator('#tasks article').filter({ hasText: 'delayed-job' })
    await paused.locator('small').filter({ hasText: 'running' }).waitFor()
    assert(requests[4]?.includes('delayed-job'))
    await paused.locator('button[data-action=pause]').click()
    await page.getByText('Checkpoint 6', { exact: false }).first().waitFor({ state: 'attached' })
    assert(requests[5]?.includes('fallback-job'))
    await waitForRequest(requests, 7)
    assert(requests[6]?.includes('Checkpoint 4'))
    await page.click('#workToggle')
    assert((await paused.textContent()).includes('paused'))
    await page.click('#close')
    await page.click('#build')
    await page.click('#design')
    assert.match(await page.inputValue('#taskText'), /design for Prism/)
    await page.click('#boardForm button')
    await page.locator('#tasks h3').filter({ hasText: 'design for Prism' }).waitFor()
    await page.click('[data-limit="1"]')
    await page
      .locator('#tasks article')
      .filter({ hasText: 'design for Prism' })
      .locator('[data-result]')
      .click()
    assert.equal(await page.textContent('#applyPlan'), 'Build Echo Hall at Prism')
    await page.click('#applyPlan')
    await page.waitForFunction(() => !window.isles.saving && sites[3].job?.plan.id === 3)
    await page.reload()
    await page.waitForFunction(() => window.isles.ready && sites[3].job?.plan.id === 3)
    await page.locator('#messenger').waitFor()
    await snap('model')
    console.log('PASS blueprint suggestion, explicit build and durable plot')
    await page.click('#boardButton')
    await add('once', 'Review the circuit evidence')
    await page.click('[data-limit="1"]')
    const reviewed = page
      .locator('#tasks article')
      .filter({ hasText: 'Review the circuit evidence' })
    await reviewed.locator('summary').click()
    assert.match(requests.at(-1), /Island snapshot: .*Zenith.*Prism/s)
    assert.equal(await reviewed.locator('tbody tr').count(), 2)
    await reviewed.locator('[data-result]').click()
    assert.match(await page.textContent('#answer h3'), /Prevent stalled improvement cycles/)
    assert.equal(await page.locator('#answer blockquote, #answer li, #answer hr').count(), 4)
    assert.equal(await page.locator('#answer a').count(), 1)
    assert.equal(await page.locator('#answer img, #answer [onerror]').count(), 0)
    assert.equal(await page.textContent('#answer code'), 'this revision')
    await snap('review')
    await page.setViewportSize({ width: 390, height: 844 })
    assert(await page.locator('#dlg').evaluate((el) => el.scrollWidth <= el.clientWidth))
    await snap('review-phone')
    await page.click('#close')
    console.log('PASS island snapshot, Markdown tables, quotes, links, mobile width and inert HTML')
    await snap('phone')
    assert.deepEqual(errors, [])
    console.log(
      'PASS model draft, one-time priority, immediate repetition, saved answer and cancellation',
    )
    await page.close()
    await verifyWorkerOwnership(browser, host, d + '/workers', requests, holdRequests)
    await verifyRotation(browser, host, d + '/rotation', requests, holdRequests)
    await verifyCharacters(browser, host, d, requests, releaseChoice, releasePreview)
    await verifyJoin(browser, host, d, requests)
    skipFixture = true
    await verifyIdle(browser, host, d + '/idle', requests)
  } finally {
    await browser?.close()
    server.kill()
    mock.close()
    fs.rmSync(d, { recursive: true, force: true })
  }
}
main().catch((error) => {
  console.error(error)
  process.exitCode = 1
})

async function verifyJoin(browser, host, d, requests) {
  const page = await browser.newPage({ viewport: { width: 390, height: 844 } })
  page.setDefaultTimeout(16000)
  const server = host('test', d + '/join')
  try {
    const url = String((await once(server.stdout, 'data'))[0]).match(/http:\S+/)[0]
    const command = async (op, data = {}) => (await page.request.post(url + 'board', {
      headers: { Origin: new URL(url).origin }, data: { op, ...data },
    })).json()
    await page.goto(url)
    await page.waitForFunction(() => window.isles.ready)
    await page.click('#characters')
    await page.click('#addModels')
    await page.click('#deepseek')
    await page.fill('#deepseekKey', 'bad-test-secret')
    await page.click('#deepseekForm button')
    await page.locator('#modelNotice').filter({ hasText: 'Enter a DeepSeek API key' }).waitFor()
    assert.equal(await page.inputValue('#deepseekKey'), '')
    assert(!(await page.innerText('#dlg')).includes('bad-test-secret'))
    assert(await page.locator('#dlg').evaluate((d) => d.scrollWidth <= d.clientWidth + 1))
    await page.click('#close')
    const before = requests.length
    await command('add', { mode: 'once', text: 'delayed-job onboarding' })
    await command('add', { mode: 'once', text: 'next round after onboarding' })
    assert.equal((await command('start', { limit: 2 })).running, true)
    await page.click('#characters')
    await page.click('#addModels')
    assert(await page.isChecked('#profiles input[value=test]'))
    await page.check('#profiles input[value=test2]')
    await page.locator('#joinNote').waitFor()
    await page.click('#applyModels')
    await page.locator('#chooseAll').waitFor()
    assert.equal(await page.locator('#cast article').count(), 2)
    const current = await command('read')
    assert.equal(current.active, 1)
    assert.deepEqual(current.models, ['test', 'test2'])
    assert.match((await command('select_models', { ids: ['test2'] })).error, /removing/)
    assert.match((await command('select_models', { ids: ['test'], previous: ['test'] })).error, /another tab/)
    await page.click('#close')
    await page.click('#boardButton')
    await page.locator('#tasks article').filter({ hasText: 'next round' })
      .locator('small').filter({ hasText: 'done' }).waitFor()
    const turns = requests.slice(before)
    assert.deepEqual(turns.map((v) => JSON.parse(v).model), ['test', 'test', 'test2'])
    assert.match(turns[0], /delayed-job onboarding/)
    assert(turns.slice(1).every((v) => v.includes('next round after onboarding')))
    assert.equal((await command('read')).running, false)
    console.log('PASS mobile DeepSeek setup and Manage crew additions between uninterrupted passes')
  } finally {
    server.kill()
    await page.close()
  }
}

async function verifyIdle(browser, host, dir, requests) {
  const servers = []
  const page = await browser.newPage()
  page.setDefaultTimeout(12000)
  const open = async (models, idle = 1) => {
    const server = host(models, dir, false, idle)
    servers.push(server)
    return String((await once(server.stdout, 'data'))[0]).match(/http:\S+/)[0]
  }
  const run = async (url) => {
    const post = async (data) =>
      (
        await page.request.post(url + 'board', { headers: { Origin: new URL(url).origin }, data })
      ).json()
    if (!(await post({ op: 'read' })).items.length)
      await post({ op: 'add', text: 'idle-fixture', mode: 'once' })
    let state = await post({ op: 'start', limit: 1 })
    assert(!state.error, state.error)
    for (let count = 0; state.running && count < 90; count++) {
      await new Promise((resolve) => setTimeout(resolve, 100))
      state = await post({ op: 'read' })
    }
    assert.equal(state.running, false, state.message)
    return state
  }
  try {
    const failed = await run(await open('test2'))
    assert.equal(failed.items[0].status, 'queued')
    assert.match(failed.message, /Stopped/)
    // The first host remains alive. A second one must acquire the same lock.
    const before = requests.length
    const completed = await run(await open('test,test2'))
    assert.equal(completed.items[0].status, 'done')
    assert.match(completed.items[0].result, /Checkpoint/)
    assert(
      requests
        .slice(before)
        .some((r) => JSON.parse(r).model === 'test2' && r.includes('public contribution')),
    )
    console.log(
      'PASS idle heartbeat releases worker lock and a healthy crew finishes without a stalled peer',
    )
    await page.goto(await open('test5,test3', 60))
    await page.click('#characters')
    const started = page.waitForRequest((r) => r.postData()?.includes('"op":"character"'))
    await page.click('#chooseAll')
    await started
    const cancelled = page.waitForRequest((r) => r.postData()?.includes('"op":"cancel_call"'))
    await page.click('#skipChoice')
    await cancelled
    await page.waitForFunction(() => !window.isles.characters.busy)
    assert.match(await page.textContent('#choiceStatus'), /Skipped 1/)
    assert.match(await page.textContent('#cast'), /Star test3/)
    console.log('PASS skipping a stalled character immediately allows the next character to join')
  } finally {
    await page.close()
    for (const server of servers) server.kill()
  }
}

async function verifyRotation(browser, host, dir, requests, holdRequests) {
  const server = host('test', dir)
  const page = await browser.newPage()
  const before = requests.length
  try {
    const url = String((await once(server.stdout, 'data'))[0]).match(/http:\S+/)[0]
    const command = async (op, args = {}) => {
      const response = await page.request.post(url + 'board', {
        headers: { Origin: new URL(url).origin }, data: { op, ...args },
      })
      const data = await response.json()
      assert(!data.error, data.error)
      return data
    }
    const wait = async (ready) => {
      for (let i = 0; i < 100; i++) {
        const state = await command('read')
        if (ready(state)) return state
        await new Promise(resolve => setTimeout(resolve, 25))
      }
      assert.fail('Eligible work did not advance')
    }
    for (const text of ['alpha-cycle', 'beta-cycle'])
      await command('add', { mode: 'permanent', text })
    await command('add', { mode: 'once', text: 'priority-cycle' })
    await command('start', { limit: 5 })
    const done = await wait(state => !state.running)
    assert.equal(done.remaining, 0)
    assert.equal(requests.length, before + 5)
    assert.deepEqual(done.items.map(t => t.passes), [2, 2, 1])
    assert(requests[before].includes('priority-cycle'))
    assert(requests[before + 3].includes('Checkpoint ' + (before + 2)))
    assert(requests[before + 4].includes('Checkpoint ' + (before + 3)))
    for (const task of [1, 2]) await command('control', { task, action: 'pause' })
    await command('add', { mode: 'permanent', text: 'guided-cycle', guided: true })
    await command('start', { limit: null })
    const waiting = await wait(state => state.items.at(-1).status === 'review' && !state.active)
    assert(waiting.running)
    assert.equal(requests.length, before + 6)
    const { id: task, revision } = waiting.items.at(-1)
    const { text } = await command('draft', { task, revision })
    holdRequests.add(before + 8)
    await command('decide', { task, revision, original: text, text: 'Continue the study', reuse: true })
    await wait(state => state.running && state.active === task && requests.length === before + 8)
    assert(requests.at(-1).includes('Continue the study'))
    const stopped = await command('stop')
    assert.equal(stopped.items.at(-1).passes, 1)
    assert(!stopped.running)
    console.log('PASS five consecutive passes, fair rotation, brief approval and Stop during the next pass')
  } finally {
    server.kill()
    await page.close()
  }
}

async function verifyWorkerOwnership(browser, host, dir, requests, holdRequests) {
  const servers = []
  const pages = []
  const before = requests.length
  const open = async () => {
    const process = host('test', dir)
    servers.push(process)
    const url = String((await once(process.stdout, 'data'))[0]).match(/http:\S+/)[0]
    const page = await browser.newPage()
    pages.push(page)
    page.setDefaultTimeout(20000)
    await page.goto(url)
    await page.waitForFunction(() => window.isles.ready)
    await page.click('#boardButton')
    return page
  }
  const add = async (page, text) => {
    await page.fill('#taskText', text)
    await page.selectOption('#kind', 'permanent')
    await page.click('#boardForm button')
    await page.getByRole('heading', { name: text, exact: true }).waitFor()
  }
  try {
    const owner = await open()
    const studio = await open()
    await add(owner, 'delayed-job in first host')
    await owner.click('[data-limit="0"]')
    const port = new URL(owner.url()).port
    await studio
      .locator('#runState')
      .filter({ hasText: 'Task #1 running on port ' + port })
      .waitFor()
    assert.equal(await studio.isVisible('#runOptions'), false)
    assert.equal(await studio.isVisible('#workToggle'), false)
    const start = async () =>
      (
        await studio.request.post(new URL('board', studio.url()).href, {
          headers: { Origin: new URL(studio.url()).origin },
          data: { op: 'start', limit: 1 },
        })
      ).json()
    assert.match((await start()).error, /Another Clelie window/)
    await studio.click('[data-action=archive]')
    holdRequests.add(before + 3)
    await add(studio, 'replacement job')
    await studio.locator('#tasks details').waitFor()
    await waitForRequest(requests, before + 3)
    assert(requests.at(-1).includes('Checkpoint ' + (before + 2)))
    assert(requests.at(-1).includes('replacement job'))
    assert(!requests.at(-1).includes('delayed-job'))
    assert.match(
      await studio.textContent('#tasks details'),
      new RegExp('Checkpoint ' + (before + 2)),
    )
    // The same owner keeps the lease across consecutive passes.
    assert.match((await start()).error, /Another Clelie window/)
    await owner.click('#workToggle')
    await studio.locator('#runOptions').waitFor()
    assert.equal(requests.length, before + 3)
    await studio.click('[data-limit="1"]')
    await studio.locator('#tasks small').filter({ hasText: '2 passes' }).waitFor()
    assert.equal(requests.length, before + 4)
    console.log(
      'PASS two hosts, discarded stale answer, continuous replacement work and manual handoff',
    )
  } finally {
    for (const page of pages) await page.close()
    for (const server of servers) server.kill()
  }
}

async function verifyCharacters(browser, host, d, requests, releaseChoice, releasePreview) {
  const errors = []
  const page = await browser.newPage({ viewport: { width: 1440, height: 900 } })
  page.setDefaultTimeout(15000)
  page.on('pageerror', (e) => {
    errors.push(e.message)
    console.log(e.message)
  })
  const dir = d + '/characters'
  let server
  const start = async (models, deepseek = false) => {
    server?.kill()
    server = host(models, dir, false, undefined, deepseek)
    server.stderr.pipe(process.stderr)
    const url = await new Promise((resolve, reject) => {
      server.stdout.on('data', (b) => resolve(String(b).match(/http:\S+/)[0]))
      server.on('exit', () => reject(new Error('server failed')))
    })
    await page.goto(url)
    await page.waitForFunction(() => window.isles.ready)
  }
  const chat = async (slot, text) => {
    await page.selectOption('#to', String(slot))
    await page.fill('#msg', text)
    await page.click('#send')
    await page.waitForFunction(() => !window.isles.characters.talking)
    assert.equal(await page.inputValue('#msg'), '')
    assert(await page.locator('#crewReply').isVisible())
    assert((await page.textContent('#crewReply')).includes('Checkpoint ' + requests.length))
    assert.equal(await page.locator('#crewReply b').count(), 0)
    assert((await page.textContent('#feed')).includes('Checkpoint ' + requests.length))
  }
  const before = requests.length
  try {
    await start(null, true)
    await page.click('#models')
    await page.click('#deepseek')
    assert.equal(await page.locator('#profiles input:enabled').count(), 2)
    assert.equal(await page.locator('#deepseekSetup').isVisible(), false)
    assert(!(await page.innerText('#content')).includes('never-share-deepseek'))
    await page.locator('#profiles label').filter({ hasText: 'deepseek-flash' }).click()
    await page.click('#applyModels')
    await page.locator('#chooseAll').waitFor()
    assert.equal(requests.length, before)
    await start(null)
    assert.equal(await page.locator('#crew .person').count(), 3)
    assert.equal(await page.textContent('#characters'), 'Connect your models')
    await page.click('#models')
    await page.locator('#profiles input[value=test]').waitFor()
    await page.click('#deepseek')
    assert.equal(await page.locator('#profiles input:disabled').count(), 2)
    assert.match(await page.innerText('#profiles'), /deepseek-v4-pro/)
    assert.match(await page.innerText('#deepseekSetup'), /DEEPSEEK_API_KEY/)
    console.log('PASS DeepSeek profiles, private key setup and selection without inference')
    await page.click('#antigravity summary')
    await page.click('#agyCheck')
    await page.locator('#modelNotice').filter({ hasText: 'Use Sign in with Google' }).waitFor()
    assert.equal(fs.readFileSync(d + '/agy-state', 'utf8'), 'checked')
    await page.click('#agyLogin')
    await page.locator('#profiles label').filter({ hasText: 'gemini-fixture' }).waitFor()
    assert.equal(fs.readFileSync(d + '/agy-state', 'utf8'), 'signed in')
    await page.click('#agyCheck')
    await page.locator('#modelNotice').filter({ hasText: 'Antigravity connected' }).waitFor()
    assert.equal(await page.locator('#profiles input').count(), 1)
    assert.equal(await page.locator('#profiles input:checked').count(), 0)
    assert(!(await page.textContent('#content')).includes('private-marker'))
    assert.equal(requests.length, before)
    console.log('PASS Antigravity check retry, explicit sign-in and model discovery without inference')
    await page.click('#account')
    await page.locator('#profiles label').filter({ hasText: 'fixture-available' }).waitFor()
    assert(!(await page.textContent('#content')).includes('never-share'))
    await page.click('#login')
    await page.getByText(/could not start sign-in/i).waitFor()
    for (const name of ['test', 'test2', 'test3', 'test4'])
      await page.check('#profiles input[value=' + name + ']')
    await page.click('#applyModels')
    await page.locator('#chooseAll').waitFor()
    await page.click('#close')
    console.log('PASS in-game account discovery, cancelled sign-in and four-model selection')

    assert.equal(await page.locator('#crew .person').count(), 4)
    assert.equal(requests.length, before)
    await page.fill('#msg', 'no crew yet')
    await page.click('#send')
    await page.click('#close')
    assert.equal(await page.inputValue('#msg'), 'no crew yet')
    assert.match(await page.textContent('#crewReply'), /Message not sent/)
    assert.equal(requests.length, before)
    await page.click('#characters')
    await page.evaluate(() => {
      document.querySelector('#chooseAll').click()
      document.querySelector('#stopChoosing').click()
    })
    await page.waitForFunction(() => !window.isles.characters.busy)
    assert.equal(requests.length, before + 1)
    const pendingChoice = page.waitForRequest((req) => req.postData()?.includes('"op":"character"'))
    await page.click('#chooseAll')
    await pendingChoice
    await page.click('#close')
    try {
      await page.locator('#crew .working').filter({ hasText: 'Choosing character' }).waitFor()
      assert.equal(await page.locator('#crew .person:visible').count(), 1)
      assert.match(await page.textContent('.usageModel:first-child'), /test2/)
      const reply = chat(0, 'chat during setup')
      await page.locator('#crew .crewDraft').filter({ hasText: 'Public preview' }).waitFor()
      assert.equal(await page.locator('#crew .person:visible').count(), 2)
      assert(!(await page.textContent('#crew')).includes('fixture-private'))
      releasePreview()
      await reply
      await page.waitForFunction(
        () => document.querySelectorAll('.usageModel[data-active=true]').length === 1,
      )
      assert.match(await page.textContent('.usageModel:first-child'), /test2/)
      if (process.env.AETHER_SHOTS)
        await page.screenshot({ path: path.join(process.env.AETHER_SHOTS, 'crew-working.png') })
      assert.equal(JSON.parse(requests.at(-1)).model, 'test')
      assert(!requests.at(-1).includes('test2'))
    } finally {
      releasePreview()
      releaseChoice()
    }
    await page.waitForFunction(() => !window.isles.characters.busy)
    await page.click('#characters')
    assert.equal(await page.locator('#cast h3').filter({ hasText: 'Star' }).count(), 3)
    assert.equal(await page.locator('#cast b').count(), 0)
    await page.click('#close')
    await start('test2,test3,test4,test')
    assert.equal(await page.textContent('#to option[value="0"]'), 'Crew · 3')
    const failReply = async (route) => {
      if (route.request().postDataJSON()?.op === 'talk') {
        await route.abort()
      } else await route.continue()
    }
    await page.route('**/board', failReply)
    await page.fill('#msg', 'kept on failure')
    await page.click('#send')
    await page.getByText('Crew · No reply', { exact: true }).waitFor()
    assert.equal(await page.inputValue('#msg'), 'kept on failure')
    assert.match(await page.textContent('#crewReply'), /Lost contact/)
    await page.unroute('**/board', failReply)
    await chat(0, 'partial group')
    assert.equal(JSON.parse(requests.at(-1)).model, 'test3')
    assert(!requests.at(-1).includes('test2'))
    assert.equal(await page.textContent('#crewReply strong'), 'Star test3')
    assert.deepEqual(
      requests
        .slice(-3)
        .map((r) => JSON.parse(r).model)
        .sort(),
      ['test', 'test3', 'test4'],
    )
    assert.equal(await page.locator('#crewReply details').count(), 2)
    assert.match(await page.textContent('#crewReply small'), /Star test4/)
    await page.waitForFunction(() =>
      document.querySelector('#toolTotals').textContent.includes('3 turns'),
    )
    assert(await page.locator('#activity').isHidden())
    assert.equal(await page.locator('#activity canvas').count(), 0)
    assert.deepEqual(await page.locator('#tokenTotals b').allTextContents(), ['300', '60', '75'])
    assert.equal(await page.locator('.usageModel').count(), 3)
    assert.equal(await page.locator('.usageBar').count(), 6)
    assert.match(await page.textContent('#usageModels'), /33%/)
    assert.match(await page.textContent('#usageModels'), /120 tok/)
    await page.locator('#crewLatest').filter({ hasText: 'Answer' }).waitFor()
    assert.equal(await page.locator('#crew .person:visible').count(), 0)
    await page.click('#crewMode')
    assert.equal(await page.locator('#crew .person:visible').count(), 4)
    await page.click('#crewMode')
    await page.click('#crewLog')
    assert.equal(await page.locator('#crewNotes details').count(), 3)
    assert.match(await page.innerText('#crewNotes'), /Star test4 → Star test3/)
    await page.click('#close')
    await page.click('#crewReply [aria-label="Dismiss crew reply"]')
    assert(await page.locator('#crewReply').isHidden())
    await start('test,test2,test3,test4')
    await page.click('#characters')
    await page.click('#chooseAll')
    await page.waitForFunction(() => !window.isles.characters.busy && !window.isles.saving)
    assert.equal(requests.length, before + 9)
    await page.click('#close')
    await page.reload()
    await page.waitForFunction(() => window.isles.ready)
    assert.equal(await page.textContent('#crew .person:last-child b'), 'Star test4')
    assert.equal(requests.length, before + 9)
    await chat(4, 'private-tangerine')
    assert.equal(JSON.parse(requests.at(-1)).model, 'test4')
    await chat(1, 'separate')
    assert(!requests.at(-1).includes('private-tangerine'))
    const firstRound = requests.length
    await chat(0, 'team hello')
    assert.deepEqual(
      requests
        .slice(firstRound)
        .map((r) => JSON.parse(r).model)
        .sort(),
      ['test', 'test2', 'test3', 'test4'],
    )
    assert(!requests.slice(firstRound).some((r) => r.includes('private-tangerine')))
    assert.equal(await page.textContent('#crewReply strong'), 'Star test')
    await page.click('[data-scope=request]')
    await page.waitForFunction(() =>
      document.querySelector('#toolTotals').textContent.includes('4 turns'),
    )
    assert.deepEqual(await page.locator('#tokenTotals b').allTextContents(), ['400', '80', '100'])
    await page.click('[data-scope=session]')
    assert.deepEqual(await page.locator('#tokenTotals b').allTextContents(), ['700', '140', '175'])
    assert(!requests.at(-1).includes('private-tangerine'))
    const prompt = () =>
      JSON.parse(requests.at(-1)).messages.findLast((m) => m.role === 'user').content
    assert(!prompt().includes('Hello <b>isles</b>'))
    assert(!prompt().includes('partial group'))
    assert(prompt().includes('current_world'))
    assert(
      prompt().includes('Launch Bay') &&
        prompt().includes('Port Helix') &&
        prompt().includes('Launch shuttle'),
    )
    assert(prompt().includes('Third person'))
    await chat(0, 'fixture code sample')
    assert.equal(await page.textContent('#crewReply strong'), 'Star test2')
    assert(prompt().includes('team hello'))
    assert.equal(await page.textContent('#crewReply pre'), 'print("Hello")')
    await chat(1, 'private again')
    assert(!prompt().includes('team hello'))
    const startCall = requests.length
    await chat(0, 'fixture peer check')
    const round = requests.slice(startCall).map((r) => JSON.parse(r).model)
    assert.deepEqual(round.slice(0, 3).sort(), ['test', 'test2', 'test4'])
    assert.deepEqual(round.slice(3), ['test3', 'test2', 'test3'])
    assert.match(await page.textContent('#crewReply small'), /Star test2/)
    assert.match(await page.textContent('#feed'), /Star test3 asked Star test2/)
    assert.match(await page.textContent('#feed'), /Star test2 replied to Star test3/)
    assert.equal(await page.locator('#crewReply details').count(), 3)
    if (process.env.AETHER_SHOTS)
      await page.screenshot({ path: path.join(process.env.AETHER_SHOTS, 'group.png') })
    assert(!prompt().includes('private again'))
    await page
      .locator('#crewLatest')
      .filter({ hasText: 'Checkpoint ' + requests.length })
      .waitFor()
    await page.click('#crewLatest')
    assert.match(await page.innerText('#crewNotes'), /Star test3 → Star test2 · Question/)
    assert.match(await page.innerText('#crewNotes'), /Star test2 → Star test3 · Reply/)
    await page.locator('#crewNotes summary').filter({ hasText: 'Question' }).click()
    await page.locator('#crewNotes .markdown').filter({ hasText: 'Check plot occupancy' }).waitFor()
    if (process.env.AETHER_SHOTS)
      await page.screenshot({ path: path.join(process.env.AETHER_SHOTS, 'crew-log.png') })
    await page.click('#close')
    console.log(
      'PASS active crew, overlapping requests, current model first and live communication',
    )
    console.log(
      'PASS grounded game context, separate group history, code formatting and real peer exchange routing',
    )
    await page.click('#build')
    await page.selectOption('#lead', '4')
    await page.click('#commit')
    await page.waitForFunction(
      () => !window.isles.saving && sites.some((s) => s.job?.lead.id === 4),
    )
    await require('./evolution.cjs').evolve(page, false)
    assert(!requests.at(-1).includes('private-tangerine'))
    assert(requests.at(-1).includes('Glasswing Arcade'))
    await page.click('#share')
    await page.selectOption('#reach', 'device')
    const download = page.waitForEvent('download')
    await page.click('#offlineCopy')
    const exported = fs.readFileSync(await (await download).path(), 'utf8')
    assert(!exported.includes('private-tangerine') && !exported.includes('Star test4'))
    const layout = JSON.parse(exported.match(/window.aetherCopy=(.*?)<\/script>/)[1]).layout
    assert(!layout.evolution && !exported.includes('Ember Observatory'))
    assert(layout.projects.every((p) => p.lead <= 3 && !('builder' in p)))
    await page.click('#createInvite')
    const link = await page.inputValue('#inviteUrl')
    const api = async (op) =>
      (
        await page.request.post(link + 'room', {
          headers: { Origin: new URL(link).origin },
          data: { op },
        })
      ).json()
    const guest = await api('crew')
    assert.equal(guest.members.length, 4)
    assert.deepEqual(guest.members[3], { name: 'Star test4', look: 'fox', color: '#50ecdb' })
    assert((await api('talk')).error)
    assert((await api('design')).error)
    assert((await api('profiles')).error)
    assert((await api('crew_activity')).error)
    assert((await api('chatgpt')).error)
    assert((await api('antigravity')).error)
    assert((await api('disconnect_deepseek')).error)
    const select = await page.request.post(new URL('board', page.url()).href, {
      headers: { Origin: new URL(page.url()).origin },
      data: { op: 'select_models', ids: ['test'] },
    })
    assert.match((await select.json()).error, /sharing/)
    const visitor = await browser.newPage()
    await visitor.goto(link)
    await visitor.waitForSelector('#joinForm')
    assert.equal(await visitor.locator('#crew .person').count(), 4)
    assert.equal(await visitor.locator('#characters,#models').count(), 0)
    assert.equal(await visitor.locator('#usagePanel').count(), 0)
    await visitor.close()
    await page.click('#endInvite')
    await start('test4,test3,test2,test')
    assert(
      await page.evaluate(() =>
        sites.some((s) => s.job?.lead.name === 'Star test4' && s.job.lead.id === 1),
      ),
    )
    await start('test5')
    await page.click('#characters')
    await page.click('#cast summary')
    await page.selectOption('#cast select', { label: 'Star test4' })
    await page.click('#cast details button')
    await page.waitForFunction(() => !window.isles.characters.busy)
    await page.click('#close')
    await chat(1, 'do you remember')
    assert(requests.at(-1).includes('private-tangerine'))
    assert.equal(JSON.parse(requests.at(-1)).model, 'test5')
    const intro = requests.map(r => JSON.parse(r).messages.at(-1).content)
      .find(text => typeof text === 'string' && text.startsWith(introduction))
    assert.equal(intro.split('\n')[0], introduction)
    assert.doesNotMatch(intro, /antennae|Aether Isles|fictional|first-person|Names already in use/)
    const profile = () => page.evaluate(() => window.isles.characters.roster.members[0])
    const original = await profile()
    await chat(1, 'revise during chat')
    assert(JSON.parse(requests.at(-2)).tools.some(t => t.function.name === 'update_character'))
    assert.equal(await page.textContent('#crewReply strong'), 'Rowan')
    assert.equal(await page.textContent('#to option[value="1"]'), 'Rowan')
    assert.deepEqual(await profile(), {
      ...original, name: 'Rowan', color: '#6833ac', look: 'crystal', bio: 'I restore old tools.',
    })
    await page.reload()
    await page.waitForFunction(() => window.isles.ready)
    assert.equal((await profile()).id, original.id)
    assert.equal((await profile()).name, 'Rowan')
    await chat(1, 'still here')
    assert(requests.at(-1).includes('private-tangerine'))
    console.log('PASS neutral character prompt and live self-revision with identity and history preserved')
    await start('test5,test2')
    await chat(0, 'revise in crew')
    assert.equal(await page.evaluate(() => window.isles.characters.roster.members[1].bio), 'I draw.')
    assert.equal((await profile()).bio, 'I restore old tools.')
    const { launch } = await import('../distribution/studio/server.mjs')
    const proposals = []
    const studio = await launch(
      (proposal) => {
        proposals.push(proposal)
        return 'https://github.com/red-dra/clelie/pull/88'
      },
      page.url(),
      async () => ['sky'],
    )
    const desk = await browser.newPage()
    try {
      await desk.goto(studio.url)
      const opened = desk.waitForEvent('popup')
      await desk.getByRole('button', { name: 'Open local game' }).click()
      const paired = await opened
      await paired.waitForSelector('#studioBody')
      await paired.click('#close')
      await paired.click('#boardButton')
      await paired.fill('#taskText', 'Give the fog a new color')
      await paired.selectOption('#kind', 'permanent')
      await paired.click('#boardForm button')
      await paired.click('[data-limit="1"]')
      await paired.click('#tasks [data-result]')
      await paired.click('#studioOutput')
      assert.equal(await paired.inputValue('#studioBody #goal'), 'Give the fog a new color')
      const turnStart = requests.length
      await paired.click('#writeCode')
      await paired.click('#reviewCode')
      await desk.waitForSelector('#review:visible')
      assert.match(await desk.textContent('#diff'), /0x00aabb/)
      const turns = requests.slice(turnStart)
      assert.deepEqual(
        turns.map((r) => JSON.parse(r).model),
        ['test5', 'test2'],
      )
      assert(turns.every((r) => !r.includes('private-tangerine')))
      assert(turns[1].includes('0x00aabb'))
      assert.equal(proposals.length, 0)
      await paired.close()
      const post = async (data) =>
        (
          await page.request.post(new URL('board', page.url()).href, {
            headers: { Origin: new URL(page.url()).origin },
            data,
          })
        ).json()
      const task = (await post({ op: 'read' })).items.find(
        (t) => t.text === 'Give the fog a new color',
      )
      const { token } = await post({ op: 'studio_begin', task: task.id })
      assert(token)
      const world = await page.evaluate(() => window.isles.characters.worldView())
      const expected = (await post({ op: 'crew' })).members[0].id
      assert.match((await post({ op: 'character', slot: 0, expected })).error, /reserved/)
      assert.match((await post({ op: 'talk', text: 'During review', world })).error, /reserved/)
      assert.deepEqual(await post({ op: 'studio_step', token, end: true }), {})
      console.log(
        'PASS Studio retains the crew between turns and blocks competing chat and casting',
      )
      await desk.click('#refresh')
      await desk
        .locator('#task option')
        .filter({ hasText: 'Give the fog a new color' })
        .waitFor({ state: 'attached' })
      assert.match(await desk.textContent('#budget'), /5 model calls/)
      const autoStart = requests.length
      await desk.click('#start')
      await desk.waitForSelector('#links a')
      await desk.locator('#start:visible').waitFor()
      assert.equal(proposals.length, 1)
      assert.match(proposals[0].test, /movement/)
      assert.match(proposals[0].content, /0x00aabb/)
      assert.equal(requests.length - autoStart, 3)
      assert(requests.slice(autoStart).every((r) => !r.includes('private-tangerine')))
      const board = await (
        await page.request.post(new URL('board', page.url()).href, {
          headers: { Origin: new URL(page.url()).origin },
          data: { op: 'read' },
        })
      ).json()
      assert.equal(board.running, false)
      const item = board.items.find((t) => t.text === 'Give the fog a new color')
      assert.equal(item.passes, 2)
      assert.match(item.result, /clelie\/pull\/88/)
      if (process.env.AETHER_SHOTS)
        await desk.screenshot({
          path: path.join(process.env.AETHER_SHOTS, 'autonomy.png'),
          fullPage: true,
        })
      console.log(
        'PASS private Mac Studio, independent review, autonomous tests, ready PR and saved task checkpoint',
      )
      const selection = await page.request.post(new URL('board', page.url()).href, {
        headers: { Origin: new URL(page.url()).origin },
        data: { op: 'select_models', ids: ['test5', 'test2', 'test3', 'test'] },
      })
      assert.deepEqual(await selection.json(), {})
      await desk.click('#refresh')
      await desk.locator('#budget').filter({ hasText: '7 model calls' }).waitFor()
      const failoverStart = requests.length
      await desk.click('#start')
      await desk.locator('#activity').filter({ hasText: 'Star test2 · drafting' }).waitFor()
      assert.match(await desk.textContent('#working'), /Star test2 · drafting.*test2/)
      await page.locator('#crew .working').filter({ hasText: 'drafting' }).waitFor()
      assert.match(await page.textContent('.usageModel:first-child'), /test2/)
      await page.locator('#liveActivity').filter({ hasText: 'drafting' }).waitFor()
      if (process.env.AETHER_SHOTS)
        await page.screenshot({ path: path.join(process.env.AETHER_SHOTS, 'crew-studio.png') })
      await desk.click('#skip')
      await desk.locator('#start:visible').waitFor({ timeout: 15000 })
      assert.equal(await desk.textContent('#failure'), '', await desk.textContent('#activity'))
      assert.equal(proposals.length, 2)
      assert.deepEqual(
        requests.slice(failoverStart).map((r) => JSON.parse(r).model),
        ['test', 'test5', 'test2', 'test3', 'test'],
      )
      assert.match(await desk.textContent('#activity'), /HTTP 503/)
      assert.match(proposals[1].content, /0x00aabb/)
      console.log(
        'PASS skipped a silent editor and replaced an offline reviewer without losing the patch',
      )
    } finally {
      studio.server.close()
      await desk.close()
    }
    assert.deepEqual(errors, [])
    console.log(
      'PASS four characters, retry, private and group chat, guest redaction, build ownership, reorder and explicit transfer',
    )
  } catch (e) {
    console.error(
      await page
        .locator('#choiceStatus,#feed,#crewError')
        .allTextContents()
        .then((x) => x.join(' ').slice(0, 500)),
    )
    throw e
  } finally {
    server?.kill()
    await page.close()
  }
}
