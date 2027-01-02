import test from 'node:test'
import assert from 'node:assert/strict'
import { Circuit, proposal, route } from '../docs/aether/circuit.js'
import fixture from './evolution.cjs'

test('accept only typed game data and ignore additional commands', () => {
  const data = JSON.parse(fixture.design(0))
  const parse = (fields) => proposal(JSON.stringify({ ...data, ...fields }))
  assert.equal(parse({ pass: true }), null)
  assert.equal(parse({ site: null }).addition, undefined)
  assert.equal(parse({ shell: 'unsafe', script: 'bad' }).addition.script, undefined)
  for (const fields of [
    { site: 7 },
    { link: 0 },
    { plan: '1' },
    { form: '<x>' },
    { color: 'blue' },
    { power: ['echo'] },
    { power: 'constructor' },
    { effect: 'run' },
    { name: '<b>X</b>' },
    { ability: 'a'.repeat(41) },
    { story: '' },
  ])
    assert.throws(() => parse(fields))
  assert.throws(() => proposal('I would like to build a market.'))
})

test('a sequence lights the aurora once, replays preserve energy, wrong sites restart it', () => {
  const c = new Circuit()
  assert.equal(c.spend(), false)
  c.activate(2)
  c.activate(1)
  assert.equal(c.chain, 1)
  assert.equal(c.cycles, 0)
  for (const site of route.slice(0, 3)) c.activate(site)
  assert.equal(c.cycles, 1)
  const restored = new Circuit(JSON.parse(JSON.stringify(c.snapshot())))
  assert.deepEqual(restored.snapshot(), c.snapshot())
  for (let n = 0; n < 11; n++) restored.activate(0)
  assert.equal(restored.charge[3], 9)
  assert.throws(() => new Circuit({ ...c.snapshot(), charge: [-1, 0, 0, 0] }))
})

test('a linked riddle awards energy only once, after activation', () => {
  const c = new Circuit()
  const d = proposal(fixture.design(0)).addition
  c.designs[0] = { ...d, author: 'Ember', awake: false, solved: false }
  assert(!c.solve(0, d.answer))
  c.activate(0)
  assert.equal(c.charge[d.link], 3)
  assert(!c.solve(0, 'wrong'))
  assert(c.solve(0, ' Moon '))
  assert(!c.solve(0, 'Moon'))
  assert.equal(c.charge[d.link], 5)
})

import { nextTask } from '../docs/aether/tasks.js'
test('permanent tasks rotate immediately even with future cooldowns in older saves', () => {
  const first = { id: 1, status: 'permanent', last_pass: 1, available: Date.now() + 60000 }
  const second = { id: 2, status: 'permanent', last_pass: 2, available: Date.now() + 70000 }
  const once = { status: 'queued' }
  const all = [{ status: 'paused' }, second, first]
  assert.equal(nextTask([first]), first)
  assert.equal(nextTask(all), first)
  assert.equal(nextTask([...all, once]), once)
  first.last_pass = 2
  assert.equal(nextTask(all), first)
  first.last_pass = 3
  assert.equal(nextTask(all), second)
})
