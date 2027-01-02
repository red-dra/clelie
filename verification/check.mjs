// Trusted checkout command. Studio runs only the fixed proof and isolated
// game checks per proposal. Cargo and browser tests belong to this command.
import { spawnSync } from 'node:child_process'
import { readFileSync, readdirSync, existsSync } from 'node:fs'
import { join } from 'node:path'
import { proofs, root } from '../distribution/studio/formal.mjs'
import { gameCases } from '../distribution/studio/validate.mjs'

function run(command, ...args) {
  const rustTests = command === 'cargo' && args[0] === 'test'
  const result = spawnSync(command, args, {
    cwd: root, stdio: rustTests ? ['inherit', 'pipe', 'inherit'] : 'inherit',
    encoding: 'utf8', maxBuffer: 16 * 1024 * 1024,
    env: { ...process.env, OPENSPEC_TELEMETRY: '0' },
  })
  if (result.error) throw result.error
  if (rustTests) process.stdout.write(result.stdout)
  if (result.status !== 0) throw Error(command + ' failed.')
  if (rustTests) {
    // A cargo filter matching zero tests also exits successfully.
    for (const name of ['credit', 'authorization', 'scheduler', 'retry', 'context', 'exchange', 'handoff']) {
      if (!result.stdout.includes('::lean_agreement_' + name + ' ... ok'))
        throw Error('Missing Rust agreement test for ' + name)
    }
  }
}

const full = process.argv.includes('--full')
const openSpec = process.env.CLELIE_OPENSPEC || 'openspec'
run(openSpec, 'validate', '--all', '--strict', '--no-interactive')
if (existsSync(join(root, 'openspec/changes/archive')))
  run(openSpec, 'validate', '--archived', '--strict', '--no-interactive')
const model = proofs()
console.log('Checked Lean ' + model.version + ' · ' + model.hash)
for (const area of ['rules', 'guidance', 'movement']) {
  console.log(gameCases(area, (name) => readFileSync(join(root, 'docs/aether', name), 'utf8')))
}
run('cargo', 'test', '--locked', '--workspace', ...(full ? [] : ['lean_agreement']), '--', '--test-threads=1')
if (full) {
  run(process.execPath, '--test', ...readdirSync(join(root, 'tests'))
    .filter((f) => f.endsWith('.test.mjs')).map((f) => 'tests/' + f))
  run('cargo', 'build', '--locked', '-p', 'clelie-cli')
  for (const suite of ['studio', 'aether', 'crew-tools', 'handoff'])
    run(process.execPath, 'tests/' + suite + '.e2e.cjs')
}
