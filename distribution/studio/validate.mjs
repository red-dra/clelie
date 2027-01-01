import { execFileSync, spawnSync } from 'node:child_process'
import { fileURLToPath } from 'node:url'
import { statSync, mkdirSync, renameSync } from 'node:fs'
import { dirname } from 'node:path'
import { isDeepStrictEqual } from 'node:util'
import { checkSceneAccess } from './scene-access.mjs'
import { proofs } from './formal.mjs'
import { section } from '../../docs/aether/proposal.js'

const binary = fileURLToPath(new URL('../../target/debug/clelie-studio-check', import.meta.url))

// Check the author's document before review, and again before any GitHub
// request. Never promote a failed answer by just deleting its status line.
export function reportTitle(text) {
  if (typeof text !== 'string' || Buffer.byteLength(text) > 65536)
    throw Error('Missing or oversized task report.')
  if (/^[ \t]*\*\*No PR submitted\.\*\*/m.test(text))
    throw Error('An answer with a publication warning cannot become a report.')
  const document = text.split(/^\*\*World library\*\*\s*$/m, 1)[0]
  const heading = document.match(/^# +([^\r\n]+)\r?\n/)
  const title = heading?.[1].replace(/[@#]/g, '').trim()
  if (!title || !document.slice(heading[0].length).trim())
    throw Error('A report needs a Markdown title and a body before the source list.')
  return Array.from(title).slice(0, 95).join('')
}

// The smoke tests run in a standalone JSContext with no host bindings.
// Never load a proposed module in Node or in the player's browser.
function check(source, counterexample) {
  const run = spawnSync(binary, [], {
    input: source,
    encoding: 'utf8',
    timeout: 9000,
    killSignal: 'SIGKILL',
    env: { JSC_useJIT: 'false' },
    cwd: '/',
  })
  if (run.error?.code === 'ENOENT')
    throw Error('Build the local game checker in the Clelie checkout.')
  if (run.status === 1 && counterexample && /^\d{1,5}$/.test(run.stdout))
    throw Error('Implementation disagrees with Lean. ' + counterexample(Number(run.stdout)))
  if (run.status !== 0) throw Error('Game smoke test failed or timed out.')
}

export function checkRuntime() {
  const source = fileURLToPath(new URL('./check.c', import.meta.url))
  const built = statSync(binary, { throwIfNoEntry: false })
  if ((!built || built.mtimeMs < statSync(source).mtimeMs) && process.platform === 'darwin') {
    mkdirSync(dirname(binary), { recursive: true })
    const output = binary + '.' + process.pid
    const build = spawnSync('cc', [
      '-Wall',
      '-Werror',
      '-framework',
      'JavaScriptCore',
      source,
      '-o',
      output,
    ])
    if (build.status !== 0)
      throw Error('Install Xcode command line tools to build the game checker.')
    renameSync(output, binary)
  }
  check(
    'typeof process === "undefined" && typeof fetch === "undefined" && typeof readFile === "undefined"',
  )
}

function moduleBody(source) {
  return source.replace(/^import .*$/gm, '').replace(/^export /gm, '')
}

// Three's bundled core is pinned to the same base as the scene. Supply a
// minimal renderer and drawing surface so geometry and movement run offscreen.
function sceneTest(read, cases) {
  const core = read('vendor/three.core.min.js').replace(
    /export\{([^}]+)\};?\s*$/,
    (_, names) =>
      'return {' +
      names
        .split(',')
        .map((pair) => pair.split(' as ').reverse().join(':'))
        .join(',') +
      '}',
  )
  return `
    const window = {isles:{}}, devicePixelRatio = 1, Path2D = class {}, AbortController = class {}
    const brush = new Proxy({}, { get: () => () => ({addColorStop(){}}) })
    const document = {createElement: () => ({getContext: () => brush})}
    const T = (() => { ${core} })()
    T.WebGLRenderer = class {
      constructor(){this.shadowMap={}}
      setPixelRatio(){}
      render(scene, camera){scene.updateMatrixWorld(); camera.updateMatrixWorld()}
    }
    const {seeded, avenue, facade, foliage, glow, atmosphere} = (() => {
      ${moduleBody(read('materials.js'))}
      return {seeded, avenue, facade, foliage, glow, atmosphere}
    })()
    ${moduleBody(read('scene.js'))}
    const sites = [[240,430],[768,120],[1250,430],[768,745]].map(([x,y],id) =>
      ({x,y,id,job:{plan:{id},phase:1,progress:1}}))
    const view = new View(null, sites, [{id:0, color:'#ffffff'}])
    const start = view.pos.clone()
    for (const light of ['dawn', 'night']) {
      view.step(1/60, {x:1,z:0}, 1, light, [])
      view.first = true
    }
    let objects = 0
    view.scene.traverse(obj => {
      if (!obj.matrixWorld.elements.every(Number.isFinite)) throw Error('Invalid transform')
      if (obj.isMesh) objects++
    })
    // Exercise every combination of accepted/rejected samples of a
    // 1.32-unit sprint. Stubs isolate canMove from visual geometry changes.
    const allowed = view.city.allowed
    const saved = view.pos.clone()
    const masks = ${JSON.stringify(cases.moves)}
    for (let mask = 0; mask < masks.length; mask++) {
      view.pos.set(0, 0, 0)
      view.city.allowed = p => !!(mask & (1 << (Math.round(p.x * 7 / 1.32) - 1)))
      const expected = masks[mask] === '1'
      if (view.canMove(1.32, 0) !== expected || view.pos.x !== (expected ? 1.32 : 0) ||
          view.pos.y !== 0 || view.pos.z !== 0) return mask
    }
    view.city.allowed = allowed
    view.pos.copy(saved)
    return objects > 0 && view.city.pads.length === 4 &&
      view.pos.distanceTo(start) > 0 && view.camera.matrixWorld.elements.every(Number.isFinite)
  `
}

function rulesTest(read, cases) {
  return `
    ${moduleBody(read('circuit.js'))}
    const predictions = ${JSON.stringify(cases.activate)}
    for (let i = 0; i < predictions.length; i++) {
      const [chain, next, site, initial, old, target, progress, cycles, complete, combo,
        ...charge] = predictions[i]
      const state = new Circuit()
      state.chain = chain
      state.next = next
      state.cycles = old
      state.charge.fill(initial)
      const result = state.activate(site)
      if (result.target !== target || state.next !== target || result.combo !== !!combo ||
          result.complete !== !!complete || state.chain !== progress || state.cycles !== cycles ||
          JSON.stringify(state.charge) !== JSON.stringify(charge)) return 10000 + i
    }
    const sources = ${JSON.stringify(cases.spend)}
    for (let i = 0; i < sources.length; i++) {
      const state = new Circuit()
      const expected = [1,10,100,1000].map(place => Math.floor(i/place) % 10)
      state.charge = expected.slice()
      const source = Number(sources[i])
      if (source) expected[source-1]--
      if (state.canSpend() !== !!source || state.spend() !== !!source ||
          JSON.stringify(state.charge) !== JSON.stringify(expected)) return i
    }
    const game = new Circuit()
    for (const site of route) game.activate(site)
    const saved = JSON.stringify(game.snapshot())
    const restored = new Circuit(JSON.parse(saved))
    return restored.cycles === 1 && saved === JSON.stringify(restored.snapshot())
  `
}

function guidanceTest(read, cases) {
  return `
    ${moduleBody(read('circuit.js'))}
    ${moduleBody(read('evolution.js'))}
    const sites = ['Zenith', 'Verdant', 'Port Helix', 'Prism'].map((name, id) =>
      ({id, name, job: {phase:4, plan:{name:'Station', action:'Light the beacon'}}}))
    const esc = String
    let output = ''
    const $ = id => {
      if (id !== 'visit') throw Error('Unexpected control')
      return {insertAdjacentHTML: (position, text) => { output += text }}
    }
    const state = new Circuit()
    const examples = ${JSON.stringify(cases.activate.filter((_, i) => i % 9 === 0))}
    for (let i = 0; i < examples.length; i++) {
      const [chain, next, id] = examples[i]
      state.chain = chain
      state.next = next
      const start = JSON.stringify(state.snapshot())
      const site = sites[id]
      output = ''
      Evolution.prototype.details.call({state}, {...site.job, site})
      if (!output.includes(site.name) || output.includes('undefined') ||
          start !== JSON.stringify(state.snapshot())) return i
    }
    return true
  `
}

// Conservative screen, not a security boundary. Keep the existing browser
// integration lines intact, disallow new global access and escaped names.
function sensitiveLines(code) {
  const sensitive =
    /\b(?:window|self|global|document|frames|opener|Reflect|constructor|__proto__|prototype|setTimeout|setInterval)\b|\\[ux]/u
  return code.split('\n').filter((line) => sensitive.test(line))
}

export function checkScope({ snapshot, content }, approved) {
  const candidate = section(content, snapshot.area)
  if (
    snapshot.area === 'movement' &&
    /\binput\.jump\b/.test(candidate) &&
    !/\binput\.jump\b/.test(snapshot.code)
  )
    throw Error('The movement controller supplies no jump input. Use an existing control.')
  if (candidate !== approved || content !== snapshot.source.replace(snapshot.code, () => approved))
    throw Error('The change differs from the reviewed section.')
  const signatures = (code) =>
    code.match(/^(?:import .+|export (?:class|const|function) \w+|  \w+\([^\n]*\) \{)/gm) || []
  const next = signatures(content)
  if (
    !signatures(snapshot.source).every((line) => next.includes(line)) ||
    !isDeepStrictEqual(sensitiveLines(snapshot.code), sensitiveLines(candidate)) ||
    /\b(import|fetch|XMLHttpRequest|WebSocket|EventSource|navigator|location|localStorage|sessionStorage|indexedDB|eval|Function|Worker|globalThis|postMessage|require|process)\b|https?:\/\/|\x00/.test(
      candidate,
    )
  )
    throw Error('Game interface or capability check failed.')
  checkSceneAccess(content, snapshot.source.indexOf(snapshot.code), candidate.length)
}

export function validate({ snapshot, content }, approved) {
  checkScope({ snapshot, content }, approved)
  const read = (file) =>
    snapshot.path === 'docs/aether/' + file
      ? content
      : execFileSync('git', ['show', snapshot.base + ':docs/aether/' + file], { encoding: 'utf8' })
  return gameCases(snapshot.area, read)
}

// The project command checks the working tree. Publication always supplies
// the pinned base and exact reviewed replacement through validate above.
export function gameCases(area, read) {
  const cases = proofs()
  checkRuntime()
  const [test, label] = {
    rules: [rulesTest, 'Circuit completion and save round trip'],
    guidance: [guidanceTest, 'Island prompts and unchanged circuit state'],
  }[area] || [
    sceneTest,
    'Scene construction, day/night updates, movement and camera transforms (mock renderer)',
  ]
  check('"use strict"; (() => {\n' + test(read, cases) + '\n})()', (id) => {
    if (test === sceneTest)
      return 'canMove(1.32, 0), seven allowed samples (low bit first), mask ' + id +
        '. Expected ' + (cases.moves[id] === '1' ? 'full movement.' : 'rejection without moving.')
    if (test === rulesTest && id < 10000)
      return 'spend with charge [' + String(id).padStart(4, '0').split('').reverse() +
        ']. Expected ' + (id ? 'one debit at index ' + (Number(cases.spend[id]) - 1) : 'no debit')
    const row = cases.activate[test === rulesTest ? id - 10000 : id * 9]
    if (!row) return 'Invalid example id.'
    const [chain, next, site, initial, old, target, progress, cycles, , , ...charge] = row
    const start = 'chain=' + chain + ', next=' + next + ', site=' + site
    return test === rulesTest
      ? start + ', charge=' + initial + ' each, cycles=' + old + '. Expected target=' + target +
        ', chain=' + progress + ', cycles=' + cycles + ', charge=[' + charge + '].'
      : start + '. Expected island name and no circuit mutation.'
  })
  return label + ' · ' + (test === rulesTest
    ? '576 activation cases and all 10,000 spend balances'
    : test === sceneTest ? '128 movement sample masks' : '64 guidance states')
}
