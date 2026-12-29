// The default test intercepts all network access, including Puter. --popup
// uses the official sign-in window in a blank profile, without signing in.
const { chromium } = require('playwright')
const assert = require('node:assert/strict')
const fs = require('node:fs')
const dir = 'target/launch/'
const url = 'https://ismail-mokoena.github.io/clelie-play/live.html'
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
      if(window.waitForDesign)await new Promise(resolve=>window.releaseDesign=resolve)
      const content=text.includes('one design turn')?design(['one','two','three','four'].indexOf(model)):text.includes('fictional character')
        ? JSON.stringify({name:'Star '+model,look:'fox',color:'#5ef0da',bio:'hello <b>sky</b>'})
        : model+' responded <i>plain</i>'
      if(model==='three')return {message:{content},usageDetails:{inputTokens:20,outputTokens:10,cacheReadTokens:10}}
      return {message:{content},usage:{prompt_tokens:30,completion_tokens:10,cached_tokens:5}}
    }
  }
}`
async function test() {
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
        return route.fulfill({ path: dir + 'public/live.html', contentType: 'text/html' })
      if (popup) return route.continue()
      if (link.href === 'https://js.puter.com/v2/')
        return route.fulfill({ body: sdk, contentType: 'text/javascript' })
      failures.push(link.hostname)
      return route.abort()
    })
    await page.goto(url + '#models')
    await page.waitForFunction(() => window.isles?.ready)
    await page.getByRole('button', { name: 'Sign in with Puter' }).waitFor()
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
    await send(1, 'private-turn')
    await send(0, 'Review this world')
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
    await addTask('once', 'Priority task')
    assert.equal(await page.evaluate(() => window.calls.length), 0)
    await page.click('#workToggle')
    await page.waitForFunction(
      () => document.querySelector('#tasks details') && !window.aetherOnline.tasks.running,
    )
    assert.deepEqual(
      await page.evaluate(() => calls.map((c) => c.messages.at(-1).content)),
      Array(4).fill('Priority task'),
    )
    assert.equal(await page.locator('#tasks i').count(), 0)
    await page.click('#tasks [data-result]')
    await page.click('#evolveOutput')
    assert.match(await page.inputValue('#goal'), /responded/)
    await page.click('#close')
    await page.click('#boardButton')
    await page.selectOption('#limit', '5')
    await page.click('#workToggle')
    await page.waitForFunction(() => document.querySelectorAll('#tasks details').length === 2)
    assert.equal(await page.evaluate(() => calls.length), 8)
    await page.screenshot({ path: dir + 'tasks.jpg' })
    await page.click('#workToggle')
    await page.click('#tasks [data-action=pause]')
    await page.reload()
    await page.waitForFunction(() => window.isles?.ready)
    await page.click('#close')
    await page.click('#boardButton')
    assert.equal(await page.locator('#tasks details').count(), 2)
    assert.equal(await page.evaluate(() => window.aetherOnline.tasks.running), false)
    assert.equal(await page.evaluate(() => calls.length), 0)
    await page.click('#tasks [data-action=resume]')
    await page.locator('#tasks [data-action=archive]').first().click()
    assert.equal(await page.locator('#tasks article').count(), 1)
    await page.click('#boardJoin')
    await page.click('#login')
    for (const name of ['one', 'two', 'three', 'four'])
      await page.check('#profiles input[value=' + name + ']')
    await page.click('#applyModels')
    await page.click('#close')
    console.log(
      'PASS live browser Tasks, priority, permanent rotation, all models, stop, offline queue restore and archive',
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
