// The default test intercepts all network access, including Puter. --popup
// uses the official sign-in window in a blank profile, without signing in.
const { chromium } = require('playwright')
const assert = require('node:assert/strict')
const fs = require('node:fs')
const dir = 'target/launch/'
const url = 'https://red-dra.github.io/clelie-play/live.html'
const popup = process.argv.includes('--popup')
const sdk = `
let connected=false
const design=${require('./evolution.cjs').design.toString()}
window.calls=[]
window.puter={
  auth:{
    getMonthlyUsage:async()=>({allowanceInfo:{monthUsageAllowance:10000,remaining:7500}}),
    isSignedIn:()=>connected,
    signIn:async()=>{connected=true},
    signOut:async()=>{connected=false}
  },
  ai:{
    listModels:async()=>['one','two','three','four'].map(id=>({id,provider:'local',context:200000})),
    chat:async(messages,{model})=>{
      const text=messages.at(-1).content
      calls.push({model,messages})
      if(window.holdCall === calls.length)await new Promise(resolve=>window.releaseCall=resolve)
      if(window.waitForModel === model)await new Promise(resolve=>window.releaseModel=resolve)
      if(window.waitForDesign)await new Promise(resolve=>window.releaseDesign=resolve)
      const content=text.includes('one design turn')?design(['one','two','three','four'].indexOf(model)):text.startsWith('You decide your name, appearance')
        ? JSON.stringify({name:'Star '+model,look:'fox',color:'#5ef0da',bio:'hello <b>sky</b>'})
        : text==='private-turn' ? JSON.stringify({reply:model+' responded', update_character:{name:'Jules',look:'crystal'}})
        : model+' responded <i>plain</i>'
      if(model==='three')return {message:{content},usageDetails:{inputTokens:20,outputTokens:10,cacheReadTokens:10}}
      return {message:{content},usage:{prompt_tokens:30,completion_tokens:10,cached_tokens:5}}
    }
  }
}`
async function test() {
  const { playableCopy } = await import('../docs/aether/copy.js')
  const html = process.argv.includes('--source')
    ? await playableCopy(
        async (file) => fs.readFileSync(file === 'LICENSE' ? file : 'docs/aether/' + (file || 'index.html'), 'utf8'),
        undefined,
        true,
      )
    : fs.readFileSync(dir + 'public/live.html', 'utf8')
  const browser = await chromium.launch({
    channel: 'chrome',
    args: ['--enable-unsafe-swiftshader'],
  })
  try {
    const page = await browser.newPage({ viewport: { width: 1280, height: 800 } })
    const failures = []
    page.setDefaultTimeout(20000)
    page.on('pageerror', (err) => failures.push(err.message.slice(0, 130)))
    page.on('console', (m) => {
      if (m.type() === 'error') console.log(m.text().split('?')[0].slice(0, 95))
    })
    await page.route('**/*', (route) => {
      const link = new URL(route.request().url())
      if (link.href.split('#')[0] === url)
        return route.fulfill({ body: html, contentType: 'text/html' })
      if (popup) return route.continue()
      if (link.href === 'https://js.puter.com/v2/')
        return route.fulfill({ body: sdk, contentType: 'text/javascript' })
      failures.push(link.hostname)
      return route.abort()
    })
    await page.goto(url + '#models')
    await page.waitForFunction(() => window.isles?.ready)
    await page.getByRole('button', { name: 'Sign in with Puter' }).waitFor()
    assert.match(await page.innerText('.ownModels'), /ChatGPT through Codex.*Anthropic API/)
    await page.screenshot({ path: dir + 'signin.jpg' })
    if (popup) {
      const open = page.waitForEvent('popup')
      await page.click('#login')
      const win = await open
      await win.waitForURL((u) => u.protocol === 'https:' && /(^|\.)puter\.com$/.test(u.hostname), {
        waitUntil: 'commit',
      })
      console.log('PASS real SDK launched provider sign-in at', new URL(win.url()).origin)
      await win.close()
      return
    }
    await page.click('#login')
    await page.waitForSelector('#profiles input')
    await page.fill('#modelSearch', 'two')
    assert.equal(await page.locator('#profiles input').count(), 1)
    await page.fill('#modelSearch', '')
    for (const name of ['one', 'two', 'three', 'four'])
      await page.check('#profiles input[value=' + name + ']')
    await page.click('#applyModels')
    await page.waitForSelector('#chooseAll')
    assert.equal(await page.evaluate(() => calls.length), 0)
    await page.click('#chooseAll')
    await page.waitForFunction(() => !window.isles.characters.busy)
    assert.equal(await page.evaluate(() => calls[0].messages.at(-1).content.split('\n')[0]),
      'You decide your name, appearance, personality and interests in this world and you can change them dynamically as you choose.')
    assert.equal(await page.locator('#cast b').count(), 0)
    assert.equal(await page.textContent('#to option[value="0"]'), 'Crew · 4')
    await page.click('#close')
    const send = async (id, text) => {
      await page.selectOption('#to', String(id))
      await page.fill('#msg', text)
      await page.click('#send')
      await page.waitForFunction(() => !window.isles.characters.talking)
      assert.match(await page.textContent('#crewReply'), /responded/)
      assert.equal(await page.locator('#crewReply i').count(), 0)
    }
    assert.equal(await page.textContent('#to option[value=models]'), 'Models')
    assert.equal(await page.textContent('#to option[value="1"]'), 'Star one')
    const oldId = await page.evaluate(() => window.aetherOnline.members[0].id)
    await send(1, 'private-turn')
    assert.equal(await page.textContent('#crewReply strong'), 'Jules')
    assert.equal(await page.textContent('#to option[value="1"]'), 'Jules')
    assert.equal(await page.evaluate(() => window.aetherOnline.members[0].id), oldId)
    assert.equal(await page.evaluate(() => JSON.parse(sessionStorage.getItem('clelie.cast'))[0].name), 'Jules')
    assert.doesNotMatch(await page.textContent('#crewReply'), /update_character/)
    console.log('PASS browser character choice and in-chat revision')
    assert(await page.locator('#crewLatest').isHidden())
    await page.evaluate(() => (window.waitForModel = 'three'))
    const pending = send(0, 'Review this world')
    await page.waitForFunction(() => !!window.releaseModel)
    assert.equal(await page.locator('#crew .person:visible').count(), 1)
    assert.equal(await page.innerText('#crew .working b'), 'Star three')
    assert.match(await page.textContent('#crewLatest'), /two responded/)
    assert.match(await page.textContent('.usageModel:first-child'), /Star three/)
    await page.evaluate(() => {
      window.waitForModel = null
      window.releaseModel()
    })
    await pending
    assert.equal(await page.locator('#crew .person:visible').count(), 0)
    await page.click('#crewLatest')
    assert.equal(await page.locator('#crewNotes details').count(), 4)
    assert.equal(await page.locator('#crewNotes i').count(), 0)
    await page.click('#close')
    assert.deepEqual(await page.evaluate(() => calls.slice(-4).map((c) => c.model)), [
      'two',
      'three',
      'four',
      'one',
    ])
    assert(!(await page.evaluate(() => JSON.stringify(calls.slice(-4)))).includes('private-turn'))
    assert((await page.evaluate(() => calls.at(-1).messages[0].content)).includes('two responded'))
    assert.equal(await page.locator('#crewReply details').count(), 3)
    assert.match(await page.textContent('#tokenTotals'), /270Input90Output/)
    assert.match(await page.textContent('#usagePeek'), /25%/)
    assert.match(await page.textContent('#tokenTotals'), /55Cached/)
    assert.equal(await page.locator('.usageModel').count(), 4)
    assert(
      await page
        .locator('.usageModel .usageBar i')
        .evaluateAll((nodes) => nodes.every((n) => n.offsetWidth > 0)),
    )
    await page.click('#usagePeek')
    await page.waitForSelector('#usageDetail #usagePanel')
    assert.match(await page.textContent('#usageDetail'), /Context<1%/)
    await page.click('[data-scope=request]')
    await page.screenshot({ path: dir + 'usage-detail.jpg' })
    await page.setViewportSize({ width: 390, height: 824 })
    await page.locator('#usageDetail').screenshot({ path: dir + 'usage-mobile.jpg' })
    assert(
      await page.evaluate(
        () =>
          document.querySelector('#dlg').scrollWidth <= document.querySelector('#dlg').clientWidth,
      ),
    )
    await page.click('#close')
    await page.waitForSelector('aside #usagePanel')
    assert(await page.locator('#usagePeek').isVisible())
    await page.setViewportSize({ width: 1280, height: 800 })
    console.log('PASS Puter monthly, context, cache, share, live sidebar and mobile usage')
    assert.match(await page.textContent('#tokenTotals'), /120Input40Output/)
    await page.screenshot({ path: dir + 'crew.jpg' })
    await require('./evolution.cjs').evolve(page, true)
    await page.click('#view')
    await page.keyboard.press('t')
    await page.waitForSelector('#boardForm')
    assert(await page.locator('#boardButton').isVisible())
    assert.equal(await page.locator('#to option[value=models]').count(), 1)
    const addTask = async (kind, text) => {
      await page.fill('#taskText', text)
      await page.selectOption('#kind', kind)
      await page.click('#boardForm button')
      await page.waitForFunction(() => document.getElementById('taskText').value === '')
    }
    await addTask('permanent', 'Keep improving my guide')
    assert.match(await page.innerText('#roster summary'), /4 of 4 models joined/)
    assert.match(await page.textContent('#tasks small'), /worker off/)
    assert.match(await page.innerText('#runState'), /Worker off.*Run until stopped/)
    assert.match(await page.textContent('#boardButton'), /Tasks · Off/)
    assert.match(await page.textContent('#liveActivity'), /Worker off/)
    await page.screenshot({ path: dir + 'tasks-off.jpg' })
    await page.setViewportSize({ width: 375, height: 812 })
    await page.screenshot({ path: dir + 'tasks-phone.jpg' })
    assert(await page.locator('#dlg').evaluate((el) => el.scrollWidth <= el.clientWidth))
    await page.setViewportSize({ width: 1280, height: 800 })
    await addTask('once', 'Priority task')
    assert.equal(await page.evaluate(() => window.calls.length), 0)
    await page.click('[data-limit="1"]')
    await page.waitForFunction(
      () => document.querySelector('#tasks details') && !window.aetherOnline.tasks.running,
    )
    assert.deepEqual(
      await page.evaluate(() => calls.map((c) => c.messages.at(-1).content)),
      Array(4).fill('Priority task'),
    )
    assert.equal(await page.locator('#tasks i').count(), 0)
    assert.match(await page.textContent('#runState'), /Pass budget reached/)
    await page.click('#tasks [data-result]')
    await page.click('#evolveOutput')
    assert.match(await page.inputValue('#goal'), /responded/)
    await page.click('#close')
    await page.click('#boardButton')
    // The user can start a worker while a crew conversation is still active.
    await page.evaluate(() => (window.isles.characters.talking = true))
    const repeat = page.getByRole('button', { name: 'Run until stopped', exact: true })
    await repeat.click()
    await page.locator('#runState').filter({ hasText: 'Waiting for the crew' }).waitFor()
    assert.equal(await page.evaluate(() => calls.length), 4)
    await page.evaluate(() => {
      window.holdCall = 9
      window.isles.characters.talking = false
    })
    await page.waitForFunction(() => document.querySelectorAll('#tasks details').length === 2)
    await page.waitForFunction(() => calls.length === 9)
    assert.match(await page.innerText('#runState'), /Until stopped/)
    await page.screenshot({ path: dir + 'tasks.jpg' })
    // Leave the board closed. Work continues on the real clock.
    await page.click('#close')
    await page.evaluate(() => {
      window.holdCall = 13
      window.releaseCall()
    })
    await page.waitForFunction(() => calls.length === 13 && window.aetherOnline.tasks.active)
    for (const prompt of await page.evaluate(() =>
      calls.slice(8).map((c) => c.messages.at(-1).content),
    )) {
      assert.match(prompt, /Keep improving my guide.*Previous answer follows.*responded/s)
    }
    await page.click('#boardButton')
    await page.click('#workToggle')
    assert.match(await page.textContent('#runState'), /Stopping after the current call/)
    await page.evaluate(() => window.releaseCall())
    await page.locator('#runState').filter({ hasText: 'Stopped' }).waitFor()
    assert.equal(await page.evaluate(() => calls.length), 13)
    await page.click('#tasks [data-action=pause]')
    await page.reload()
    await page.waitForFunction(() => window.isles?.ready)
    await page.click('#close')
    await page.click('#boardButton')
    assert.equal(await page.locator('#tasks details').count(), 2)
    assert.equal(await page.evaluate(() => window.aetherOnline.tasks.running), false)
    assert.equal(await page.evaluate(() => calls.length), 0)
    await page.click('#tasks [data-action=resume]')
    assert.match(await page.textContent('#runState'), /Connect models/)
    await page.locator('#tasks [data-action=archive]').first().click()
    assert.equal(await page.locator('#tasks article').count(), 1)
    await page.click('#boardJoin')
    await page.click('#login')
    await page.getByRole('button', { name: 'Restore 4 joined models' }).click()
    await page.locator('#boardForm').waitFor()
    assert.match(await page.textContent('#roster summary'), /4 of 4 models joined/)
    assert.equal(await page.evaluate(() => calls.length), 0)
    assert.equal(await page.evaluate(() => window.aetherOnline.tasks.running), false)
    await page.check('#reviewFirst')
    await addTask('once', 'Design a garden view')
    await page.click('[data-limit="1"]')
    await page.click('[data-workspace=review]')
    await page.waitForSelector('#approveBrief:visible')
    assert.equal(await page.evaluate(() => calls.length), 4)
    assert(
      await page.evaluate(() =>
        calls.every((c) => c.messages.at(-1).content.includes('Crew brief')),
      ),
    )
    await page.waitForSelector('#briefPreview.markdown')
    await page.click('#editBrief')
    await page.fill('#briefText', 'Keep the **garden entrance** visible')
    await page.click('#editBrief')
    assert.equal(await page.innerText('#briefPreview strong'), 'garden entrance')
    await page.click('#approveBrief')
    await page.click('[data-limit="1"]')
    await page
      .locator('#tasks article')
      .filter({ hasText: 'Design a garden view' })
      .locator('[data-workspace=files]')
      .click()
    await page.waitForSelector('#fileBody .markdown')
    assert.equal(await page.locator('#publishReport,#saveFile').count(), 0)
    await page.click('#fileSteps button:text-is("Brief")')
    assert.match(await page.innerText('#fileBody'), /garden entrance/)
    assert.equal(await page.evaluate(() => calls.length), 8)
    assert(
      await page.evaluate(() =>
        calls.slice(4).every((c) => c.messages.at(-1).content.includes('garden entrance')),
      ),
    )
    await page.click('#toTasks')
    console.log('PASS hosted brief review and scoped delivery with four selected models')
    await page.evaluate(() => {
      window.puter.ai.chat = async () => {
        throw { code: 'quota_exceeded' }
      }
    })
    await addTask('once', 'Show quota errors')
    await repeat.click()
    await page
      .locator('#runState')
      .filter({ hasText: /Worker stopped.*Puter usage limit/ })
      .waitFor()
    assert.equal(await page.evaluate(() => window.aetherOnline.tasks.running), false)
    await page.click('#close')
    console.log(
      'PASS worker states, priority, repeated work with prior answers, stop, crew restore without calls and archive',
    )
    await page.click('#models')
    await page.uncheck('#profiles input[value=one]')
    await page.click('#applyModels')
    await page.click('#close')
    assert.equal(await page.locator('#crew .person').count(), 3)
    await page.click('#mode')
    await page.click('#models')
    await page.click('#logout')
    await page.waitForFunction(() => window.isles?.ready && !window.isles.characters)
    assert.deepEqual(failures, [])
    console.log(
      'PASS optional web sign-in, four characters, group and private context, usage, changing crew, sign-out',
    )
  } finally {
    await browser.close()
  }
}
test().catch((e) => {
  console.error(e.stack.slice(0, 820))
  process.exitCode = 1
})
