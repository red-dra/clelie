import { execFileSync, spawnSync } from 'node:child_process'
import { fileURLToPath } from 'node:url'
import { section } from '../../docs/aether/proposal.js'

const binary = fileURLToPath(new URL('../../target/debug/clelie-studio-check', import.meta.url))

// The smoke tests run in a standalone JSContext with no host bindings.
// Never load a proposed module in Node or in the player's browser.
function check(source) {
  const run = spawnSync(binary, [], {
    input: source,
    encoding: 'utf8',
    timeout: 9000,
    killSignal: 'SIGKILL',
    env: { JSC_useJIT: 'false' },
    cwd: '/',
  })
  if (run.error?.code === 'ENOENT')
    throw Error('Reopen Crew Studio.command to build the game checker.')
  if (run.status !== 0) throw Error('Game smoke test failed or timed out.')
}

export function checkRuntime() {
  check(
    'typeof process === "undefined" && typeof fetch === "undefined" && typeof readFile === "undefined"',
  )
}

function moduleBody(source) {
  return source.replace(/^import .*$/gm, '').replace(/^export /gm, '')
}

// Three's bundled core is pinned to the same base as the scene. Supply a
// minimal renderer and drawing surface so geometry and movement run offscreen.
function sceneTest(read) {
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
    return objects > 0 && view.city.pads.length === 4 &&
      view.pos.distanceTo(start) > 0 && view.camera.matrixWorld.elements.every(Number.isFinite)
  `
}

function rulesTest(read) {
  return `
    ${moduleBody(read('circuit.js'))}
    const game = new Circuit()
    for (const site of route) game.activate(site)
    const saved = JSON.stringify(game.snapshot())
    const restored = new Circuit(JSON.parse(saved))
    return restored.cycles === 1 && saved === JSON.stringify(restored.snapshot())
  `
}

export function checkScope({ snapshot, content }, approved) {
  const candidate = section(content, snapshot.area)
  if (candidate !== approved || content !== snapshot.source.replace(snapshot.code, () => approved))
    throw Error('The change differs from the reviewed section.')
  const signatures = (code) =>
    code.match(/^(?:import .+|export (?:class|const|function) \w+|  \w+\([^\n]*\) \{)/gm) || []
  const next = signatures(content)
  if (
    !signatures(snapshot.source).every((line) => next.includes(line)) ||
    /\b(import|fetch|XMLHttpRequest|WebSocket|EventSource|navigator|location|localStorage|sessionStorage|indexedDB|eval|Function|Worker|globalThis|postMessage|require|process)\b|https?:\/\/|\x00/.test(
      candidate,
    )
  )
    throw Error('Game interface or capability check failed.')
}

export function validate({ snapshot, content }, approved) {
  checkScope({ snapshot, content }, approved)
  const read = (file) =>
    snapshot.path === 'docs/aether/' + file
      ? content
      : execFileSync('git', ['show', snapshot.base + ':docs/aether/' + file], { encoding: 'utf8' })
  const rules = snapshot.area === 'rules'
  check('"use strict"; (() => {\n' + (rules ? rulesTest(read) : sceneTest(read)) + '\n})()')
  return rules
    ? 'Circuit completion and save round trip'
    : 'Scene construction, day/night updates, movement and camera transforms (mock renderer)'
}
