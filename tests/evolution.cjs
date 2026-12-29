const assert = require('node:assert/strict')

function design(index) {
  const site = [0, 3, 1, 2][index]
  return JSON.stringify({
    site,
    plan: site,
    name: ['Ember Observatory', 'Glasswing Arcade', 'Rain Pavilion', 'Dawn Engine'][index],
    action: 'Send light ' + index,
    effect: ['surge', 'resonate', 'slipstream', 'surge'][index],
    link: (site + 1) % 4,
    form: ['spire', 'wings', 'halo', 'spire'][index],
    ability: 'Sunrise ' + index,
    power: ['trail', 'echo', 'bloom', 'trail'][index],
    riddle: 'What keeps the stars company?',
    answer: 'Moon',
    story: 'A silver thread held the moon.',
    color: '#ffaa66',
  })
}

async function evolve(page, online) {
  const state = () => page.evaluate(() => window.isles.evolution.state.snapshot())
  const settle = () =>
    page.waitForFunction(() => !window.isles.evolution.running && !window.isles.saving)
  await page.click('#evolveReply')
  assert((await page.inputValue('#goal')).length)
  await page.fill('#goal', 'Make a linked city with an observatory and a market')
  assert.match(await page.textContent('#runEvolve'), /4 design/)
  await page.click('#runEvolve')
  await settle()
  let c = await state()
  assert.equal(
    c.gifts.length,
    4,
    await page.evaluate(() => window.isles.evolution.entries.join('\n')),
  )
  assert.equal(c.designs[0].name, 'Ember Observatory')
  assert.equal(c.designs[3].name, 'Glasswing Arcade')
  assert.equal(await page.evaluate(() => sites[2].job.plan.name), 'Launch Bay')
  assert.equal(await page.evaluate(() => auto), false)
  assert.equal(await page.evaluate(() => window.isles.saveError || null), null)
  if (online) {
    assert.equal(
      await page.evaluate(
        () => calls.filter((c) => c.messages[0].content.includes('one design turn')).length,
      ),
      4,
    )
    assert(
      (await page.evaluate(() => calls.at(-1).messages[0].content)).includes('Glasswing Arcade'),
    )
    assert(!(await page.evaluate(() => JSON.stringify(calls.slice(-4)))).includes('private-turn'))
    // Exercise the actual construction queue, only skipping the wall clock delay.
    await page.evaluate(() => {
      for (let i = 0; i < 400 && job; i++) {
        sim++
        for (const p of crew) walk(p, 1)
        stepJob()
      }
    })
    await page.waitForFunction(() => outputs.length === 4)
    assert(await page.locator('#crewReply').isHidden())
    await page.click('#evolve')
    await page.screenshot({ path: 'target/launch/evolve.jpg' })
    await page.click('[data-plot="2"]')
    await page.click('#visit')
    assert.equal((await state()).next, 0)
    await page.click('#signal')
    assert.equal(await page.textContent('#visit'), 'Send light 0')
    await page.click('#visit')
    await page.waitForFunction(() => window.isles.evolution.controller.view.city.pads[0].feature)
    await page.screenshot({ path: 'target/launch/observatory.jpg' })
    await page.click('#evolve')
    await page.click('[data-plot="0"]')
    await page.fill('#solve input', 'incorrect')
    await page.click('#solve button')
    assert(!(await state()).designs[0].solved)
    await page.fill('#solve input', 'moon')
    await page.click('#solve button')
    assert((await state()).designs[0].solved)
    await page.click('#close')
    await page.click('#evolve')
    await page.click('[data-cast="0"]')
    assert(await page.evaluate(() => window.isles.evolution.active('trail')))
    await page.click('#evolve')
    await page.click('[data-cast="1"]')
    assert.equal((await state()).chain, 3)
    await page.click('#signal')
    await page.click('#visit')
    assert.equal((await state()).cycles, 1)
    await page.waitForFunction(() => window.isles.evolution.controller.view.city.aurora.visible)
    await page.screenshot({ path: 'target/launch/aurora.jpg' })
    const before = await state()
    await page.click('#evolve')
    await page.click('#runEvolve')
    await settle()
    assert.deepEqual(await state(), before)
    assert.match(await page.evaluate(() => window.isles.evolution.entries.join(' ')), /protected/)
    await page.evaluate(() => (window.waitForDesign = true))
    await page.click('#evolve')
    await page.check('#replaceDesign')
    await page.selectOption('#rounds', '3')
    const calls = await page.evaluate(() => window.calls.length)
    await page.click('#runEvolve')
    await page.click('#evolve')
    await page.click('#stopEvolve')
    await page.evaluate(() => window.releaseDesign())
    await settle()
    assert.equal(await page.evaluate(() => window.calls.length), calls + 1)
    assert.deepEqual(await state(), before)
    await page.reload()
    await page.waitForFunction(() => window.isles?.ready)
    assert.deepEqual(await state(), before)
    assert.equal(await page.evaluate(() => window.calls.length), 0)
    assert(!(await page.evaluate(() => JSON.stringify(localStorage))).includes('private-turn'))
    await page.click('#login')
    for (const name of ['one', 'two', 'three', 'four'])
      await page.check('#profiles input[value=' + name + ']')
    await page.click('#applyModels')
    await page.click('#close')
    assert.equal(await page.textContent('#to option[value="0"]'), 'Crew · 4')
    assert.equal(await page.evaluate(() => crew[0].trail), true)
    console.log(
      'PASS circuit, riddle, character powers, aurora, protected sites, stop, browser save and crew resume',
    )
  } else {
    await page.reload()
    await page.waitForFunction(() => window.isles?.ready)
    assert.deepEqual(await state(), c)
    assert.equal(await page.evaluate(() => sites[0].job.title), 'Ember Observatory')
    console.log('PASS four model designs, crew powers and persistent host world')
  }
}
module.exports = { design, evolve }
