import test from 'node:test'
import assert from 'node:assert/strict'
import { execFileSync } from 'node:child_process'
import { mkdtempSync, rmSync, writeFileSync, readFileSync } from 'node:fs'
import { join } from 'node:path'
import { tmpdir } from 'node:os'
import { pathToFileURL } from 'node:url'
import { WorldLibrary, runTask } from '../distribution/studio/library.mjs'
import { contract } from '../distribution/studio/workflow.mjs'
import {
  mainRevision,
  repository,
  selectArea,
  review,
  publishReport,
} from '../distribution/studio/review.mjs'
import { validate } from '../distribution/studio/validate.mjs'
import { requestsPull, revise } from '../docs/aether/proposal.js'

const main = mainRevision()

test('only direct publication requests require Auto', () => {
  for (const text of ['Review, revise and submit prs of solutions.', 'Open a PR.',
    'Please create a new pull request', 'Improve lighting, then publish separate PRs'])
    assert(requestsPull(text), text)
  for (const text of ['Do not open a PR', "Please don't submit PRs", 'Review open PRs',
    'How do I open a PR?', 'Please explain how to submit a pull request', 'Check PR #2'])
    assert(!requestsPull(text), text)
})

test('a PR request blocks before any calls or stops on an answer-only plan', async () => {
  const job = { models: ['one', 'two'], passes: 0, text: 'Revise and submit PRs.' }
  const { library, log } = fixture()
  let calls = 0
  const options = {
    library,
    status() {},
    send: async () => {
      calls++
      return { text: '{"action":"answer"}' }
    },
  }
  await assert.rejects(runTask({ ...job, access: 'research' }, options), /Select Auto/)
  await assert.rejects(runTask({ ...job, access: 'auto', models: ['one'] }, options), /two models/)
  await assert.rejects(runTask({ ...job, text: 'Improve', brief: 'Open a PR.' }, options), /Select Auto/)
  assert.equal(calls, 0)
  assert.deepEqual(log, [])
  await assert.rejects(runTask({ ...job, access: 'auto' }, options), /No PR opened/)
  assert.equal(calls, 1)
})

test('stage contracts only select known inputs and reject partial instructions', () => {
  const rule =
    '# Scope\n## Inputs\n- research\n## Process\nUse relevant findings\n## Outputs\nA decision'
  assert.deepEqual(contract('04-review', rule).names, ['research'])
  for (const key of ['taskNotes', 'world', '../notes', 'constructor', 'research\n- research'])
    assert.throws(() => contract('04-review', rule.replace('research', key)), /contract/)
  assert.throws(() => contract('03-edit', rule.split('## Outputs')[0]), /contract/)
  assert.throws(() => contract('../../untrusted'), /Unknown workflow stage/)
})

test('planner, editor and reviewer receive distinct context and a shared acceptance check', async () => {
  const { library } = fixture()
  const prompts = []
  const job = {
    models: ['one', 'two'],
    text: 'Adjust fog',
    access: 'auto',
    passes: 0,
    brief: 'Keep paths visible.',
    world: { marker: 'island-only' },
    previous: 'stale checkpoint',
    checkpoint: {
      task: 4, revision: 8, completed_passes: 1, last_pass: 7,
      delivery: { reply: 7, pull: 13 }, previous_result: 'discussion-only',
    },
  }
  const result = await runTask(job, {
    library,
    status: () => {},
    guard: () => {},
    publish: async () => {
      throw Error('unexpected publication')
    },
    send: async ({ brief }) => {
      prompts.push(brief)
      const message = JSON.parse(brief.split('\n')[1])
      if (brief.startsWith('Choose')) return { text: JSON.stringify(target) }
      if (brief.startsWith('Propose'))
        return {
          text: JSON.stringify({
            edits: [
              {
                find: message.feedback ? '0xffaabb' : '0xf0bdca',
                replace: message.feedback ? '0x112233' : '0xffaabb',
              },
            ],
          }),
        }
      return { text: JSON.stringify({ approve: false, finding: 'Check bridge visibility' }) }
    },
  })
  const files = result.artifacts
  assert.equal(result.action, 'answer')
  assert.match(result.warning, /unresolved/)
  assert.deepEqual(
    files.reviews.map((r) => [r.revision, r.approved]),
    [
      [1, false],
      [2, false],
    ],
  )
  assert.equal(files.edits.length, 2)
  assert.equal(files.research.base, main)
  assert.deepEqual(
    files.research.calls.map((c) => c.bytes),
    prompts.map((p) => Buffer.byteLength(p)),
  )
  const inputs = prompts.map((p) => JSON.parse(p.split('\n')[1]))
  assert(inputs.every((p) => p.approvedBrief === job.brief && p.guidance.process))
  const [planner, edit, reviewer] = inputs
  assert.equal(planner.world.marker, 'island-only')
  assert.equal(planner.taskNotes, job.checkpoint.previous_result)
  assert.equal(planner.taskState.revision, 8)
  assert.equal(planner.taskState.delivery.pull, 13)
  assert(!edit.taskState && !reviewer.taskState)
  assert(!planner.code && !planner.research)
  assert(edit.research.length && !edit.world && !edit.taskNotes && edit.guidance.rules)
  assert(!reviewer.research && !reviewer.taskNotes && !reviewer.world)
  assert.equal(reviewer.code, selectArea('sky').code.replace('0xf0bdca', '0xffaabb'))
  assert(!JSON.stringify(files).includes('discussion-only'))
  assert(!JSON.stringify(files).includes('island-only'))
})
const prior = execFileSync('git', ['rev-parse', main + '~1'], { encoding: 'utf8' }).trim()
const repo = { private: true, id: 1503745311, full_name: repository }
const head = (sha) => ({ object: { sha } })
const target = {
  action: 'improve',
  area: 'sky',
  focus: 'Increase fog contrast',
  reads: [{ key: 'controls', find: 'const input' }],
}

function fixture({ sha = main, pulls = [] } = {}) {
  const log = []
  const call = (endpoint, method = 'GET') => {
    assert.equal(method, 'GET')
    log.push(endpoint)
    if (!endpoint) return repo
    if (endpoint.startsWith('pulls?')) return pulls
    assert.equal(endpoint, 'git/ref/heads/main')
    return head(sha)
  }
  return { library: new WorldLibrary(call), log, merge: (next) => (sha = next) }
}

test('a last-resort reviewer can research but cannot edit, even if it requests improvement', async () => {
  for (const passes of [0, 1, 2]) {
    const models = ['one', 'two', 'three']
    const prompts = []
    let writes = 0
    const { library } = fixture()
    const result = await runTask(
      { models, passes, access: 'auto', text: 'Improve fog' },
      {
        library,
        status: () => {},
        guard: () => {},
        publish: () => {
          writes++
        },
        send: async ({ slot, brief }) => {
          const input = JSON.parse(brief.split('\n').at(-1))
          prompts.push({ slot, ...input })
          if (slot !== passes) throw Error('Planner unavailable')
          return {
            text: JSON.stringify(
              passes === 1 ? { action: 'research', reads: target.reads } : target,
            ),
          }
        },
      },
    )
    assert.equal(result.action, 'answer')
    assert.equal(writes, 0)
    assert.equal(prompts.length, 3)
    assert(prompts.slice(0, -1).every((p) => p.editable.sky))
    assert.deepEqual(prompts.at(-1).editable, {})
    if (passes === 1) assert(result.citations[0].includes('world.js'))
    else assert.match(result.warning, /answer|review/i)
  }
})

test('a focused PR repairs a wrong-file edit and reviews the pinned revision with a large crew', async () => {
  const { library } = fixture({ pulls: [{ head: { repo, ref: 'crew/guidance-existing' } }] })
  const models = Array.from({ length: 9 }, (_, i) => 'crew' + i)
  const calls = []
  const snapshot = selectArea('sky', main)
  const result = await runTask(
    { models, text: 'Improve the game, revise and submit PRs.', passes: 18, access: 'auto' },
    {
      library,
      status() {},
      guard() {},
      publish: async ({ content }) => {
        assert.equal(content, snapshot.source.replace('0xf0bdca', '0x00aabb'))
        return 'https://github.com/red-dra/clelie/pull/80'
      },
      send: async ({ slot, planning, brief, revision }) => {
        const input = JSON.parse(brief.split('\n').at(-1))
        calls.push(slot)
        if (planning) {
          assert(!revision)
          assert.match(input.editable.sky, /scene\.js/)
          assert(!input.editable.guidance)
          return { text: JSON.stringify(target) }
        }
        assert.equal(input.target.path, snapshot.path)
        assert.deepEqual(revision, { base: main, area: 'sky', code: input.code })
        if (calls.length === 2)
          return { text: JSON.stringify({ edits: [{ find: 'export const route', replace: 'wrong file' }] }) }
        if (calls.length === 3) {
          assert.match(input.feedback, /did not match/)
          assert.equal(input.code, snapshot.code)
          return { text: JSON.stringify({ edits: [{ find: '0xf0bdca', replace: '0x00aabb' }] }) }
        }
        assert.equal(input.code, snapshot.code.replace('0xf0bdca', '0x00aabb'))
        return { text: '{"approve":true,"finding":"Checked fog color"}' }
      },
    },
  )
  assert.deepEqual(calls, [1, 1, 1, 0])
  assert.equal(result.action, 'published')
  assert.deepEqual(result.authors, ['crew1'])
  assert.equal(result.reviewer, 'crew0')
  assert.equal(result.artifacts.edits.length, 1)
})

test('a focused PR never publishes a second mismatch or an unresolved review', async () => {
  for (const invalid of [true, false]) {
    const { library } = fixture()
    let edits = 0
    let reviews = 0
    let writes = 0
    await assert.rejects(runTask(
      { models: ['reader', 'writer'], text: 'Improve the sky and open a PR.', passes: 0, access: 'auto' },
      {
        library,
        status() {},
        guard() {},
        publish: async () => { writes++ },
        send: async ({ slot, planning, revision }) => {
          if (planning) return { text: JSON.stringify(target) }
          if (!slot) {
            reviews++
            return { text: '{"approve":false,"finding":"Check bridge visibility."}' }
          }
          edits++
          const find = invalid ? 'missing in this section' : edits === 1 ? '0xf0bdca' : '0xaa00ee'
          if (!invalid) assert(revision.code.includes(find))
          const replace = edits === 1 ? '0xaa00ee' : '0x112233'
          return { text: JSON.stringify({ edits: [{ find, replace }] }) }
        },
      },
    ), invalid ? /no valid edit/i : /unresolved/i)
    assert.equal(edits, 2)
    assert.equal(reviews, invalid ? 0 : 2)
    assert.equal(writes, 0)
  }
})

test('focus text is normalized before edits, review, artifacts and a verified PR receipt', async () => {
  const { library } = fixture()
  const raw = 'Improve\r\nfog\u000b\u001b\u007f\u0085\ud800\rin daylight'
  const expected = 'Improve fog in daylight'
  const goals = []
  let writes = 0
  const result = await runTask(
    { models: ['reviewer', 'editor'], passes: 0, access: 'auto', text: 'Fog' },
    {
      library,
      status: () => {},
      guard: () => {},
      publish: async () => {
        writes++
        return 'https://github.com/red-dra/clelie/pull/56'
      },
      send: async ({ brief }) => {
        if (brief.startsWith('Choose')) return { text: JSON.stringify({ ...target, focus: raw }) }
        goals.push(JSON.parse(brief.split('\n').at(-1)).goal)
        return {
          text: JSON.stringify(
            brief.startsWith('Propose')
              ? { edits: [{ find: '0xf0bdca', replace: '0xaa00ee' }] }
              : { approve: true, finding: 'Verified fog' },
          ),
        }
      },
    },
  )
  assert.equal(result.action, 'published')
  assert.equal(writes, 1)
  assert.equal(result.focus, expected)
  assert.equal(result.artifacts.research.focus, expected)
  const { openspec, verification } = result.artifacts.research
  assert.equal(openspec.context.outcome, expected)
  assert.equal(verification.spec, openspec.hash)
  assert.equal(verification.change, openspec.id)
  assert.equal(verification.review, 'Independent crew review')
  assert.match(verification.file, /^[a-f0-9]{64}$/)
  assert.equal(openspec.files['tasks.md'].match(/- \[x\]/g).length, 3)
  assert.deepEqual(goals, Array(2).fill('Fog\nFocus: ' + expected))
})

test('a focus consisting entirely of controls is refused before any editing or submission', async () => {
  const { library } = fixture()
  const calls = []
  const result = await runTask(
    { models: ['first', 'second'], text: 'Improve fog', access: 'auto', passes: 0 },
    {
      library,
      status: () => {},
      guard: () => {},
      publish: () => assert.fail('Unexpected submission'),
      send: async ({ brief }) => {
        calls.push(brief)
        return { text: JSON.stringify({ ...target, focus: ' \u001b\u000b\u0085' }) }
      },
    },
  )
  assert.equal(result.action, 'answer')
  assert.equal(calls.length, 2)
  assert(calls.every((brief) => brief.startsWith('Choose')))
})

test('island names and actions resolve across gameplay files without leaving pinned main', async () => {
  const { library, log } = fixture()
  for (const [key, find] of [
    ['controls', 'Launch shuttle'],
    ['circuit', 'Port Helix'],
  ]) {
    const hit = await library.read({ key, find })
    assert.equal(hit.path, 'docs/aether/index.html')
    assert(hit.text.includes(find))
    assert(library.notes.at(-1).includes('/blob/' + main + '/' + hit.path + '#L' + hit.line))
  }
  assert((await library.read({ key: 'circuit', find: 'no-such-location-on-any-island' })).missing)
  assert.equal(library.notes.length, 2)
  const terrain = await library.read({ key: 'islands', find: 'id="terrain"' })
  assert(terrain.text.includes('[embedded image]'))
  assert(!terrain.text.includes(';base64,'))
  assert.deepEqual(log, ['', 'git/ref/heads/main'])
})

test('Auto revises the full report with a non-author and hands off only the approved text', async () => {
  for (const approve of [true, false]) {
    const { library } = fixture()
    const reviews = []
    const result = await runTask(
      {
        models: ['reviewer', 'author'],
        passes: 0,
        access: 'auto',
        reports: true,
        text: 'Write a report on controls',
      },
      {
        library,
        status: () => {},
        publish: () => assert.fail('Reports cannot use the game publisher'),
        send: async ({ slot, brief }) => {
          const input = JSON.parse(brief.split('\n').at(-1))
          if (brief.startsWith('Choose')) {
            assert.equal(input.canReport, true)
            return { text: JSON.stringify({ action: 'report', reads: target.reads }) }
          }
          if (brief.startsWith('Write')) {
            assert.equal(slot, 1)
            if (input.feedback) {
              assert.equal(input.feedback, 'Name the key')
              assert.equal(input.previous, '# Walking\n\nMove right.')
            }
            return {
              text: JSON.stringify({
                markdown: '# Walking\r\n\r\n' + (input.feedback ? 'Press D.' : 'Move right.'),
              }),
            }
          }
          assert.equal(slot, 0)
          assert.match(input.code, /World library[\s\S]*world\.js/)
          reviews.push(input.code)
          const accepted = approve && reviews.length === 2
          return {
            text: JSON.stringify({
              approve: accepted,
              finding: accepted ? 'Key verified' : 'Name the key',
            }),
          }
        },
      },
    )
    assert.equal(reviews.length, 2)
    assert.equal(result.artifacts.reviews[1].revision, 2)
    assert.match(reviews[1], /Press D\./)
    if (approve) {
      assert.equal(result.action, 'report')
      assert.equal(result.text, reviews[1])
      assert.equal(result.reviewer, 'reviewer')
      assert.deepEqual(result.authors, ['author'])
    } else {
      assert.equal(result.action, 'answer')
      assert.match(result.warning, /unresolved/)
    }
  }
})

test('read-only runs, older hosts and last-resort reviewers cannot authorize report publication', async () => {
  for (const mode of ['research', 'legacy', 'solo', 'fallback']) {
    const { library } = fixture()
    const result = await runTask(
      {
        models: mode === 'solo' ? ['one'] : ['one', 'two'],
        passes: 0,
        access: mode === 'research' ? 'research' : 'auto',
        reports: mode !== 'legacy',
        text: 'A question',
      },
      {
        library,
        status: () => {},
        send: async ({ slot }) => {
          if (mode === 'fallback' && slot) throw Error('unavailable')
          return { text: JSON.stringify({ action: 'report', reads: [] }) }
        },
      },
    )
    assert.equal(result.action, 'answer')
    assert(!result.artifacts.edits)
    assert(!result.artifacts.reviews)
    assert(result.artifacts.research.calls.every((c) => c.stage === '02-research'))
  }
})

test('chat replies, empty reports and failed passes stop before GitHub access', async () => {
  const warning = '**No PR submitted.** No valid task plan. The crew continued with an answer only.'
  const attempts = [
    'Peer unavailable. Want me to retry?\n\n' + warning,
    'A plain chat answer with no report heading.',
    '## Findings\n\nThis is a subsection.',
    '# @##\n\nNo usable title.',
    '# Findings\n\n   ',
    '# Findings\n\n**World library**\n\n- [Source](https://example.org)',
    '# Findings\n\nDraft\n\n' + warning,
    '# Findings\n\nDraft\n\n**No PR submitted.**\n',
  ]
  let requests = 0
  for (const text of attempts) {
    await assert.rejects(publishReport(text, () => { requests++ }), /warning|title/)
  }
  assert.equal(requests, 0)
})

test('a source list cannot turn a failed draft into a candidate for review', async () => {
  const { library } = fixture()
  let reviews = 0
  const result = await runTask(
    { text: 'Write a report on controls', access: 'auto', reports: true, passes: 0, models: ['a', 'b'] },
    {
      library, status() {}, guard() {},
      send: async ({ brief }) => {
        if (brief.startsWith('Choose'))
          return { text: JSON.stringify({ action: 'report', reads: target.reads }) }
        if (brief.startsWith('Write')) return { text: '{"markdown":"# Title only"}' }
        reviews++
        return { text: '{"approve":true,"finding":"OK"}' }
      },
    },
  )
  assert.equal(result.action, 'answer')
  assert.equal(reviews, 0)
  assert(!result.artifacts.edits)
})

test('report publication resumes an interrupted write, verifies the exact diff and never duplicates a PR', async () => {
  const report = '# Island review\n\nVerified observations.'
  const commit = 'a'.repeat(40)
  const writes = []
  let branch,
    path,
    content,
    pr,
    extra = false
  const call = (route, method, body) => {
    if (!route) return repo
    if (route === 'git/ref/heads/main') return head(main)
    if (route.startsWith('pulls?')) return pr ? [pr] : []
    if (route.startsWith('git/matching-refs/')) return branch ? [branch] : []
    if (route === 'git/refs') {
      writes.push(route)
      branch = { ref: body.ref, object: { sha: body.sha } }
      throw Error('Lost response after branch write')
    }
    if (method === 'PUT') {
      writes.push(route)
      assert.equal(body.sha, undefined)
      content = body.content
      path = route.slice(9)
      branch.object.sha = commit
      throw Error('Lost response after commit')
    }
    if (route === 'compare/' + main + '...' + commit)
      return { ahead_by: 1, files: [{ filename: path, status: 'added' }, ...(extra ? [{}] : [])] }
    if (route === 'contents/' + path + '?ref=' + commit)
      return { path, content, type: 'file', encoding: 'base64' }
    if (route === 'pulls') {
      writes.push(route)
      pr = {
        number: 25,
        state: 'open',
        draft: body.draft,
        head: { repo, ref: body.head, sha: commit },
        base: { repo, ref: body.base, sha: main },
      }
      throw Error('Lost response after PR')
    }
    throw Error('Unexpected route ' + route)
  }
  const retry = () => assert.rejects(publishReport(report, call), /could not be verified/)
  await assert.rejects(
    publishReport(report, call, () => {
      throw Error('Paused')
    }),
  )
  assert.equal(writes.length, 0)
  await retry()
  await retry()
  assert.match(path, /^docs\/research\/[a-f0-9]{20}\.md$/)
  assert.equal(Buffer.from(content, 'base64').toString(), report + '\n')
  extra = true
  await retry()
  extra = false
  const original = content
  content = Buffer.from('other').toString('base64')
  await retry()
  content = original
  assert.equal(writes.length, 2)
  let grants = 0
  assert.deepEqual(await publishReport(report, call, () => grants++), { pull: 25, commit })
  assert.equal(grants, 1)
  assert.deepEqual(await publishReport(report, call), { pull: 25, commit })
  pr.draft = true
  await retry()
  assert.deepEqual(writes, ['git/refs', 'contents/' + path, 'pulls'])
})

test('missing merged objects are fetched without changing the checked-out file or branch', async (t) => {
  const dir = mkdtempSync(join(tmpdir(), 'clelie-merge-'))
  const cwd = process.cwd()
  const previous = process.env.GIT_ALLOW_PROTOCOL
  t.after(() => {
    process.chdir(cwd)
    if (previous === undefined) delete process.env.GIT_ALLOW_PROTOCOL
    else process.env.GIT_ALLOW_PROTOCOL = previous
    rmSync(dir, { recursive: true, force: true })
  })
  // Force this test to read only a local upstream. No account or network.
  process.env.GIT_ALLOW_PROTOCOL = 'file'
  process.chdir(dir)
  const git = (...args) => execFileSync('git', args, { encoding: 'utf8' }).trim()
  git('init', '-q', '-b', 'work')
  git(
    'config',
    'url.' + pathToFileURL(cwd).href + '.insteadOf',
    'https://github.com/' + repository + '.git',
  )
  writeFileSync('README.md', 'Uncommitted local changes')
  assert.throws(() => git('rev-parse', '--verify', '--quiet', main + '^{commit}'))
  const result = await fixture().library.read({ key: 'guide' })
  assert(!result.text.includes('Uncommitted local changes'))
  assert.equal(git('cat-file', '-t', main), 'commit')
  assert.equal(git('symbolic-ref', '--short', 'HEAD'), 'work')
  assert.equal(readFileSync('README.md', 'utf8'), 'Uncommitted local changes')
})

test('each pass reads a consistent main, then sees the next merge without a checkout', async () => {
  const ctx = fixture({ sha: prior })
  const first = await ctx.library.read({ key: 'guide' })
  assert(first.text.length <= 1500)
  ctx.merge(main)
  await ctx.library.read({ key: 'circuit' })
  assert(ctx.library.notes.every((note) => note.includes('/blob/' + prior + '/')))
  const next = new WorldLibrary(ctx.library.call)
  await next.read({ key: 'circuit', find: 'activate(site)' })
  assert(next.notes[0].includes('/blob/' + main + '/'))
  assert.equal(ctx.log.filter((s) => s.includes('git/ref')).length, 2)
  for (const key of ['constructor', '__proto__', '../.env', 'https://example.com']) {
    await assert.rejects(next.read({ key }), /Invalid library/)
  }
  assert.equal(ctx.log.length, 4)
})

test('questions, solo work, research, duplicates and malformed plans never issue writes', async () => {
  for (const mode of ['question', 'solo', 'research', 'duplicate', 'invalid', 'reject']) {
    const { library } = fixture({
      pulls: mode === 'duplicate' ? [{ head: { repo, ref: 'crew/sky-existing' } }] : [],
    })
    let edits = 0
    let writes = 0
    const result = await runTask(
      {
        models: mode === 'solo' ? ['one'] : ['one', 'two'],
        access: mode === 'research' ? 'research' : 'auto',
        text: 'What does the sky look like?',
        passes: 0,
      },
      {
        library,
        status: () => {},
        guard: () => {},
        publish: async () => {
          writes++
        },
        send: async ({ brief }) => {
          if (brief.startsWith('Choose'))
            return {
              text: JSON.stringify(
                mode === 'question'
                  ? { action: 'answer' }
                  : mode === 'invalid'
                    ? { ...target, reads: [{ key: '../ignored' }] }
                    : target,
              ),
            }
          if (brief.startsWith('Propose')) {
            edits++
            return {
              text: JSON.stringify({
                edits: [
                  {
                    find: edits === 1 ? '0xf0bdca' : '0xffaabb',
                    replace: edits === 1 ? '0xffaabb' : '0x112233',
                  },
                ],
              }),
            }
          }
          return { text: JSON.stringify({ approve: false, finding: 'Still fails review' }) }
        },
      },
    )
    assert.equal(result.action, 'answer', mode)
    assert.equal(writes, 0, mode)
    assert.equal(edits, mode === 'reject' ? 2 : 0, mode)
    if (mode === 'reject') assert.match(result.warning, /unresolved/)
  }
})

test('new island prompt section preserves state and missing jump control blocks the old proposal', () => {
  const prompts = selectArea('guidance')
  const words = [{ find: 'energy →', replace: 'energy flows to' }]
  assert.match(validate(review(prompts, [words]), revise(prompts.code, words)), /Island prompts/)
  const movement = selectArea('movement')
  // Running speed and the walk animation both read input.fast.
  const jump = [{ find: 'input.fast ?', replace: 'input.jump ?' }]
  assert.throws(() => validate(review(movement, [jump]), revise(movement.code, jump)), /jump input/)
})
