// The work plan stays on the owner's computer. Paths, scenarios, validation
// flags and completion state belong to the host, never to the editor.
import { mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join, dirname } from 'node:path'
import { areas } from '../../docs/aether/proposal.js'
import { digest, root, runTool } from './formal.mjs'

const baseline = 'specs/island-contracts/spec.md'
const baselineText = () => readFileSync(join(root, 'openspec', baseline), 'utf8')
const read = (name) => readFileSync(join(root, name), 'utf8')
const cli = (cwd, args) => JSON.parse(runTool(process.env.CLELIE_OPENSPEC || 'openspec',
  [...args, '--json'], cwd, 'OpenSpec'))

function write(dir, file, text) {
  const path = join(dir, 'openspec', file)
  mkdirSync(dirname(path), { recursive: true, mode: 0o700 })
  writeFileSync(path, text, { mode: 0o600, flag: 'wx' })
}

export function materialize(dir, plan) {
  if (!/^edit-[a-z]+-[a-f0-9]{12}$/.test(plan.id)) throw Error('Invalid OpenSpec change name.')
  write(dir, 'config.yaml', read('openspec/config.yaml'))
  write(dir, baseline, plan.baseline)
  for (const file of ['.openspec.yaml', 'proposal.md', 'design.md', 'tasks.md', baseline])
    write(dir, 'changes/' + plan.id + '/' + file, plan.files[file])
}

function validatePlan(plan, complete) {
  const dir = mkdtempSync(join(tmpdir(), 'clelie-spec-'))
  try {
    materialize(dir, plan)
    const data = cli(dir, ['validate', '--all', '--strict', '--no-interactive'])
    if (data.items?.length !== 2 || !data.items.every((i) => i.valid === true) ||
        !data.items.some((i) => i.type === 'change' && i.id === plan.id))
      throw Error('OpenSpec did not validate the intended change and baseline.')
    const apply = cli(dir, ['instructions', 'apply', '--change', plan.id])
    if (apply.changeName !== plan.id || apply.schemaName !== 'spec-driven' ||
        apply.state !== (complete ? 'all_done' : 'ready') ||
        apply.progress?.total !== 3 || apply.progress.complete !== (complete ? 3 : 0))
      throw Error('OpenSpec artifacts or task progress are incomplete.')
    return Object.freeze({ ...plan, hash: digest(JSON.stringify([plan.baseline, plan.files])) })
  } finally {
    rmSync(dir, { recursive: true, force: true })
  }
}

const plans = new WeakMap()
export function specify(snapshot, focus) {
  const { area, path, base, name } = snapshot
  if (!Object.hasOwn(areas, area) || 'docs/aether/' + areas[area][1] !== path)
    throw Error('Unknown OpenSpec target.')
  const goal = focus || 'Apply a maintainer-reviewed edit to ' + name + '.'
  if (typeof goal !== 'string' || goal.length > 350 || /[\r\n\x00]/.test(goal))
    throw Error('Invalid OpenSpec focus.')
  const current = baselineText()
  const heading = area === 'rules' ? 'Circuit progression'
    : area === 'guidance' ? 'Read-only guidance' : 'Navigable scene'
  const requirement = current.split('### Requirement: ' + heading + '\n')[1]
    ?.split('### Requirement:')[0].trim()
  if (!requirement?.includes('#### Scenario:')) throw Error('Missing island acceptance scenarios.')
  const invariant = requirement.split('\n')[0]
  const id = 'edit-' + area + '-' + digest(JSON.stringify([base, goal, current])).slice(0, 12)
  const context = Object.freeze({ change: id, outcome: goal, invariant,
    scenarios: requirement.split('#### Scenario: ').slice(1).map((s) => s.trim()).join('\n') })
  const files = Object.freeze({
    '.openspec.yaml': 'schema: spec-driven\n',
    'proposal.md': '## Why\n\n' + goal + '\n\n## What Changes\n\nEdit only ' + name +
      '.\n\n## Capabilities\n\n### Modified Capabilities\n- `island-contracts`\n\n## Impact\n\n' + path + '\n',
    'design.md': '## Context\n\nPinned base ' + base + '.\n\n## Decisions\n\nUse literal edits to ' +
      name + '. Preserve saves and APIs.\n\n## Risks / Trade-offs\n\n' + invariant +
      ' Check the requested outcome independently after bounded implementation tests.\n',
    [baseline]: '## ADDED Requirements\n\n### Requirement: ' + name + ' ' + id +
      '\n\nThe edited section SHALL preserve the existing contract while delivering this outcome. ' +
      goal + '\n\n#### Scenario: Player outcome\n- **WHEN** the player uses ' + name +
      '\n- **THEN** ' + goal + '\n\n' + requirement.slice(requirement.indexOf('#### Scenario:')) + '\n',
    'tasks.md': '## 1. Implement and verify\n- [ ] 1.1 Edit the selected section\n' +
      '- [ ] 1.2 Check scope, Lean predictions and game behavior\n' +
      '- [ ] 1.3 Review the final revision against the player outcome\n',
  })
  const plan = validatePlan({ id, files, baseline: current, context, base, area }, false)
  plans.set(plan, digest(read('openspec/config.yaml')))
  return plan
}

export function assertCurrentPlan(plan, snapshot) {
  if (plans.get(plan) !== digest(read('openspec/config.yaml')) || plan.base !== snapshot.base || plan.area !== snapshot.area ||
      plan.baseline !== baselineText()) throw Error('OpenSpec plan changed. Prepare the edit again.')
}

export function completePlan(plan, snapshot) {
  assertCurrentPlan(plan, snapshot)
  const files = Object.freeze({
    ...plan.files, 'tasks.md': plan.files['tasks.md'].replaceAll('- [ ]', '- [x]'),
  })
  return validatePlan({ ...plan, files }, true)
}
