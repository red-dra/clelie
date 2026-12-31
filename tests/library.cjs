// Reuse the Walk 3D host and provider fixture. GitHub is a local executable
// with an empty HOME. Only the test directory receives branch/PR records.
const fs = require('node:fs')
const { once } = require('node:events')
const { execFileSync } = require('node:child_process')
const assert = require('node:assert/strict')

exports.plan = (goal) => {
  if (goal.startsWith('Write a report'))
    return { action: 'report', reads: [{ key: 'controls', find: 'const input' }] }
  if (goal.startsWith('Explain'))
    return {
      action: 'research',
      reads: [
        { key: 'controls', find: 'const input' },
        { key: 'releaseGuide', find: 'Release example' },
      ],
    }
  if (goal.startsWith('Improve') || goal === 'Skip the silent planner')
    return {
      action: 'improve',
      area: 'sky',
      focus: 'Adjust dawn\u000b\u001bfog\rfor\u007fthe\u0085islands',
      reads: [{ key: 'signals', find: 'refresh()' }],
    }
  return { action: 'answer' }
}

exports.verify = async (browser, host, d, requests, releaseReview) => {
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
    assert.equal(await page.inputValue('#taskAccess'), 'research')
    assert.match(await page.innerText('#accessNote'), /Search the web via Exa/)
    if (process.platform === 'darwin' && fs.existsSync('/usr/bin/sandbox-exec'))
      assert.match(await page.innerText('#accessNote'), /commands and tests in a temporary copy/)
    await page.selectOption('#taskAccess', 'public_auto')
    assert.match(await page.innerText('#accessNote'), /public on GitHub/)
  }
  try {
    await open()
    assert.equal(await page.locator('#studio').count(), 0)
    await page.selectOption('#taskAccess', 'research')
    await page.fill('#taskText', 'Improve the sky once and submit a PR')
    const beforePR = requests.length
    await page.click('#assignRun')
    await page.waitForSelector('#prNeeded')
    assert.match(await page.innerText('#prNeeded'), /Choose Auto/)
    assert(await page.isDisabled('[data-limit="1"]'))
    assert.equal(requests.length, beforePR)
    await page.click('#chooseAuto')
    assert.equal(await page.inputValue('#taskAccess'), 'public_auto')
    await page.click('[data-limit="1"]')
    const checkEdits = async (selector) => {
      const changes = page.locator(selector + ' .editPair')
      await changes.nth(1).waitFor()
      assert.deepEqual(await changes.locator('.removedLine pre').allTextContents(), [
        '0xf0bdca',
        '0.0145',
      ])
      assert.deepEqual(await changes.locator('.addedLine pre').allTextContents(), [
        '0x00aabb',
        '0.013 /* <em>fog</em> */',
      ])
      assert.equal(await changes.locator('em').count(), 0)
    }
    await page.click('#taskLog > summary')
    await page.locator('#taskLog details summary').filter({ hasText: '2 proposed edits' }).click()
    await checkEdits('#taskLog')
    await page.click('#close')
    await page.click('#crewLog')
    await checkEdits('#crewNotes')
    const proposal = page.locator('#crewNotes .editProposal summary')
    await proposal.click()
    assert.match(await proposal.innerText(), /0xf0bdca → 0x00aabb/)
    await proposal.click()
    await checkEdits('#crewNotes')
    assert.equal(fs.existsSync(d + '/writes'), false)
    await page.locator('#dlg').screenshot({ path: 'target/crew-proposals.jpg' })
    await page.setViewportSize({ width: 390, height: 844 })
    assert(await page.locator('#crewNotes').evaluate((el) => el.scrollWidth <= el.clientWidth + 1))
    await page.setViewportSize({ width: 1360, height: 850 })
    releaseReview()
    await page.locator('#crewNotes summary').filter({ hasText: 'Approved' }).waitFor()
    await checkEdits('#crewNotes')
    await page.click('#close')
    await page.click('#boardButton')
    await page.waitForSelector('#tasks .taskPR')
    await page.click('[data-workspace=files]')
    await page.click('#fileSteps button:text-is("Edits")')
    await checkEdits('#fileBody')
    await page.click('#toTasks')
    console.log(
      'PASS both edits visible during review in Crew and Pass activity, then saved in Work files',
    )
    assert.equal(
      await page.getAttribute('#tasks .taskPR', 'href'),
      'https://github.com/red-dra/clelie/pull/78',
    )
    assert.match(await page.textContent('#tasks small'), /one-time · PR opened · 1 pass/)
    await page.locator('#tasks .taskPR').filter({ hasText: 'Merged' }).waitFor()
    await page.getByRole('button', { name: 'Follow up' }).first().click()
    assert.match(await page.inputValue('#taskText'), /Continue Task #1/)
    assert.equal(await page.inputValue('#taskAccess'), 'public_auto')
    await page.fill('#taskText', '')
    await page.click('#contributions summary')
    assert.match(await page.innerText('#contributions summary'), /1 merged/)
    assert.equal(await page.locator('#contributions li').count(), 1)
    assert.match(await page.innerText('#contributions ol'), /1 point$/)
    await page.click('#contributions summary')
    assert(requests.some((r) => r.includes('Propose a JavaScript') && r.includes('evolution.js')))
    assert(requests.some((raw) => JSON.parse(raw).messages.some((m) =>
      m.role === 'tool' && m.tool_call_id === 'read_revision' && m.content.includes('0x00aabb'))))
    for (const stage of ['Choose how to complete', 'Propose a JavaScript', 'Adversarially review']) {
      const request = JSON.parse(requests.find((r) => r.includes(stage)))
      const names = request.tools.map((t) => t.function.name)
      assert(names.includes('read_task') && names.includes('web_search') && names.includes('write_file'), stage)
      if (process.platform === 'darwin') assert(names.includes('run_command'), stage)
    }
    await page.click('#tasks details summary')
    assert.match(await page.innerText('#tasks details'), /Independent review/)
    assert.match(await page.innerText('#tasks details'), /Adjust dawn fog for the islands/)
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
    assert(requests.some((r) => r.includes('author_points') && r.includes('merged')))
    assert.match(await page.locator('#tasks article').first().textContent(), /World library/)
    const report = fs.readFileSync(
      d + '/library-world/workspaces/task-2/pass-1/05-delivery/output/result.md',
      'utf8',
    )
    assert.match(report, /Research\nRelease\nPlayer inputs\n\n\*\*World library\*\*/)
    assert.doesNotMatch(report, /[\x00-\x09\x0b-\x1f\x7f-\x9f]/)
    console.log(
      'PASS a research answer with stray controls saves as readable Markdown with citations',
    )
    assert.equal(
      fs
        .readFileSync(d + '/writes', 'utf8')
        .trim()
        .split('\n').length,
      3,
    )
    await page.selectOption('#taskAccess', 'public_auto')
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
    assert.equal(await page.locator('#tasks .taskPR').count(), 1)
    console.log(
      'PASS control characters are normalized before PR delivery and a lone reviewer falls back to an answer',
    )
    await page.selectOption('#kind', 'permanent')
    await page.fill('#taskText', 'Skip the silent planner for priority')
    await page.click('#saveTask')
    const standing = page.locator('#tasks article').filter({ hasText: 'for priority' })
    await standing.waitFor()
    await page.click('[data-limit="1"]')
    await page.waitForSelector('#skipTaskModel')
    await page.selectOption('#kind', 'once')
    await page.fill('#taskText', 'Priority answer')
    await page.click('#saveTask')
    const priority = page.locator('#tasks article').filter({ hasText: 'Priority answer' })
    await priority.waitFor()
    await page.click('#skipTaskModel')
    await priority.locator('details').waitFor({ state: 'attached' })
    assert.match(await priority.textContent(), /one-time · answered · no PR · 1 pass/)
    assert.match(await standing.textContent(), /permanent · worker off · 0 passes/)
    await standing.locator('[data-action=archive]').click()
    await standing.waitFor({ state: 'detached' })
    console.log('PASS a standing task yields its single pass to newly queued one-time work')
    await page.selectOption('#kind', 'permanent')
    await page.fill('#taskText', 'Improve sky continually')
    await page.click('#saveTask')
    await page.locator('#tasks article').filter({ hasText: 'Improve sky continually' }).waitFor()
    await page.click('[data-limit="1"]')
    await page.locator('#tasks .taskPR').nth(1).waitFor()
    assert.match(
      await page.locator('#tasks article').first().textContent(),
      /permanent · worker off · 1 pass/,
    )
    await open()
    await page.locator('#tasks .taskPR').nth(1).waitFor()
    await page.locator('#tasks .taskPR').filter({ hasText: 'Changes requested' }).waitFor()
    await page.click('#contributions summary')
    assert.match(await page.innerText('#contributions section'), /Check <b>contrast<\/b>/)
    assert.equal(await page.locator('#contributions b').count(), 0)
    assert.match(await page.innerText('#contributions summary'), /1 merged/)
    const beforeRefresh = requests.length
    fs.writeFileSync(d + '/maintainer-note', 'Please verify the rotated island hint.')
    await page.click('#refreshReviews')
    await page.locator('#tasks .prFeedback').filter({ hasText: 'rotated island hint' }).waitFor()
    assert.match(await page.innerText('#contributions section'), /PR comment by @maintainer/)
    assert.match(await page.innerText('#tasks'), /Open · Feedback/)
    assert.equal(await page.locator('#tasks .prFeedback img').count(), 0)
    assert.equal(requests.length, beforeRefresh)
    assert.match(await page.innerText('#contributions summary'), /1 merged/)
    await page.click('#contributions summary')
    console.log('PASS merged author point, model feedback and escaped review requests')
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
    await page.setViewportSize({ width: 1360, height: 850 })
    await page.check('#reviewFirst')
    await page.fill('#taskText', 'Improve dawn visibility')
    const before = requests.length
    const writes = () =>
      fs
        .readFileSync(d + '/writes', 'utf8')
        .trim()
        .split('\n').length
    await page.click('#assignRun')
    const review = page.locator('[data-workspace=review]')
    await review.waitFor()
    assert.equal(requests.length - before, 2)
    assert.equal(writes(), 6)
    assert(
      requests.slice(before).every((raw) => raw.includes('Crew brief') && !raw.includes('catalog')),
    )
    assert(requests.slice(before).every((raw) => raw.includes('rotated island hint')))
    for (const raw of requests.slice(before)) {
      const names = JSON.parse(raw).tools.map((t) => t.function.name)
      assert(names.includes('read_task') && names.includes('read_file') && names.includes('web_search'))
    }
    await open()
    await review.click()
    await page.waitForSelector('#approveBrief:visible')
    const path = d + '/library-world/' + (await page.textContent('#briefPath'))
    assert.equal(await page.inputValue('#briefText'), fs.readFileSync(path, 'utf8'))
    const fromDisk =
      '## Direction\n\n- Check **dawn** contrast from the bridge.\n\n|Check|Target|\n|---|---|\n|Path|Visible|\n\n<img src=x onerror=alert(1)>'
    fs.writeFileSync(path, fromDisk)
    await page.click('#approveBrief')
    await page.locator('#workNote').filter({ hasText: 'changed on disk' }).waitFor()
    await page.click('#toTasks')
    await review.click()
    await page.waitForSelector('#approveBrief:visible')
    assert.equal(await page.inputValue('#briefText'), fromDisk)
    assert.equal(await page.isVisible('#briefText'), false)
    assert.equal(await page.innerText('#briefPreview h3'), 'Direction')
    assert.equal(await page.innerText('#briefPreview li strong'), 'dawn')
    assert.equal(await page.locator('#briefPreview td').count(), 2)
    assert.equal(await page.locator('#briefPreview img').count(), 0)
    const approved =
      'Keep the island paths **visible** at dawn. Verify the skyline from Port Helix.'
    await page.click('#editBrief')
    await page.fill('#briefText', approved)
    await page.click('#editBrief')
    assert.equal(await page.innerText('#briefPreview strong'), 'visible')
    await page.screenshot({ path: 'target/brief-review.jpg' })
    await page.click('#approveBrief')
    await page.waitForSelector('#boardForm')
    assert.equal(requests.length - before, 2)
    assert.equal(writes(), 6)
    await page.click('[data-limit="1"]')
    const guided = page.locator('#tasks article').filter({ hasText: 'Improve dawn visibility' })
    await guided.locator('.taskPR').waitFor()
    assert.equal(writes(), 9)
    const delivery = requests.slice(before + 2)
    assert.equal(delivery.length, 3)
    assert(delivery.every((r) => r.includes('rotated island hint')))
    assert(delivery.every((r) => r.includes(approved) && !r.includes(fromDisk)))
    assert(delivery[1].includes('evolution.js'))
    assert(!delivery[2].includes('evolution.js'))
    await guided.locator('[data-workspace=files]').click()
    await page.locator('#fileSteps button').nth(4).waitFor()
    assert.match(await page.innerText('#fileBody'), /Ready for review/)
    assert.equal(
      await page.getAttribute('#workDelivery a:last-child', 'href'),
      'https://github.com/red-dra/clelie/pull/80/commits',
    )
    assert.equal(await page.locator('#saveFile,#publishReport').count(), 0)
    await page.click('#fileSteps button:text-is("Brief")')
    assert((await page.innerText('#fileBody')).includes(approved.replaceAll('**', '')))
    await page.click('#fileSteps button:text-is("Edits")')
    assert.match(await page.innerText('#fileBody'), /0x00aabb/)
    await page.click('#fileSteps button:text-is("Review")')
    assert.match(await page.innerText('#fileBody'), /Checked fog color/)
    await page.screenshot({ path: 'target/work-files.jpg' })
    await page.setViewportSize({ width: 390, height: 844 })
    await page.click('#fileSteps button:text-is("Research")')
    assert((await page.innerText('#fileBody')).includes(sha))
    assert(await page.locator('#dlg').evaluate((d) => d.scrollWidth <= d.clientWidth + 1))
    assert.equal(requests.length - before, 5)
    await page.click('#toTasks')
    const explanation = page.locator('#tasks article').filter({ hasText: 'Explain release' })
    await explanation.locator('[data-result]').click()
    assert.equal(await page.locator('#publishReport,#workDelivery a').count(), 0)
    assert.equal(writes(), 9)
    await page.click('#returnBoard')
    await page.selectOption('#kind', 'once')
    const addReport = async (name) => {
      const goal = 'Write a report on ' + name
      await page.fill('#taskText', goal)
      const row = page.locator('#tasks article').filter({ hasText: goal })
      await page.click('#assignRun')
      return row
    }
    fs.writeFileSync(d + '/block-report', 'hold')
    const reportTask = await addReport('walking controls')
    await reportTask.locator('[data-result]').click()
    assert.equal(await page.locator('#publishReport,#workDelivery a').count(), 0)
    fs.unlinkSync(d + '/block-report')
    await page.locator('#workDelivery a').first().waitFor()
    assert.equal(
      await page.getAttribute('#workDelivery a:last-child', 'href'),
      'https://github.com/red-dra/clelie/commit/' + 'a'.repeat(40),
    )
    assert.equal(writes(), 12)
    assert.equal(requests.length - before, 8)
    assert.equal(await page.locator('#publishReport').count(), 0)
    assert.match(await page.innerText('#answer'), /Movement study/)
    const taskId = (await page.textContent('#byline')).match(/^#(\d+)/)[1]
    const saved = fs.readFileSync(
      d + '/library-world/workspaces/task-' + taskId + '/pass-1/05-delivery/output/result.md',
      'utf8',
    )
    assert.equal(fs.readFileSync(d + '/published.md', 'utf8'), saved + '\n')
    const reviewed = JSON.parse(requests.at(-1)).messages.findLast((m) => m.role === 'user')
    assert.equal(JSON.parse(reviewed.content.split('\n').at(-1)).code, saved)
    await open()
    await reportTask.locator('.taskPR').waitFor()
    assert.equal(await explanation.locator('.taskPR').count(), 0)
    assert.equal(
      await reportTask.locator('.taskPR').getAttribute('href'),
      'https://github.com/red-dra/clelie/pull/81',
    )
    await reportTask.locator('[data-workspace=files]').click()
    await page.locator('#workDelivery a').first().waitFor()
    assert.equal(await page.locator('#saveFile,#publishReport').count(), 0)
    assert.equal(
      await page.getAttribute('#workDelivery a:first-child', 'href'),
      'https://github.com/red-dra/clelie/pull/81',
    )
    assert(await page.locator('#dlg').evaluate((d) => d.scrollWidth <= d.clientWidth + 1))
    console.log('PASS reviewed Markdown auto-committed on a one-time task and linked on mobile')
    await page.click('#toTasks')
    const oldStanding = page
      .locator('#tasks article')
      .filter({ hasText: 'Improve sky continually' })
    await oldStanding.locator('[data-action=archive]').click()
    await oldStanding.waitFor({ state: 'detached' })
    await page.selectOption('#kind', 'permanent')
    const repeatReport = await addReport('bridge navigation')
    await repeatReport.locator('.taskPR').waitFor()
    assert.equal(writes(), 15)
    await page.click('#workToggle')
    await repeatReport.locator('[data-action=archive]').click()
    await repeatReport.waitFor({ state: 'detached' })
    console.log('PASS a permanent report opens a ready PR without any publication click')
    fs.writeFileSync(d + '/block-report', 'hold')
    const paused = await addReport('paused controls')
    await paused.locator('[data-result]').waitFor()
    await paused.locator('[data-action=pause]').click()
    await paused.locator('[data-action=resume]').waitFor()
    fs.unlinkSync(d + '/block-report')
    await page
      .locator('#taskLog')
      .filter({ hasText: 'Task changed before report publication' })
      .waitFor({ state: 'attached' })
    await page.click('#workToggle')
    await paused.locator('[data-action=archive]').click()
    await paused.waitFor({ state: 'detached' })
    assert.equal(writes(), 15)
    fs.writeFileSync(d + '/block-report', 'fail')
    const failed = await addReport('offline controls')
    await page.locator('#runState').filter({ hasText: 'PR unconfirmed' }).waitFor()
    await page.locator('#workToggle').waitFor({ state: 'hidden' })
    assert.equal(writes(), 15)
    assert.equal(await failed.locator('.taskPR').count(), 0)
    assert.match(await failed.textContent(), /Movement study/)
    fs.unlinkSync(d + '/block-report')
    console.log('PASS paused and unconfirmed reports keep the document without a false PR link')
    console.log(
      'PASS brief gate, disk edits, stale approval rejection, scoped handoff and five inspectable files',
    )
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
    releaseReview()
    await page.close()
    server.kill()
  }
}

function fixture() {
  const fs = require('node:fs')
  const target = process.argv[5]
  if (target === 'graphql') {
    const query = process.argv[7]
    if (!query.startsWith('query=query { repository(')) process.exit(1)
    const repository = { databaseId: 1503745311, nameWithOwner: 'red-dra/clelie' }
    const note = process.env.HOME + '/maintainer-note'
    for (const [, n] of query.matchAll(/pullRequest\(number:(\d+)\)/g)) {
      repository['p' + n] = {
        number: Number(n),
        merged: n === '78',
        state: n === '78' ? 'MERGED' : 'OPEN',
        headRefName: 'crew/sky-test',
        headRepository: { databaseId: 1503745311 },
        baseRefName: 'main',
        reviewDecision: 'CHANGES_REQUESTED',
        latestOpinionatedReviews: {
          nodes: [{ state: 'CHANGES_REQUESTED', body: 'Check <b>contrast</b>' }],
        },
      }
      if (n === '79' && fs.existsSync(note) && query.includes('authorAssociation')) {
        Object.assign(repository['p' + n], {
          reviewDecision: 'REVIEW_REQUIRED',
          latestOpinionatedReviews: { nodes: [] },
          comments: {
            nodes: [{
              author: { login: 'maintainer' },
              authorAssociation: 'MEMBER',
              body: fs.readFileSync(note, 'utf8') + ' <img src=x onerror=alert(1)>',
            }],
          },
        })
      }
    }
    return process.stdout.write(JSON.stringify({ data: { repository } }))
  }
  const method = process.argv[7]
  const prefix = 'repos/red-dra/clelie'
  if (!target.startsWith(prefix)) process.exit(1)
  const path = target.slice(prefix.length)
  const repo = {
    id: 1503745311,
    full_name: 'red-dra/clelie',
    private: false,
    permissions: { push: true },
  }
  const output = (data) => process.stdout.write(JSON.stringify(data))
  const file = process.env.HOME + '/writes'
  if (method === 'GET') {
    if (!path) return output(repo)
    if (path === '-play') return output({ full_name: 'red-dra/clelie-play', private: false })
    if (path.endsWith('/git/ref/heads/main')) return output({ object: { sha } })
    if (path.startsWith('/pulls?')) return output([])
    if (path.startsWith('/git/matching-refs/heads/crew/report-')) {
      const flag = process.env.HOME + '/block-report'
      if (fs.existsSync(flag)) {
        if (fs.readFileSync(flag, 'utf8') === 'fail') process.exit(1)
        const until = Date.now() + 8000
        while (fs.existsSync(flag) && Date.now() < until)
          Atomics.wait(new Int32Array(new SharedArrayBuffer(4)), 0, 0, 50)
      }
      return output([])
    }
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
  if (
    path === '/git/refs' &&
    body.sha === sha &&
    /^refs\/heads\/crew\/(sky|report)-/.test(body.ref)
  )
    return output({})
  if (
    /^\/contents\/docs\/research\/[a-f0-9]{20}\.md$/.test(path) &&
    Buffer.from(body.content, 'base64').toString().includes('**World library**') &&
    !body.sha
  ) {
    fs.writeFileSync(process.env.HOME + '/published.md', Buffer.from(body.content, 'base64'))
    return output({ commit: { sha: 'a'.repeat(40) }, content: { path: path.slice(10) } })
  }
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
      head: {
        repo,
        ref: body.head,
        sha: body.head.startsWith('crew/report-') ? 'a'.repeat(40) : 'fixed',
      },
    })
  process.exit(1)
}
