// The only code allowed to write to GitHub. This runs locally in Node.
// Paths, destination and branch names never come from game or model data.
import { execFileSync, spawnSync, execFile } from 'node:child_process'
import { createHash, randomUUID } from 'node:crypto'
import { mkdtempSync, writeFileSync, rmSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { areas, section, revise } from '../../docs/aether/proposal.js'
import { checkScope } from './validate.mjs'

export const repository = 'red-dra/clelie'
const repositoryId = 1503745311
const git = (...args) => execFileSync('git', args, { encoding: 'utf8' })
export function api(endpoint, method = 'GET', data, repo = repository) {
  const args = [
    'api',
    '--hostname',
    'github.com',
    'repos/' + repo + (endpoint ? '/' + endpoint : ''),
    '--method',
    method,
  ]
  if (data) args.push('--input', '-')
  return new Promise((resolve, reject) => {
    const child = execFile(
      'gh',
      args,
      { encoding: 'utf8', timeout: 30000, maxBuffer: 8 * 1024 * 1024 },
      (error, stdout) => {
        try {
          if (error) throw error
          resolve(JSON.parse(stdout))
        } catch {
          reject(Error('GitHub request failed. Check gh auth status and repository permissions.'))
        }
      },
    )
    child.stdin.on('error', () => {})
    child.stdin.end(data ? JSON.stringify(data) : undefined)
  })
}

export function mainRevision() {
  return git('rev-parse', 'origin/main').trim()
}

export function selectArea(area, base = mainRevision()) {
  if (typeof area !== 'string' || !Object.hasOwn(areas, area)) throw Error('Unknown area.')
  const [name, file] = areas[area]
  const path = 'docs/aether/' + file
  const blob = git('rev-parse', base + ':' + path).trim()
  const source = git('show', base + ':' + path)
  const code = section(source, area)
  if (source.indexOf(code) !== source.lastIndexOf(code)) throw Error('Ambiguous section.')
  return Object.freeze({ path, name, base, blob, area, source, code })
}

export function checkedSource(snapshot, text) {
  const content = snapshot.source.replace(snapshot.code, () => text)
  // Parse without evaluating, importing, installing or running the submission.
  const check = spawnSync(process.execPath, ['--input-type=module', '--check'], {
    input: content,
    encoding: 'utf8',
    timeout: 4000,
  })
  if (check.status !== 0) throw Error('JavaScript syntax check failed. Ask the crew to revise.')
  return content
}

export function review(snapshot, changes) {
  if (!Array.isArray(changes) || changes.length === 0 || changes.length > 100)
    throw Error('Expected a crew proposal.')
  const text = changes.reduce(revise, snapshot.code)
  if (text === snapshot.code) throw Error('No change.')
  const content = checkedSource(snapshot, text)
  checkScope({ snapshot, content }, text)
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

// Check before spending model quota, and again just before writing a branch.
export async function sourceHead(
  call = api,
  write = false,
  publicPRs = process.env.CLELIE_PUBLIC_PRS === '1',
) {
  const repo = await call('')
  if (repo.id !== repositoryId || repo.full_name !== repository || typeof repo.private !== 'boolean')
    throw Error('Unexpected repository or visibility. No branch created.')
  if (write && !repo.private && !publicPRs)
    throw Error('Repository visibility is public. Enable public PRs before submitting.')
  const push = repo.permissions?.push
  if (write && (repo.archived || push === false || (!repo.private && push !== true)))
    throw Error('The signed-in account cannot push to this repository.')
  return (await call('git/ref/heads/main')).object.sha
}

export async function availableAreas(base, call = api) {
  if ((await sourceHead(call, true)) !== base)
    throw Object.assign(Error('Main has changed. Fetch origin and start again.'), { stale: true })
  return openAreas(call)
}

export async function openAreas(call = api) {
  const available = new Set(Object.keys(areas))
  for (let page = 1; page <= 10; page++) {
    const pulls = await call('pulls?state=open&base=main&per_page=100&page=' + page)
    if (!Array.isArray(pulls)) throw Error('Cannot verify open pull requests.')
    for (const pr of pulls) {
      if (pr.head?.repo?.id !== repositoryId) continue
      for (const area of available)
        if (pr.head.ref.startsWith('crew/' + area + '-')) available.delete(area)
    }
    if (pulls.length < 100) return [...available]
  }
  throw Error('Unable to check all open crew proposals.')
}

export async function submit(proposal, call = api, beforeWrite = () => {}) {
  const { snapshot, content, id, test } = proposal
  const { base, blob, name, area, path } = snapshot
  if (!(await availableAreas(base, call)).includes(area))
    throw Error('This area already has an open crew PR. Review it before submitting another.')
  await beforeWrite()
  const head = 'crew/' + area + '-' + id.slice(0, 12)
  const title = 'Aether Isles · ' + name
  const body =
    'Submitted through Clelie Crew Studio. Changes are confined to ' +
    path +
    '. ' +
    (test
      ? 'The crew independently reviewed the final revision. Automated checks compared the edited section and recognized signatures and screened for restricted identifiers. These checks cannot establish safety. An isolated JavaScriptCore smoke test passed — ' +
        test +
        '.'
      : 'JavaScript syntax checked without executing the proposal.') +
    '\n\n- [ ] Inspect the full diff and review behavior, access to data and save compatibility.\n- [ ] Test the game with isolated credentials, check performance and include before/after captures for visual changes.\n- [ ] Approve and merge for the next release. No deployment is triggered here.'
  const { pull } = await publishFile(call, { base, head, title, path, blob, content, body })
  return 'https://github.com/' + repository + '/pull/' + pull
}

// Reports use the same repository, ready PR checks and single-file
// publisher as game edits. The report path is derived from its contents.
export async function publishReport(text, call = api, beforeWrite) {
  if (typeof text !== 'string' || !text.trim() || Buffer.byteLength(text) > 65536)
    throw Error('Missing or oversized task report.')
  const content = text.trimEnd() + '\n'
  const id = createHash('sha256').update(content).digest('hex').slice(0, 20)
  const base = await sourceHead(call, true)
  const head = 'crew/report-' + id
  const path = 'docs/research/' + id + '.md'
  const heading = content.match(/^# ([^\n]{1,95})\n/)?.[1]
  const title = 'Crew report · ' + (heading?.replace(/[@#]/g, '').trim() || 'Aether Isles')
  const body =
    'The Aether Isles crew submitted a task report for human review. This PR adds one Markdown document. Recommendations and proposed tests still need review. No game code or releases are changed.'
  const file = { base, head, title, path, content, body }
  if (!beforeWrite) return publishFile(call, file)
  let authorized = false
  try {
    return await publishFile(call, file, async () => {
      await beforeWrite()
      authorized = true
    })
  } catch (error) {
    // One automatic recovery on the same content-addressed branch. Never
    // retry a declined guard, a different revision, or a game edit.
    if (!authorized || (await sourceHead(call, true)) !== base) throw error
    return publishFile(call, file)
  }
}

// A dropped connection can leave a branch, a commit, or a ready PR. Only
// resume a single addition with exactly the saved report.
async function recoverReport(call, { base, head, path, content }) {
  const previous = await call(
    'pulls?state=all&base=main&head=' + encodeURIComponent('red-dra:' + head),
  )
  if (!Array.isArray(previous) || previous.length > 1) throw Error('Unexpected PR history.')
  const pr = previous[0]
  const refs = await call('git/matching-refs/heads/' + head)
  if (!Array.isArray(refs)) throw Error('Unexpected refs.')
  const branch = refs.find((r) => r.ref === 'refs/heads/' + head)
  if (!branch && !pr) return {}
  const commit = branch?.object?.sha
  if (!pr && commit === base) return { branch: true }
  if (!/^[0-9a-f]{40}$/.test(commit)) throw Error('Missing report commit.')
  const diff = await call('compare/' + base + '...' + commit)
  if (
    diff.ahead_by !== 1 ||
    diff.files?.length !== 1 ||
    diff.files[0].filename !== path ||
    diff.files[0].status !== 'added'
  )
    throw Error('Unexpected report changes.')
  const file = await call('contents/' + path + '?ref=' + commit)
  if (
    file.type !== 'file' ||
    file.encoding !== 'base64' ||
    file.path !== path ||
    Buffer.from(file.content, 'base64').toString() !== content
  )
    throw Error('Report changed.')
  return { branch: true, commit, pr }
}

async function publishFile(call, file, beforeWrite) {
  const { base, head, title, path, blob, content, body } = file
  try {
    const prior = blob ? {} : await recoverReport(call, file)
    await beforeWrite?.()
    if (!prior.branch) await call('git/refs', 'POST', { ref: 'refs/heads/' + head, sha: base })
    let commit = prior.commit
    if (!commit) {
      const written = await call('contents/' + path, 'PUT', {
        ...(blob ? { sha: blob } : {}),
        branch: head,
        message: title,
        content: Buffer.from(content).toString('base64'),
      })
      commit = written.commit?.sha
      if (!commit || written.content?.path !== path || (!blob && !/^[0-9a-f]{40}$/.test(commit)))
        throw Error('Unexpected commit.')
    }
    const pr =
      prior.pr || (await call('pulls', 'POST', { base: 'main', head, title, draft: false, body }))
    if (
      !Number.isSafeInteger(pr.number) ||
      pr.number < 1 ||
      pr.state !== 'open' ||
      pr.draft !== false ||
      pr.base?.repo?.id !== repositoryId ||
      pr.head?.repo?.id !== repositoryId ||
      pr.base.ref !== 'main' ||
      pr.base.sha !== base ||
      pr.head.ref !== head ||
      pr.head.sha !== commit
    )
      throw Error('Unexpected GitHub response.')
    return { pull: pr.number, commit }
  } catch {
    throw Error(
      'Ready PR could not be verified. Check branch ' + head + ' on GitHub before retrying.',
    )
  }
}
