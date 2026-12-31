// Run from the repository root with Playwright and Chrome.
const { chromium } = require('playwright')
const assert = require('node:assert/strict')
const { execFileSync } = require('node:child_process')
const { pathToFileURL } = require('node:url')
const fs = require('node:fs')
const dir = 'target/launch/'
const site = dir + 'public/'
const media = dir + 'media/'
const read = (file) => fs.readFileSync(file, 'utf8')

async function verify() {
  fs.mkdirSync(media, { recursive: true })
  const demo = read(site + 'play.html')
  assert(demo.includes(read('LICENSE')))
  assert(read(site + 'live.html').includes(read('LICENSE')))
  assert.equal(read(dir + 'release/Aether-Isles.html'), demo)
  assert.equal(
    execFileSync('unzip', ['-Z1', dir + 'Aether-Isles.zip'], { encoding: 'utf8' }),
    'index.html\n',
  )
  assert.equal(
    execFileSync('unzip', ['-p', dir + 'Aether-Isles.zip'], {
      encoding: 'utf8',
      maxBuffer: 16 * 1024 * 1024,
    }),
    demo,
  )
  // Exercise same-origin download behavior under a Pages-style project subpath.
  const host = require('node:http').createServer((req, res) => {
    const file = req.url.split('/').at(-1) || 'index.html'
    const types = new Map([
      ['index.html', 'text/html'],
      ['style.css', 'text/css'],
      ['play.html', 'text/html'],
      ['live.html', 'text/html'],
      ['mark.svg', 'image/svg+xml'],
      ['plaza.jpg', 'image/jpeg'],
    ])
    if (!types.has(file)) return res.writeHead(404).end()
    res.setHeader('Content-Type', types.get(file))
    res.end(fs.readFileSync(site + file))
  })
  const browser = await chromium.launch({
    channel: 'chrome',
    args: ['--enable-unsafe-swiftshader'],
  })
  try {
    const failures = []
    const page = await browser.newPage({ viewport: { width: 1440, height: 900 } })
    page.setDefaultTimeout(18000)
    page.on('pageerror', (e) => failures.push(e.message.slice(0, 150)))
    page.on('request', (req) => {
      if (/^https?:/.test(req.url()) && !req.isNavigationRequest()) failures.push(req.url())
    })
    await page.route('https://frame.test/**', (route) =>
      route.fulfill({
        contentType: 'text/html',
        body: '<iframe style="width:100vw;height:100vh;border:0" sandbox="allow-scripts allow-pointer-lock allow-same-origin" src="https://game.test/clelie-play/index.html"></iframe>',
      }),
    )
    await page.route('https://game.test/**', (route) =>
      route.fulfill({ contentType: 'text/html', body: demo }),
    )
    await page.goto('https://frame.test/')
    const game = page.frames()[1]
    await game.waitForFunction(
      () => window.isles?.ready && document.body.classList.contains('walking'),
    )
    await game.click('#models')
    assert.equal(
      await game.locator('#openLive').getAttribute('href'),
      'https://red-dra.github.io/clelie-play/live.html#models',
    )
    assert.equal(await game.locator('#login').count(), 0)
    assert(await game.locator('#usagePanel').isVisible())
    await page.keyboard.press('Escape')
    await game.locator('#view').click()
    const initial = await game.evaluate(() => you.y)
    await page.keyboard.down('w')
    await game.waitForFunction((y) => {
      const pilot = window.isles.evolution.controller.view.player
      return you.y !== y && pilot.weight > 0.8 && pilot.run === 0
    }, initial)
    await page.keyboard.down('Shift')
    await game.waitForFunction(() => {
      const pilot = window.isles.evolution.controller.view.player
      return pilot.run > 0.8 && pilot.limbs.some(({ knee }) => knee.rotation.x > 1.4)
    })
    await page.keyboard.up('Shift')
    await page.keyboard.up('w')
    await game.waitForFunction(() => {
      const pilot = window.isles.evolution.controller.view.player
      return (
        pilot.weight < 0.01 &&
        pilot.limbs.every(
          ({ knee, boot }) => Math.abs(knee.rotation.x) < 0.02 && Math.abs(boot.rotation.x) < 0.02,
        )
      )
    })
    assert.equal(await game.locator('#share, #to option[value=models]').count(), 0)
    await game.click('#build')
    await game.click('#commit')
    await game.waitForFunction(() => !!sites[0].job)
    await page.keyboard.press('m')
    await game.waitForFunction(() => !document.body.classList.contains('walking'))
    await page.keyboard.press('t')
    assert(await game.locator('#boardButton').isVisible())
    assert.equal(
      await game.locator('#openLive').getAttribute('href'),
      'https://red-dra.github.io/clelie-play/live.html#tasks',
    )
    await game.click('#previewDistricts')
    await game.locator('#content [data-site="0"]').waitFor()
    assert.deepEqual(failures, [])
    console.log('PASS embedded demo, walking, building, map and districts without requests')
    await page.context().setOffline(true)
    await page.goto(pathToFileURL(site + 'play.html').href)
    await page.waitForFunction(
      () => window.isles?.ready && document.body.classList.contains('walking'),
    )
    await page.screenshot({ path: media + 'plaza.jpg', quality: 92 })
    await page.keyboard.press('m')
    await page.waitForFunction(() => ctx.getImageData(400, 400, 1, 1).data[3] > 0)
    await page.screenshot({ path: media + 'islands.jpg', quality: 92 })
    await page.click('#build')
    await page.screenshot({ path: media + 'build.jpg', quality: 92 })
    await page.keyboard.press('Escape')
    await page.keyboard.press('m')
    // Capture the in-game camera with the HUD hidden for the launch page.
    await page.addStyleTag({
      content:
        'header,aside,#world>*:not(#walk),#walk>*:not(#view){display:none!important} main,#world{display:block;width:100vw;height:100vh} #world:after{display:none}',
    })
    await page.setViewportSize({ width: 1600, height: 1000 })
    await page.waitForFunction(() => document.getElementById('view').width >= 1500)
    await page.screenshot({ path: media + 'panorama.jpg', quality: 92 })
    assert.deepEqual(failures, [])
    console.log('PASS offline copy and gameplay screenshots')
    await page.setViewportSize({ width: 375, height: 812 })
    const design = JSON.parse(require('./evolution.cjs').design(3))
    design.action = 'IlluminateTheNorthernObservatoryConstellationNow'
    await page.evaluate((design) => {
      paused = true
      const e = window.isles.evolution
      for (const site of sites) {
        site.job = project(site, plans[site.id], crew[0], false)
        Object.assign(site.job, { phase: 4, progress: 1, completed: 0 })
      }
      e.state.designs[2] = { ...design, author: 'Nova', awake: false, solved: false }
      // Start at Zenith, so Port Helix is the final step despite being first in the route.
      for (const i of [0, 3, 1]) trigger(sites[i].job)
      e.restore(e.state.snapshot())
      inspect(sites[0].job)
    }, design)
    const hint = page.locator('.next-circuit')
    assert.match(await hint.innerText(), /Step 4 of 4 · Port Helix/)
    assert((await hint.innerText()).includes(design.action))
    assert.match(await page.innerText('.circuit-reset'), /3\/4/)
    const fits = () =>
      page.evaluate(() =>
        ['#dlg', '.relay', '#visit'].every((selector) => {
          const el = document.querySelector(selector)
          return el.scrollWidth <= el.clientWidth
        }),
      )
    assert(await fits())
    await page.evaluate(() => inspect(sites[2].job))
    assert.match(await page.innerText('.relay'), /completes the aurora/)
    assert(await fits())
    await page.click('#visit')
    assert.equal(await page.evaluate(() => window.isles.evolution.state.cycles), 1)
    assert.deepEqual(failures, [])
    console.log('PASS rotated circuit, reset warning and mobile action wrapping')
    await page.context().setOffline(false)
    page.removeAllListeners('request')
    await new Promise((resolve) => host.listen(0, '127.0.0.1', resolve))
    await page.goto('http://127.0.0.1:' + host.address().port + '/clelie-play/')
    for (const width of [1440, 390, 768]) {
      await page.setViewportSize({ width, height: 900 })
      assert(await page.evaluate(() => document.body.scrollWidth <= innerWidth))
      await page.screenshot({ path: dir + 'site-' + width + '.jpg', quality: 85, fullPage: true })
    }
    const ready = page.waitForEvent('download')
    await page.click('a[download]')
    const download = await ready
    assert.equal(read(await download.path()), demo)
    await page.setViewportSize({ width: 1260, height: 1000 })
    await page.addStyleTag({
      content: `
      header, .hero .wrap>*:not(h1), .guide, .host, footer {display:none}
      .hero {height:100vh;display:grid;align-items:center}
      .hero img,.hero:after{width:87%}
      h1{font-size:148px;text-shadow:0 3px 16px #090e2077}
      .hero .wrap::before {content:"C L E L I E";color:var(--mint);font-size:28px;font-weight:700}
    `,
    })
    await page.screenshot({ path: media + 'cover.jpg', quality: 94 })
    await page.reload()
    await page.click('#play')
    await page.locator('#view').waitFor()
    assert.deepEqual(failures, [])
    console.log('PASS launch page at desktop, phone and tablet widths and Play link')
  } finally {
    host.close()
    await browser.close()
  }
}
verify().catch((e) => {
  console.error(e)
  process.exitCode = 1
})
