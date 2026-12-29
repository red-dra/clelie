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
window.calls=[]
window.puter={
  auth:{
    isSignedIn:()=>connected,
    signIn:async()=>{connected=true},
    signOut:async()=>{connected=false}
  },
  ai:{
    listModels:async()=>['one','two','three','four'].map(id=>({id,provider:'local'})),
    chat:async(messages,{model})=>{
      const text=messages.at(-1).content
      calls.push({model,messages})
      const content=text.includes('fictional character')
        ? JSON.stringify({name:'Star '+model,look:'fox',color:'#5ef0da',bio:'hello <b>sky</b>'})
        : model+' responded <i>plain</i>'
      return {message:{content},usage:{prompt_tokens:30,completion_tokens:10}}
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
    await page.click('[data-scope=request]')
    assert.match(await page.textContent('#tokenTotals'), /120Input40Output/)
    await page.screenshot({ path: dir + 'crew.jpg' })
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
  console.error(e.message.slice(0, 620))
  process.exitCode = 1
})
