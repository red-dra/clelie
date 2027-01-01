import { createServer } from 'node:http'
import { randomUUID } from 'node:crypto'
import { readFileSync } from 'node:fs'
import { execFile, spawn } from 'node:child_process'
import { createInterface } from 'node:readline'
import { pathToFileURL } from 'node:url'
import { liveGame } from '../../docs/aether/release.js'
import { areas } from '../../docs/aether/proposal.js'
import { mainRevision, selectArea, review, submit, repository } from './review.mjs'
import { specify } from './specification.mjs'
import { inspect, confirmManual } from './evidence.mjs'
import { Automation, gameClient } from './automation.mjs'
import { WorldLibrary } from './library.mjs'

const checkout = {
  local: mainRevision,
  latest: () => new WorldLibrary().main(repository),
  select: selectArea,
}

export async function launch(publish = submit, localHost = null, available, source = checkout) {
  const auto = localHost ? new Automation(gameClient(localHost), publish, available) : null
  let submitting = false
  const root = '/' + randomUUID() + '/'
  let snapshot, proposal, edits, origin, local, base, plan
  const consumeReview = () => {
    // Spending an id must not disconnect the paired editor. A new draft
    // can still use its source if the remote write cannot be confirmed.
    proposal = edits = null
  }
  const preview = () => ({ id: proposal.id, diff: proposal.diff, file: snapshot.path, checks: proposal.test, revision: proposal.revision })
  const server = createServer(async (req, res) => {
    const reply = (status, body, mime = 'application/json') => {
      res.writeHead(status, {
        'content-type': mime + '; charset=utf-8',
        'cache-control': 'no-store',
        'referrer-policy': 'no-referrer',
        'x-content-type-options': 'nosniff',
        'content-security-policy':
          "default-src 'none'; script-src 'self'; style-src 'unsafe-inline'; connect-src 'self'; base-uri 'none'; frame-ancestors 'none'; form-action 'none'",
      })
      res.end(mime === 'application/json' ? JSON.stringify(body) : body)
    }
    const fail = () => reply(404, { error: 'Not found.' })
    if ('http://' + req.headers.host !== origin || !req.url.startsWith(root)) return fail()
    const path = req.url.slice(root.length)
    if (req.method === 'GET') {
      if (!path)
        return reply(200, readFileSync(new URL('./index.html', import.meta.url)), 'text/html')
      if (path === 'client.js')
        return reply(200, readFileSync(new URL('./client.js', import.meta.url)), 'text/javascript')
      if (path === 'setup')
        return reply(200, {
          areas: Object.entries(areas).map(([area, [label]]) => [area, label]),
          localHost,
          liveGame,
          automation: !!auto,
          failover: true,
        })
      return fail()
    }
    if (
      req.method !== 'POST' ||
      req.headers.origin !== origin ||
      req.headers['content-type'] !== 'application/json'
    )
      return fail()
    try {
      const chunks = []
      let length = 0
      for await (const chunk of req) {
        if ((length += chunk.length) > 128 * 1024)
          return reply(413, { error: 'Proposal too large.' })
        chunks.push(chunk)
      }
      const data = JSON.parse(Buffer.concat(chunks))
      if (auto && path === 'options') return reply(200, await auto.options())
      if (auto && path === 'progress') return reply(200, auto.state)
      if (auto && path === 'skip') return reply(200, auto.skip(data.call))
      if (auto && path === 'stop') return reply(200, auto.stop())
      if (auto && path === 'start' && !submitting) return reply(200, auto.start(data))
      if (submitting) return reply(409, { error: 'Wait for the current submission to finish.' })
      if (path === 'select') {
        if (proposal && snapshot.area !== data.area)
          throw Error('Submit or discard the current review before switching areas.')
        if (!proposal) {
          // A remote rebase fetches an object without moving origin/main.
          // Keep that revision until the local tracking ref actually moves.
          const current = source.local()
          if (current !== local) base = local = current
          const selected = source.select(data.area, base)
          plan = specify(selected)
          snapshot = selected
        }
        return reply(200, { area: snapshot.area, code: snapshot.code, openSpec: plan.context })
      }
      if (path === 'review' && snapshot) {
        if (proposal) throw Error('A different proposal is under review. Check the review tab.')
        proposal = inspect(review(snapshot, data.changes), plan)
        edits = data.changes
        return reply(200, preview())
      }
      if (path === 'pending')
        return reply(200, proposal ? { ...preview(), area: snapshot.area } : null)
      if (path === 'discard' && proposal && proposal.id === data.id) {
        consumeReview()
        return reply(200, {})
      }
      if (path === 'submit' && proposal && proposal.id === data.id) {
        if (auto?.state.running)
          return reply(409, { error: 'Wait for the current crew run to finish.', retryable: true })
        const accepted = proposal
        submitting = true
        try {
          // Consume the id immediately before the first remote write. An
          // ambiguous response after that boundary must never enable replay.
          const url = await publish(confirmManual(accepted), undefined, consumeReview)
          consumeReview()
          return reply(200, { url })
        } catch (error) {
          if (proposal && error.stale) {
            try {
              const latest = source.select(snapshot.area, await source.latest())
              // Remember the fetched base even if these edits conflict. Keep
              // the pending snapshot intact until reapplication succeeds.
              local = source.local()
              base = latest.base
              const nextPlan = specify(latest)
              const updated = inspect(review(latest, edits), nextPlan)
              plan = nextPlan
              snapshot = latest
              proposal = updated
              return reply(409, {
                error: 'Main changed. Inspect the refreshed diff before submitting.',
                retryable: true,
                updated: preview(),
              })
            } catch {
              return reply(409, {
                error:
                  'Could not reapply edits to new main. Original diff saved. Check GitHub and the changed source.',
                retryable: true,
              })
            }
          }
          return reply(400, { error: error.message, retryable: proposal === accepted })
        } finally {
          submitting = false
        }
      }
      return fail()
    } catch (error) {
      reply(400, { error: error.message })
    }
  })
  await new Promise((resolve) => server.listen(0, '127.0.0.1', resolve))
  origin = 'http://127.0.0.1:' + server.address().port
  return { server, url: origin + root }
}

// Start only the trusted checkout build on an explicit maintainer launch.
// Keep its private URL out of command arguments, browser history on the review
// origin, game messages, and logs. Opening the host does not start a worker.
async function localGame() {
  const child = spawn('./target/debug/clelie', ['world', 'explore'], {
    stdio: ['ignore', 'pipe', 'inherit'],
  })
  process.once('exit', () => child.kill())
  for (const signal of ['SIGINT', 'SIGTERM', 'SIGHUP']) process.once(signal, () => process.exit())
  child.once('exit', () => process.exit())
  const lines = createInterface({ input: child.stdout })
  for await (const line of lines) {
    const host = line.match(/http:\/\/127\.0\.0\.1:\d+\/[0-9a-f-]{36}\//)
    if (host) return host[0]
  }
  throw Error('Start the local game with Crew Studio.command.')
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  const { url } = await launch(submit, process.argv.includes('--local') ? await localGame() : null)
  console.log('Private Crew Studio. Stop with Ctrl+C.\n' + url)
  if (process.platform === 'darwin') execFile('open', [url])
}
