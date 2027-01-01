const { chromium } = require('playwright')
const assert = require('node:assert/strict')
const fs = require('node:fs')
async function test() {
  const { launch } = await import('../distribution/studio/server.mjs')
  const { manualSource } = await import('./manual-source.mjs')
  const { playableCopy } = await import('../docs/aether/copy.js')
  const html = await playableCopy(
    async (file) => fs.readFileSync(file === 'LICENSE' ? file : 'docs/aether/' + (file || 'index.html'), 'utf8'),
    undefined,
    true,
  )
  const browser = await chromium.launch({
    channel: 'chrome',
    args: ['--enable-unsafe-swiftshader'],
  })
  const uploads = []
  let offline = true
  let stale = true
  let interrupted = false
  const source = manualSource()
  const { server, url } = await launch(
    (proposal, _, beforeWrite) => {
      if (offline) {
        offline = false
        throw Error('Preflight offline')
      }
      if (stale) {
        stale = false
        throw Object.assign(Error('Stale main'), { stale: true })
      }
      beforeWrite()
      if (interrupted) {
        interrupted = false
        throw Error('Remote write interrupted')
      }
      uploads.push(proposal)
      return 'https://github.com/red-dra/clelie/pull/31'
    },
    null,
    undefined,
    source,
  )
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
      if (link === 'https://red-dra.github.io/clelie-play/live.html')
        return route.fulfill({ body: html, contentType: 'text/html' })
      if (link === 'https://js.puter.com/v2/')
        return route.fulfill({
          contentType: 'text/javascript',
          body: `
        window.calls=[]
        window.reviews=[]
        window.puter={auth:{isSignedIn:()=>true},ai:{
          listModels:async()=>['a','b','c'].map(id=>({id})),
          chat:async(messages,{model,signal,max_tokens})=>{
            const text=messages.at(-1).content
            if(text.includes('Propose a JavaScript')){
              window.designLimit=max_tokens
              window.designSignal=signal
              if(window.holdDesign) return new Promise(()=>{})
              if(window.authFailure){
                window.authCalls++
                throw {status:401}
              }
            }
            if(text.includes('Adversarially review the complete')) {
              reviews.push({model,text})
              const approve=!window.rejectReview && text.includes('0xaa00ee')
              return {message:{content:JSON.stringify({approve,finding:approve?'Revised fog verified':'Improve dawn contrast'})}}
            }
            if(text.includes('Adjust the dawn fog') && !text.includes('Propose a JavaScript')) return {message:{content:'Check the sunrise palette.'}}
            const proposal=text.includes('Propose a JavaScript')
            if(proposal)calls.push(text)
            const fog=text.includes('0x776655')?'0x776655':'0xf0bdca'
            const change=text.includes('Improve dawn contrast')?{find:'0x00aabb',replace:'0xaa00ee'}:model==='a'?{find:fog,replace:'0xabaabb'}:model==='b'?{find:'missing anchor',replace:'no match'}:{find:'0xabaabb',replace:'0x00aabb'}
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
    await game.click('#close')
    await game.click('#crewLog')
    await game.locator('#crewNotes .editPair').first().waitFor()
    assert.equal(
      await game.locator('#crewNotes .editPair .removedLine pre').first().textContent(),
      '0xabaabb',
    )
    assert.equal(
      await game.locator('#crewNotes .editPair .addedLine pre').first().textContent(),
      '0x00aabb',
    )
    await game.click('#close')
    await game.click('#boardButton')
    await game.fill('#taskText', 'Adjust the dawn fog')
    await game.selectOption('#kind', 'permanent')
    await game.click('#boardForm button')
    await game.click('[data-limit="1"]')
    await game.click('#tasks [data-result]')
    await game.click('#studioOutput')
    assert.equal(await game.inputValue('#goal'), 'Adjust the dawn fog')
    assert.match(await game.inputValue('#taskContext'), /sunrise palette/)
    assert.equal(await game.evaluate(() => calls.length), 3)
    await game.evaluate(() => (window.rejectReview = true))
    await game.click('#writeCode')
    await game.locator('#draftProgress').filter({ hasText: 'unresolved' }).waitFor()
    assert.equal(await game.isVisible('#reviewCode'), false)
    assert.equal(uploads.length, 0)
    await game.evaluate(() => (window.rejectReview = false))
    await game.click('#writeCode')
    await game.waitForSelector('#reviewCode:visible')
    const reviews = await game.evaluate(() => window.reviews)
    assert.equal(reviews.length, 4)
    assert(reviews.every((r) => r.text.includes('openSpec')))
    assert(reviews.every((r) => r.model === 'b' && r.text.includes('sunrise palette')))
    assert(reviews[2].text.includes('0x00aabb'))
    assert(reviews[3].text.includes('0xaa00ee'))
    await game.screenshot({ path: 'target/launch/studio.jpg' })
    await game.click('#reviewCode')
    await review.waitForSelector('#review:visible')
    assert.match(await review.textContent('#checks'), /OpenSpec · Lean · .*128 movement/)
    assert.match(await review.textContent('#diff'), /0xaa00ee/)
    assert.equal(uploads.length, 0)
    await review.screenshot({ path: 'target/launch/review-studio.jpg' })
    await review.click('#submit')
    await review.locator('#status').filter({ hasText: 'Preflight offline' }).waitFor()
    assert(await review.isEnabled('#submit'))
    assert.match(await review.textContent('#diff'), /0xaa00ee/)
    assert.equal(uploads.length, 0)
    await review.click('#submit')
    await review.locator('#status').filter({ hasText: 'Inspect the refreshed diff' }).waitFor()
    await game.waitForFunction(() => window.isles.studio.original.includes('// rebased'))
    assert.match(await game.textContent('#studioSource'), /\/\/ rebased/)
    assert.equal(await game.locator('#studio').count(), 1)
    assert.equal(await game.inputValue('#goal'), 'Adjust the dawn fog')
    assert.equal(uploads.length, 0)
    await review.click('#submit')
    await review.waitForSelector('#status a')
    assert.equal(uploads.length, 1)
    assert.equal(uploads[0].snapshot.testRevision, 'rebased')
    assert.equal(uploads[0].evidence.base, uploads[0].snapshot.base)
    assert.equal(uploads[0].evidence.review, 'Maintainer confirmed the diff')
    assert(uploads[0].content.includes('0xaa00ee'))
    const sendDraft = async () => {
      await game.click('#writeCode')
      await game.click('#reviewCode')
    }
    await sendDraft()
    await game.locator('#draftProgress').filter({ hasText: 'Received on your Mac' }).waitFor()
    assert(await game.evaluate(() => calls.at(-1).includes('// rebased')))
    assert.match(await review.textContent('#diff'), /\/\/ rebased/)
    await sendDraft()
    await game.locator('#draftProgress').filter({ hasText: 'Your edits are still here' }).waitFor()
    assert(await game.isVisible('#reviewCode'))
    source.revision = 'after-discard'
    await review.click('#discard')
    await review.waitForSelector('#review', { state: 'hidden' })
    await game.waitForFunction(() => window.isles.studio.original.includes('// after-discard'))
    assert(await game.isVisible('#reviewCode'))
    await game.click('#reviewCode')
    await game.locator('#draftProgress').filter({ hasText: 'Received on your Mac' }).waitFor()
    assert.match(await review.textContent('#diff'), /\/\/ after-discard/)
    interrupted = true
    source.revision = 'after-interrupt'
    await review.click('#submit')
    await review.locator('#status').filter({ hasText: 'Remote write interrupted' }).waitFor()
    await game.waitForFunction(() => window.isles.studio.original.includes('// after-interrupt'))
    assert(await review.isDisabled('#submit'))
    await sendDraft()
    await game.locator('#draftProgress').filter({ hasText: 'Received on your Mac' }).waitFor()
    assert.match(await review.textContent('#diff'), /\/\/ after-interrupt/)
    stale = true
    source.latest = () => 'conflict'
    await review.click('#submit')
    await review.locator('#status').filter({ hasText: 'Could not reapply' }).waitFor()
    assert.match(await review.textContent('#diff'), /\/\/ after-interrupt/)
    await review.click('#discard')
    await game.waitForFunction(() => window.isles.studio.original.includes('// conflict'))
    await sendDraft()
    await game.locator('#draftProgress').filter({ hasText: 'Received on your Mac' }).waitFor()
    await review.reload()
    await review.waitForSelector('#review:visible')
    assert.match(await review.textContent('#diff'), /0xaa00ee/)
    assert.match(await review.textContent('#diff'), /\/\/ conflict/)
    assert.match(await review.textContent('#diff'), /0x776655/)
    assert.equal(uploads.length, 1)
    await game.evaluate(() => {
      window.holdDesign = true
      window.designSignal = null
    })
    await game.click('#writeCode')
    await game.waitForFunction(() => !!window.designSignal)
    assert((await game.evaluate(() => window.designLimit)) > 1000)
    await game.click('#writeCode')
    await game.waitForFunction(() => window.designSignal.aborted && !window.isles.studio.running)
    assert.equal(await game.isVisible('#reviewCode'), false)
    await game.evaluate(() => {
      window.holdDesign = false
      window.authFailure = true
      window.authCalls = 0
    })
    await game.click('#writeCode')
    await game.locator('#draftProgress').filter({ hasText: 'sign in again' }).waitFor()
    assert.equal(await game.evaluate(() => window.authCalls), 1)
    assert.equal(
      await game.evaluate(async () => {
        try {
          await window.isles.characters.send({ op: 'design', slot: 0, expected: 'wrong' })
        } catch (error) {
          return error.fatal
        }
      }),
      true,
    )
    assert.deepEqual(errors, [])
    console.log(
      'PASS repeated receipts, preflight retry, same-tab recovery after interrupted write and conflicting rebase, pending recovery, Puter stop and fatal errors, independent review and mock ready PR',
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
