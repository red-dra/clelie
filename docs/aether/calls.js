// Wait for the original model response to acknowledge cancellation. Closing
// a socket alone cannot guarantee that the host has released its turn.
export async function hostCall(command, signal, send) {
  if (!signal || !['character', 'talk', 'design'].includes(command.op)) return send(command)
  signal.throwIfAborted()
  const call = command.call || crypto.randomUUID()
  const connection = new AbortController()
  let timer
  const unconfirmed = () =>
    Object.assign(Error('Could not confirm cancellation. Check the host.'), {
      fatal: true,
      cancellationLost: true,
    })
  const abort = () => {
    const lost = () => connection.abort(unconfirmed())
    timer = setTimeout(lost, 12000)
    send({ op: 'cancel_call', call }, AbortSignal.timeout(8000)).catch(lost)
  }
  signal.addEventListener('abort', abort, { once: true })
  try {
    const result = await send({ ...command, call }, connection.signal)
    if (result.skipped)
      throw signal.reason || new DOMException('Skipped by the maintainer.', 'AbortError')
    return result
  } catch (error) {
    if (connection.signal.aborted) throw connection.signal.reason
    if (signal.aborted && error !== signal.reason) throw unconfirmed()
    throw error
  } finally {
    clearTimeout(timer)
    signal.removeEventListener('abort', abort)
  }
}

// The SDK may ignore its signal. Release the UI promptly and consume any late
// fulfillment or rejection without applying it to the current crew.
export async function interruptible(signal, start) {
  if (!signal) return start()
  signal.throwIfAborted()
  let abort
  const interrupted = new Promise((_, reject) => {
    abort = () => reject(signal.reason)
    signal.addEventListener('abort', abort, { once: true })
  })
  try {
    return await Promise.race([start(), interrupted])
  } finally {
    signal.removeEventListener('abort', abort)
  }
}
