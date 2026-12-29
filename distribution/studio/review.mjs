// The only code allowed to write to GitHub. This runs locally in Node.
// Paths, destination and branch names never come from game or model data.
import { execFileSync, spawnSync } from 'node:child_process'
import { randomUUID } from 'node:crypto'
import { mkdtempSync, writeFileSync, rmSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { areas, section, revise } from '../../docs/aether/proposal.js'

export const repository = 'red-dra/clelie'
const repositoryId = 1503745311
const git = (...args) => execFileSync('git', args, { encoding: 'utf8' })
function api(endpoint, method = 'GET', data) {
  const args = [
    'api',
    '--hostname',
    'github.com',
    'repos/' + repository + (endpoint ? '/' + endpoint : ''),
    '--method',
    method,
  ]
  if (data) args.push('--input', '-')
  const result = spawnSync('gh', args, {
    encoding: 'utf8',
    input: data ? JSON.stringify(data) : undefined,
    timeout: 30000,
  })
  if (result.status !== 0)
    throw Error('GitHub request failed. Check gh auth status and repository permissions.')
  return JSON.parse(result.stdout)
}

export function selectArea(area) {
  if (typeof area !== 'string' || !Object.hasOwn(areas, area)) throw Error('Unknown area.')
  const [name, file] = areas[area]
  const path = 'docs/aether/' + file
  const base = git('rev-parse', 'origin/main').trim()
  const blob = git('rev-parse', base + ':' + path).trim()
  const source = git('show', base + ':' + path)
  const code = section(source, area)
  if (source.indexOf(code) !== source.lastIndexOf(code)) throw Error('Ambiguous section.')
  return Object.freeze({ path, name, base, blob, area, source, code })
}

export function review(snapshot, changes) {
  if (!Array.isArray(changes) || changes.length === 0 || changes.length > 100)
    throw Error('Expected a crew proposal.')
  const text = changes.reduce(revise, snapshot.code)
  if (text === snapshot.code) throw Error('No change.')
  const content = snapshot.source.replace(snapshot.code, () => text)
  // Parse without evaluating, importing, installing or running the submission.
  const check = spawnSync(process.execPath, ['--input-type=module', '--check'], {
    input: content,
    encoding: 'utf8',
    timeout: 4000,
  })
  if (check.status !== 0) throw Error('JavaScript syntax check failed. Ask the crew to revise.')
  const dir = mkdtempSync(join(tmpdir(), 'clelie-review-'))
  try {
    writeFileSync(join(dir, 'original.js'), snapshot.source)
    writeFileSync(join(dir, 'proposed.js'), content)
    const diff = spawnSync(
      'git',
      [
        'diff',
        '--no-index',
        '--no-ext-diff',
        '--no-textconv',
        '--no-color',
        '--',
        'original.js',
        'proposed.js',
      ],
      { cwd: dir, encoding: 'utf8' },
    )
    if (diff.status !== 1 || !diff.stdout) throw Error('Unable to preview changes.')
    return Object.freeze({ snapshot, content, diff: diff.stdout, id: randomUUID() })
  } finally {
    rmSync(dir, { recursive: true, force: true })
  }
}

export function submit(proposal, call = api) {
  const { snapshot, content, id } = proposal
  const { base, blob, name, area, path } = snapshot
  const repo = call('')
  if (repo.id !== repositoryId || repo.full_name !== repository || repo.private !== true)
    throw Error('Unexpected repository or visibility. No branch created.')
  if (call('git/ref/heads/main').object.sha !== base)
    throw Error('Main has changed. Fetch origin and start again.')
  const head = 'crew/' + area + '-' + id.slice(0, 12)
  const title = 'Aether Isles · ' + name
  call('git/refs', 'POST', { ref: 'refs/heads/' + head, sha: base })
  try {
    const written = call('contents/' + path, 'PUT', {
      sha: blob,
      branch: head,
      message: title,
      content: Buffer.from(content).toString('base64'),
    })
    const commit = written.commit?.sha
    if (!commit || written.content?.path !== path) throw Error('Unexpected commit.')
    const pr = call('pulls', 'POST', {
      base: 'main',
      head,
      title,
      draft: true,
      body:
        'Submitted through Clelie Crew Studio. Changes are confined to ' +
        path +
        '. JavaScript syntax checked without executing the proposal.\n\n- [ ] Inspect the full diff and review behavior, access to data and save compatibility.\n- [ ] Test the game with isolated credentials, check performance and include before/after captures for visual changes.\n- [ ] Approve and merge for the next release. No deployment is triggered here.',
    })
    if (
      !Number.isSafeInteger(pr.number) ||
      pr.draft !== true ||
      pr.base?.repo?.id !== repositoryId ||
      pr.head?.repo?.id !== repositoryId ||
      pr.base.ref !== 'main' ||
      pr.base.sha !== base ||
      pr.head.ref !== head ||
      pr.head.sha !== commit
    )
      throw Error('Unexpected GitHub response.')
    return 'https://github.com/' + repository + '/pull/' + pr.number
  } catch {
    throw Error('Draft could not be verified. Check branch ' + head + ' on GitHub before retrying.')
  }
}
