const { chromium } = require('playwright')
const assert = require('node:assert/strict')
const fs = require('node:fs')
async function test() {
  const { launch } = await import('../distribution/studio/server.mjs')
  const { playableCopy } = await import('../docs/aether/copy.js')
  const html = await playableCopy(
    async (file) => fs.readFileSync('docs/aether/' + (file || 'index.html'), 'utf8'),
    undefined,
    true,
  )
  const browser = await chromium.launch({
    channel: 'chrome',
    args: ['--enable-unsafe-swiftshader'],
  })
  const uploads = []
  const { server, url } = await launch((proposal) => {
    uploads.push(proposal)
    return 'https://github.com/Ismail-Mokoena/clelie/pull/31'
  })
  try {
    const context = await browser.newContext({ viewport: { width: 1440, height: 900 } })
    const errors = []
    context.setDefaultTimeout(12000)
    context.on('page', (page) =>
      page.on('pageerror', (err) => errors.push(err.message.slice(0, 140))),
    )
    await context.route('**/*', (route) => {
      const link = route.request().url().split('#')[0]
      if (link.startsWith(url)) return route.continue()
      if (link === 'https://ismail-mokoena.github.io/clelie-play/live.html')
        return route.fulfill({ body: html, contentType: 'text/html' })
      if (link === 'https://js.puter.com/v2/')
        return route.fulfill({
          contentType: 'text/javascript',
          body: `
        window.calls=[]
        window.puter={auth:{isSignedIn:()=>true},ai:{
          listModels:async()=>['a','b','c'].map(id=>({id})),
          chat:async(messages,{model})=>{
            const text=messages.at(-1).content
            const proposal=text.includes('Propose a JavaScript')
            if(proposal)calls.push(text)
            const change=model==='a'?{find:'0xf0bdca',replace:'0xabaabb'}:model==='b'?{find:'missing anchor',replace:'no match'}:{find:'0xabaabb',replace:'0x00aabb'}
            return {message:{content:JSON.stringify(proposal?{edits:[change]}:{name:'Nova '+model,bio:'Hi',look:'fox',color:'#ff0088'})}}
          }
        }}`,
        })
      errors.push(new URL(link).host)
      return route.abort()
    })
    const review = await context.newPage()
    await review.goto(url)
    const opened = context.waitForEvent('page')
    await review.click('#launch')
    const game = await opened
    await game.waitForSelector('#studioBody')
    await game.click('#writeCode')
    for (const name of ['a', 'b', 'c']) await game.check('#profiles input[value=' + name + ']')
    await game.click('#applyModels')
    await game.click('#chooseAll')
    await game.waitForFunction(() => !window.isles.characters.busy)
    await game.click('#close')
    await game.click('#studio')
    await game.fill('#goal', 'Change the morning fog')
    await game.click('#writeCode')
    await game.waitForSelector('#reviewCode:visible')
    assert.match(await game.textContent('#draftProgress'), /no unique match/)
    assert.equal(await game.evaluate(() => calls.length), 3)
    assert.equal(await game.evaluate(() => calls[2].includes('0xabaabb')), true)
    assert.equal(await game.evaluate(() => calls[2].includes('no match')), false)
    await game.screenshot({ path: 'target/launch/studio.jpg' })
    await game.click('#reviewCode')
    await review.waitForSelector('#review:visible')
    assert.match(await review.textContent('#diff'), /0x00aabb/)
    assert.equal(uploads.length, 0)
    await review.screenshot({ path: 'target/launch/review-studio.jpg' })
    await review.click('#submit')
    await review.waitForSelector('#status a')
    assert.equal(uploads.length, 1)
    assert(uploads[0].content.includes('0x00aabb'))
    assert.deepEqual(errors, [])
    console.log(
      'PASS paired Studio, three models, invalid edit skipped, diff, explicit approval and mock draft PR',
    )
  } finally {
    server.close()
    await browser.close()
  }
}
test().catch((e) => {
  console.error(e.stack.slice(0, 700))
  process.exitCode = 1
})
