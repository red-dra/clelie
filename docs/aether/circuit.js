// The circuit is independent of animation time. Only deliberate player actions
// advance it, never construction previews, replay, or automatic model turns.
export const route = [2, 0, 3, 1]
export const powers = {
  trail: 'Light a spark trail and double walking speed for 60 seconds.',
  bloom: 'Accelerate construction for 30 seconds.',
  echo: 'Activate the next online building from here.',
}
export const links = {
  surge: 'Give the linked island two extra energy.',
  resonate: 'Activate the linked building’s lights and reveal its riddle if online.',
  slipstream: 'Double walking speed for 15 seconds.',
}
const forms = ['spire', 'wings', 'halo']
const fail = (message) => {
  throw new Error(message)
}
const plot = (value) => {
  if (!route.includes(value)) fail('Unknown plot.')
  return value
}
const count = (n, max) => {
  if (!Number.isSafeInteger(n) || n < 0 || n > max) fail('Invalid circuit progress.')
  return n
}
const line = (text, limit) => {
  if (
    typeof text !== 'string' ||
    !text.trim() ||
    text.length > limit ||
    /[<>\x00-\x1f\x7f]/.test(text)
  )
    fail('Expected short plain text.')
  return text.trim()
}

export function skin(value) {
  if (
    !forms.includes(value?.form) ||
    typeof value.color !== 'string' ||
    !/^#[0-9a-f]{6}$/i.test(value.color)
  )
    fail('Invalid structure or light color.')
  return { form: value.form, color: value.color }
}

function ability(value) {
  if (typeof value?.power !== 'string' || !Object.hasOwn(powers, value.power))
    fail('Unknown ability.')
  return { ability: line(value.ability, 40), power: value.power }
}

function design(value) {
  const site = plot(value.site)
  const link = plot(value.link)
  if (site === link) fail('A link needs a different destination.')
  if (typeof value.effect !== 'string' || !Object.hasOwn(links, value.effect))
    fail('Unknown interaction.')
  return {
    site,
    link,
    effect: value.effect,
    ...skin(value),
    name: line(value.name, 40),
    action: line(value.action, 48),
    story: line(value.story, 180),
    riddle: line(value.riddle, 140),
    answer: line(value.answer, 36),
  }
}

// Allowlisted data only. No HTML, callbacks, or properties supplied by models
// are spread into a project. A malformed turn cannot partly grant an ability.
export function proposal(text) {
  if (typeof text !== 'string' || text.length > 5000) fail('Invalid proposal length.')
  let data
  try {
    data = JSON.parse(text.trim().replace(/^\x60{3}(?:json)?\s*|\s*\x60{3}$/gi, ''))
  } catch {
    fail('The model did not return a design in JSON.')
  }
  if (data?.pass === true) return null
  const gift = ability(data)
  if (data.site === null) return { gift }
  return { gift, plan: plot(data.plan), addition: design(data) }
}

const spendSource = (charge) => {
  let source = -1
  for (let i = 0; i < charge.length; i++) {
    const value = charge[i]
    if (Number.isFinite(value) && value >= 1 && (source === -1 || value > charge[source]))
      source = i
  }
  return source
}

export class Circuit {
  constructor(state) {
    this.charge = [0, 0, 0, 0]
    this.next = 2
    this.chain = this.cycles = 0
    this.designs = [null, null, null, null]
    this.gifts = []
    if (!state) return
    if (state.version !== 1 || state.charge?.length !== 4 || state.designs?.length !== 4)
      fail('Unknown world save.')
    this.next = plot(state.next)
    this.chain = count(state.chain, 3)
    this.cycles = count(state.cycles, 1000000)
    this.charge = Array.from(state.charge, (n) => count(n, 9))
    this.designs = state.designs.map((d, i) => {
      if (d === null) return null
      if (d.site !== i) fail('Design belongs to another plot.')
      return {
        ...design(d),
        author: line(d.author, 64),
        awake: d.awake === true,
        solved: d.solved === true,
      }
    })
    this.gifts = state.gifts.map((g) => ({
      ...ability(g),
      id: line(g.id, 64),
      author: line(g.author, 64),
    }))
  }

  snapshot() {
    const { charge, next, chain, cycles, designs, gifts } = this
    return { version: 1, charge: [...charge], next, chain, cycles, designs, gifts }
  }

  get energy() {
    return this.charge.reduce((total, charge) => total + charge, 0)
  }

  canSpend() {
    return spendSource(this.charge) !== -1
  }

  addEnergy(site, n = 1) {
    plot(site)
    count(n, Number.MAX_SAFE_INTEGER)
    this.charge[site] = Math.min(9, this.charge[site] + n)
  }

  activate(site) {
    plot(site)
    const target = route[(route.indexOf(site) + 1) % 4]
    const combo = site === this.next && this.chain > 0
    this.chain = combo ? this.chain + 1 : 1
    this.next = target
    this.addEnergy(target)
    const d = this.designs[site]
    if (d) {
      d.awake = true
      this.addEnergy(d.link, d.effect === 'surge' ? 3 : 1)
    }
    const complete = this.chain === 4
    if (complete) {
      this.chain = 0
      this.cycles = Math.min(1000000, this.cycles + 1)
      for (const i of route) this.addEnergy(i)
    }
    return { target, complete, combo }
  }

  solve(site, answer) {
    const d = this.designs[plot(site)]
    if (!d?.awake || d.solved || d.answer.toLowerCase() !== answer.trim().toLowerCase())
      return false
    d.solved = true
    this.addEnergy(d.link, 2)
    return true
  }

  spend() {
    const source = spendSource(this.charge)
    if (source === -1) return false
    this.charge[source]--
    return true
  }
}
