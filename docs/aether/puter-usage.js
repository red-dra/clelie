// The SDK's normalized usageDetails excludes cached reads and writes from
// inputTokens. Legacy OpenAI totals already include cached tokens.
const valid = (n) => Number.isSafeInteger(n) && n >= 0
const firstCount = (...values) => values.find(valid)
const estimate = (text) => (text ? Math.ceil(Array.from(text).length / 4) : 0)

export function measure(response, messages, failed) {
  const { usageDetails: details, usage: raw = {} } = response || {}
  const normalized = valid(details?.inputTokens) && valid(details?.outputTokens)
  const legacy = raw || {}
  const cached = normalized
    ? firstCount(details.cacheReadTokens, legacy.cached_tokens, legacy.cache_read_input_tokens)
    : firstCount(
        legacy.cached_tokens,
        legacy.cache_read_input_tokens,
        legacy.prompt_tokens_details?.cached_tokens,
        legacy.input_tokens_details?.cached_tokens,
      )
  const writes = normalized
    ? Object.entries(details).reduce(
        (acc, [key, n]) => acc + (/^cacheWrite\d+[mh]Tokens$/.test(key) && valid(n) ? n : 0),
        0,
      )
    : 0
  let input = normalized
    ? details.inputTokens + (cached || 0) + writes
    : firstCount(legacy.input_tokens, legacy.prompt_tokens)
  if (
    !normalized &&
    valid(legacy.input_tokens) &&
    (valid(legacy.cache_read_input_tokens) || valid(legacy.cache_creation_input_tokens))
  )
    input +=
      (firstCount(legacy.cache_read_input_tokens) || 0) + (firstCount(legacy.cache_creation_input_tokens) || 0)
  let output = normalized
    ? details.outputTokens
    : firstCount(legacy.output_tokens, legacy.completion_tokens)
  const partial = !valid(input) || !valid(output)
  if (!failed && partial) {
    if (!valid(input)) input = estimate(JSON.stringify(messages))
    if (!valid(output)) {
      const content = response?.message?.content
      output = estimate(typeof content === 'string' ? content : JSON.stringify(content))
    }
  }
  return {
    input,
    output,
    cached,
    estimated: partial && !failed,
    missing: !valid(input) || !valid(output),
  }
}

export function monthlyUsage(info) {
  const limit = info?.monthUsageAllowance
  const remaining = info?.remaining
  if (!Number.isFinite(limit) || limit <= 0 || !Number.isFinite(remaining)) return null
  return { used: Math.max(0, limit - remaining), limit }
}

function meter() {
  return {
    turns: 0,
    calls: 0,
    missing: 0,
    tokens: { input_tokens: 0, output_tokens: 0, cached_input_tokens: 0 },
  }
}
function period() {
  return { total: meter(), agents: Object.create(null), waiting: [], failed: 0, blocked: 0 }
}
const seconds = (since) => Math.floor((performance.now() - since) / 1000)

export class BrowserUsage {
  constructor(panel) {
    this.panel = panel
    this.start = this.since = performance.now()
    this.session = period()
    this.request = period()
    this.models = []
    this.contexts = new Map()
    this.panel.idle()
  }

  connect(auth) {
    this.auth = auth
    this.panel.enablePuter(() => this.refreshAllowance())
    this.render()
    this.refreshAllowance()
  }

  async refreshAllowance() {
    if (this.loading || !this.auth?.isSignedIn()) return
    this.loading = true
    try {
      const result = await this.auth.getMonthlyUsage?.()
      this.allowance = monthlyUsage(result?.allowanceInfo)
    } catch {
      this.allowance = null
    } finally {
      this.loading = false
      this.render()
    }
  }

  render() {
    const { session, request, models, running, contexts, allowance } = this
    if (!this.auth) return
    this.panel.render({
      models,
      usage: {
        session,
        request,
        running,
        contexts,
        allowance,
        phase: models.length ? 'Idle' : 'Puter connected · Choose models',
        elapsed: seconds(this.start),
        duration: running ? seconds(this.since) : this.duration || 0,
      },
    })
  }

  async run(action) {
    this.since = performance.now()
    this.request = period()
    this.running = 1
    this.render()
    const timer = setInterval(() => this.render(), 1000)
    try {
      return await action()
    } finally {
      clearInterval(timer)
      this.request.waiting = []
      this.duration = seconds(this.since)
      this.running = 0
      this.render()
      this.refreshAllowance()
    }
  }

  record(id, response, messages, failed) {
    const { input, output, cached, estimated, missing } = measure(response, messages, failed)
    for (const p of [this.session, this.request]) {
      if (failed) p.failed++
      const model = (p.agents[id] ??= meter())
      if (!missing) {
        model.context = input + output
        model.contextEstimated = estimated
      }
      for (const m of [model, p.total]) {
        m.turns++
        if (missing) {
          m.missing++
          continue
        }
        if (estimated) m.estimated = true
        m.tokens.input_tokens += input
        m.tokens.output_tokens += output
        if (valid(cached)) m.tokens.cached_input_tokens += cached
        else m.unknownCache = true
      }
    }
  }
}
