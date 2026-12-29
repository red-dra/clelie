// Reuse the Walk 3D host and provider fixture. GitHub is a local executable
// with an empty HOME. Only the test directory receives branch/PR records.
const fs = require('node:fs')
const { once } = require('node:events')
const { execFileSync } = require('node:child_process')
const assert = require('node:assert/strict')

exports.plan = (goal) => {
  if (goal.startsWith('Explain'))
    return {
      action: 'research',
      reads: [
        { key: 'controls', find: 'const input' },
        { key: 'releaseGuide', find: 'Release example' },
      ],
    }
  if (goal.startsWith('Improve'))
    return {
      action: 'improve',
      area: 'sky',
      focus: 'Adjust dawn fog for the islands',
      reads: [{ key: 'signals', find: 'refresh()' }],
    }
  return { action: 'answer' }
}

exports.verify = async (browser, host, d, requests) => {
  const sha = execFileSync('git', ['rev-parse', 'origin/main'], { encoding: 'utf8' }).trim()
  fs.writeFileSync(
    d + '/gh',
    '#!/usr/bin/env node\nconst sha = "' + sha + '"\n' + fixture.toString() + '\nfixture()\n',
    { mode: 0o700 },
  )
  const server = host('test,test2', d + '/library-world', true)
  const url = String((await once(server.stdout, 'data'))[0]).match(/http:\S+/)[0]
  const page = await browser.newPage({ viewport: { width: 1360, height: 850 } })
  page.setDefaultTimeout(14000)
  const errors = []
  page.on('pageerror', (e) => errors.push(e.message))
  const open = async () => {
    await page.goto(url)
    await page.waitForFunction(() => window.isles.ready)
    await page.click('#boardButton')
    await page.waitForSelector('#libraryPanel')
  }
  try {
    await open()
    assert.equal(await page.locator('#studio').count(), 0)
    assert.equal(await page.inputValue('#taskAccess'), 'auto')
    await page.fill('#taskText', 'Improve the sky once')
    await page.click('#assignRun')
    await page.waitForSelector('.taskPR')
    assert.equal(
      await page.getAttribute('.taskPR', 'href'),
      'https://github.com/red-dra/clelie/pull/78',
    )
    assert.match(await page.textContent('#tasks small'), /one-time · done · 1 pass/)
    assert(requests.some((r) => r.includes('Propose a JavaScript') && r.includes('evolution.js')))
    await page.click('#tasks details summary')
    assert.match(await page.innerText('#tasks details'), /Independent review/)
    await page.screenshot({ path: 'target/library-board.jpg' })
    await page.selectOption('#taskAccess', 'research')
    await page.fill('#taskText', 'Explain release and player inputs')
    await page.click('#assignRun')
    await page
      .locator('#tasks article')
      .filter({ hasText: 'Explain release' })
      .locator('details')
      .waitFor({ state: 'attached' })
    assert(requests.some((r) => r.includes('Release example') && r.includes('KeyD')))
    assert.match(await page.locator('#tasks article').first().textContent(), /World library/)
    assert.equal(
      fs
        .readFileSync(d + '/writes', 'utf8')
        .trim()
        .split('\n').length,
      3,
    )
    await page.fill('#taskText', 'Skip the silent planner')
    await page.click('#assignRun')
    await page.waitForSelector('#skipTaskModel')
    await page.click('#skipTaskModel')
    await page
      .locator('#tasks article')
      .filter({ hasText: 'Skip the silent planner' })
      .locator('details')
      .waitFor({ state: 'attached' })
    assert.match(await page.innerText('#runState'), /Completed a pass/)
    await page.selectOption('#taskAccess', 'auto')
    await page.selectOption('#kind', 'permanent')
    await page.fill('#taskText', 'Improve sky continually')
    await page.click('#saveTask')
    await page.locator('#tasks article').filter({ hasText: 'Improve sky continually' }).waitFor()
    await page.click('[data-limit="1"]')
    await page.locator('.taskPR').nth(1).waitFor()
    assert.match(
      await page.locator('#tasks article').first().textContent(),
      /permanent · worker off · 1 pass/,
    )
    await open()
    await page.locator('.taskPR').nth(1).waitFor()
    assert.equal(await page.locator('#tasks .taskPR').count(), 2)
    assert.equal(
      fs
        .readFileSync(d + '/writes', 'utf8')
        .trim()
        .split('\n').length,
      6,
    )
    await page.setViewportSize({ width: 390, height: 844 })
    await page.screenshot({ path: 'target/library-phone.jpg' })
    assert(await page.locator('#dlg').evaluate((d) => d.scrollWidth <= d.clientWidth + 1))
    assert.deepEqual(errors, [])
    console.log(
      'PASS one Tasks screen, read-only cross-library research, both task types, independent review, simulated non-draft PRs, durable links and mobile layout',
    )
  } catch (error) {
    console.error(
      await page
        .locator('#taskLayout')
        .textContent({ timeout: 1000 })
        .catch(() => ''),
      errors,
    )
    throw error
  } finally {
    await page.close()
    server.kill()
  }
}

function fixture() {
  const fs = require('node:fs')
  const target = process.argv[5]
  const method = process.argv[7]
  const prefix = 'repos/red-dra/clelie'
  if (!target.startsWith(prefix)) process.exit(1)
  const path = target.slice(prefix.length)
  const repo = {
    id: 1503745311,
    full_name: 'red-dra/clelie',
    private: true,
    permissions: { push: true },
  }
  const output = (data) => process.stdout.write(JSON.stringify(data))
  const file = process.env.HOME + '/writes'
  if (method === 'GET') {
    if (!path) return output(repo)
    if (path === '-play') return output({ full_name: 'red-dra/clelie-play', private: false })
    if (path.endsWith('/git/ref/heads/main')) return output({ object: { sha } })
    if (path.startsWith('/pulls?')) return output([])
    if (path === '-play/contents/README.md?ref=' + sha)
      return output({
        type: 'file',
        path: 'README.md',
        encoding: 'base64',
        content: Buffer.from('Release example').toString('base64'),
      })
    process.exit(1)
  }
  const body = JSON.parse(fs.readFileSync(0, 'utf8'))
  fs.appendFileSync(file, path + '\n')
  if (path === '/git/refs' && body.sha === sha && body.ref.startsWith('refs/heads/crew/sky-'))
    return output({})
  if (
    path === '/contents/docs/aether/scene.js' &&
    Buffer.from(body.content, 'base64').toString().includes('0x00aabb')
  )
    return output({ commit: { sha: 'fixed' }, content: { path: path.slice(10) } })
  if (path === '/pulls' && body.draft === false && body.base === 'main')
    return output({
      number: 77 + fs.readFileSync(file, 'utf8').trim().split('\n').length / 3,
      state: 'open',
      draft: false,
      base: { repo, ref: 'main', sha },
      head: { repo, ref: body.head, sha: 'fixed' },
    })
  process.exit(1)
}
