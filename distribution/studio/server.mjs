import { createServer } from 'node:http'
import { randomUUID } from 'node:crypto'
import { readFileSync } from 'node:fs'
import { execFile, spawn } from 'node:child_process'
import { createInterface } from 'node:readline'
import { pathToFileURL } from 'node:url'
import { liveGame } from '../../docs/aether/release.js'
import { areas } from '../../docs/aether/proposal.js'
import { selectArea, review, submit } from './review.mjs'
import { Automation, gameClient } from './automation.mjs'

export async function launch(publish = submit, localHost = null, available) {
  const auto = localHost ? new Automation(gameClient(localHost), publish, available) : null
  let submitting = false
  const root = '/' + randomUUID() + '/'
  let snapshot, proposal, origin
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
      if (path === 'select') {
        proposal = null
        snapshot = selectArea(data.area)
        return reply(200, { area: snapshot.area, code: snapshot.code })
      }
      if (path === 'review' && snapshot) {
        proposal = null
        proposal = review(snapshot, data.changes)
        return reply(200, { id: proposal.id, diff: proposal.diff, file: snapshot.path })
      }
      if (path === 'submit' && proposal && proposal.id === data.id) {
        if (auto?.state.running || submitting)
          throw Error('Wait for the current submission or crew run to finish.')
        const accepted = proposal
        proposal = snapshot = null
        submitting = true
        try {
          return reply(200, { url: await publish(accepted) })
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
