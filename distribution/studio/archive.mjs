// Per-PR records are private. Archive only after GitHub confirms both the
// reviewed head and the actual merged game bytes. Never edit the checkout.
import { existsSync, mkdirSync, mkdtempSync, readFileSync, readdirSync,
  renameSync, rmSync, writeFileSync } from 'node:fs'
import { homedir } from 'node:os'
import { join } from 'node:path'
import { pathToFileURL } from 'node:url'
import { areas } from '../../docs/aether/proposal.js'
import { digest, runTool } from './formal.mjs'
import { materialize } from './specification.mjs'

const store = join(homedir(), '.clelie', 'verification')
const commitId = /^[0-9a-f]{40}$/
const number = (n) => {
  if (!Number.isSafeInteger(n) || n < 1) throw Error('Invalid pull number.')
  return String(n)
}

export function saveRecord({ pull, commit }, evidence, plan, dir = store) {
  const key = number(pull)
  if (!commitId.test(commit)) throw Error('Missing verified commit.')
  mkdirSync(dir, { recursive: true, mode: 0o700 })
  writeFileSync(join(dir, key + '.json'), JSON.stringify({ commit, evidence, plan }),
    { flag: 'wx', mode: 0o600 })
}

export async function archiveMerged(pull, api, dir = store) {
  const key = number(pull)
  const record = join(dir, key + '.json')
  const destination = join(dir, key)
  if (!existsSync(record) || existsSync(destination)) return false
  const { commit, evidence, plan } = JSON.parse(readFileSync(record, 'utf8'))
  if (!commitId.test(commit) || !Object.hasOwn(areas, plan.area) ||
      !/^edit-[a-z]+-[a-f0-9]{12}$/.test(plan.id) || plan.id !== evidence.change ||
      digest(JSON.stringify([plan.baseline, plan.files])) !== evidence.spec)
    throw Error('Invalid local verification record.')
  const pr = await api('pulls/' + key)
  if (pr.number !== pull || pr.merged !== true || pr.base?.ref !== 'main' ||
      pr.base?.repo?.id !== 1503745311 || pr.head?.repo?.id !== 1503745311 ||
      pr.head?.sha !== commit || !commitId.test(pr.merge_commit_sha)) return false
  const path = 'docs/aether/' + areas[plan.area][1]
  const file = await api('contents/' + path + '?ref=' + pr.merge_commit_sha)
  if (file.path !== path || file.type !== 'file' || file.encoding !== 'base64' ||
      digest(Buffer.from(file.content, 'base64')) !== evidence.file) return false

  const staging = mkdtempSync(join(dir, '.merge-'))
  const tool = process.env.CLELIE_OPENSPEC || 'openspec'
  try {
    materialize(staging, plan)
    const result = JSON.parse(runTool(tool, ['archive', plan.id, '--yes', '--json'], staging, 'OpenSpec'))
    if (result.archive?.change !== plan.id || !result.archive.specsUpdated)
      throw Error('OpenSpec did not sync this change.')
    runTool(tool, ['validate', '--all', '--strict', '--no-interactive'], staging, 'OpenSpec')
    runTool(tool, ['validate', '--archived', '--strict', '--no-interactive'], staging, 'OpenSpec')
    writeFileSync(join(staging, 'receipt.json'), JSON.stringify({
      pull, commit, merge: pr.merge_commit_sha, evidence,
    }), { mode: 0o600 })
    renameSync(staging, destination)
    return true
  } finally {
    rmSync(staging, { recursive: true, force: true })
  }
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href && existsSync(store)) {
  const { api } = await import('./review.mjs')
  const keys = process.argv.length > 2 ? process.argv.slice(2)
    : readdirSync(store).filter((s) => /^\d+\.json$/.test(s)).map((s) => s.slice(0, -5))
  for (const key of keys) {
    if (await archiveMerged(Number(key), api)) console.log('Archived verified PR #' + key)
  }
}
