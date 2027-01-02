// Private one-pass protocol over inherited pipes. No web listener or credentials
// in the game. The host checks the reservation before every call and write.
import { createInterface } from 'node:readline'
import { runTask } from './library.mjs'
import { publishReport } from './review.mjs'

const lines = createInterface({ input: process.stdin })[Symbol.asyncIterator]()
const emit = (data) => process.stdout.write(JSON.stringify(data) + '\n')
async function receive() {
  const { value, done } = await lines.next()
  if (done) throw Error('Task host disconnected.')
  return JSON.parse(value)
}
async function request(data) {
  emit(data)
  const reply = await receive()
  if (reply.unavailable) throw Error(reply.reason || 'Model unavailable.')
  if (reply.ok !== true) throw Object.assign(Error('Task stopped.'), { fatal: true })
  return reply
}

try {
  const job = await receive()
  const guard = () => request({ op: 'guard' })
  const result = Object.hasOwn(job, 'report')
    ? await publishReport(job.report, undefined, guard)
    : await runTask(job, {
        send: ({ slot, brief, planning, revision }) =>
          request({ op: 'model', slot, brief, planning, revision }),
        guard,
        status: (message, _person, _action, edits) => emit({ op: 'stage', message, edits }),
      })
  emit({ op: 'result', ...result })
} catch (error) {
  const message =
    error.code || error.stderr || error instanceof SyntaxError
      ? 'Could not read or validate the library. Check GitHub, Node and the game checker.'
      : error.message
  emit({ op: 'failed', message })
} finally {
  process.stdin.destroy()
}
