// Only the maintainer's proof file is executable. Inputs from a crew task
// never enter Lean, its search path, command arguments or working directory.
import { spawnSync } from 'node:child_process'
import { createHash } from 'node:crypto'
import { existsSync, readFileSync } from 'node:fs'
import { join } from 'node:path'
import { fileURLToPath } from 'node:url'

export const root = fileURLToPath(new URL('../../', import.meta.url))
export const digest = (bytes) => createHash('sha256').update(bytes).digest('hex')
const proof = join(root, 'verification/Clelie.lean')
const theorems = [
  'externalCrew', 'quarantine', 'queueFirst', 'oldestFirst', 'permanentReady', 'onceMerged', 'noCredit',
  'checkedRelease', 'retryBound', 'protectedEvidence', 'scopedExchange', 'publicOmission', 'cycleIff', 'cyclesBounded', 'routeOrder', 'energyCap', 'spendMax', 'blocked',
]
const foundations = new Set(['propext', 'Classical.choice', 'Quot.sound'])
const failure = (message) => Object.assign(Error(message), { fatal: true })

export function runTool(command, args, cwd, name) {
  const { PATH, HOME, ELAN_HOME } = process.env
  const out = spawnSync(command, args, {
    cwd, encoding: 'utf8', timeout: 30000, killSignal: 'SIGKILL',
    env: { PATH, HOME, ELAN_HOME, OPENSPEC_TELEMETRY: '0', CI: '1', NO_COLOR: '1' },
  })
  if (out.status !== 0) {
    const detail = out.error?.code === 'ENOENT' ? 'missing executable'
      : out.signal || (out.stdout || out.stderr || '').trim().slice(0, 240)
    throw failure(name + ' failed (' + detail + '). See verification/README.md.')
  }
  return out.stdout.trim()
}

export function parseProof(log) {
  const rows = {}
  const required = new Set(theorems)
  for (const line of log.split('\n')) {
    const proof = line.match(/^'Clelie\.(\w+)' (?:does not depend on any axioms|depends on axioms: \[([^\]]*)\])$/)
    if (proof && required.delete(proof[1]) &&
        (!proof[2] || proof[2].split(', ').every((name) => foundations.has(name)))) continue
    const row = line.match(/^(auth|pick|points|retry|context|exchange|handoff|release|moves|spend|activate) (.+)$/)
    if (!row || Object.hasOwn(rows, row[1])) throw failure('Unexpected Lean output or axiom.')
    rows[row[1]] = row[2]
  }
  if (required.size) throw failure('Missing checked theorem ' + [...required][0])
  const predictions = ['auth', 'pick', 'points', 'retry', 'context', 'exchange', 'handoff'].map((key) => key + ' ' + rows[key] + '\n').join('')
  if (predictions !== readFileSync(join(root, 'verification/decisions.txt'), 'utf8'))
    throw failure('Rust predictions diverged from Lean. Review verification/decisions.txt.')
  if (!/^[01]{64}$/.test(rows.release) || !/^[01]{128}$/.test(rows.moves) ||
      !/^[0-4]{10000}$/.test(rows.spend)) throw failure('Incomplete Lean decision table.')
  const activate = JSON.parse(rows.activate)
  if (!Array.isArray(activate) || activate.length !== 576 || !activate.every((row) =>
    Array.isArray(row) && row.length === 14 && row.every(Number.isSafeInteger)))
    throw failure('Incomplete Lean circuit predictions.')
  return { ...rows, activate: Object.freeze(activate.map(Object.freeze)) }
}

let cached
export function proofs() {
  const version = readFileSync(join(root, 'lean-toolchain'), 'utf8').trim().split(':v')[1]
  const local = join(root, 'target/verification/lean-' + version + '-darwin_aarch64/bin/lean')
  const command = process.env.CLELIE_LEAN || (existsSync(local) ? local : 'lean')
  const hash = digest(readFileSync(proof))
  const key = JSON.stringify([version, command, hash, digest(readFileSync(join(root, 'verification/decisions.txt')))])
  if (cached?.key === key) return cached
  const reported = runTool(command, ['--version'], root, 'Lean ' + version)
  if (!reported.startsWith('Lean (version ' + version + ','))
    throw failure('Install Lean ' + version + ' from lean-toolchain.')
  const cases = parseProof(runTool(command, ['--run', proof], root, 'Lean proof check'))
  if (digest(readFileSync(proof)) !== hash) throw failure('Lean source changed during verification.')
  cached = Object.freeze({ key, version, hash, ...cases })
  return cached
}

// Use the table computed by the very definition in checkedRelease.
export function permit({ spec, checks, same, manual, approved, independent }) {
  const index = [spec, checks, same, manual, approved, independent]
    .reduce((n, flag, i) => n + (flag === true ? 2 ** i : 0), 0)
  return proofs().release[index] === '1'
}
