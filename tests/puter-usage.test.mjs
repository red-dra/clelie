import test from 'node:test'
import assert from 'node:assert/strict'
import { measure, monthlyUsage } from '../docs/aether/puter-usage.js'
test('provider usage, including cache reads, writes and already-counted reasoning', () => {
  const normalize = (details) =>
    measure({ usageDetails: details, usage: { input_tokens: 700, output_tokens: 300 } })
  assert.deepEqual(
    normalize({
      inputTokens: 35,
      cacheReadTokens: 20,
      cacheWrite5mTokens: 5,
      cacheWrite30mTokens: 5,
      outputTokens: 12,
      reasoningTokens: 8,
    }),
    { input: 65, output: 12, cached: 20, estimated: false, missing: false },
  )
  for (const usage of [
    { input_tokens: 60, output_tokens: 12, input_tokens_details: { cached_tokens: 20 } },
    { prompt_tokens: 60, completion_tokens: 12, cached_tokens: 20 },
    {
      input_tokens: 35,
      cache_read_input_tokens: 20,
      cache_creation_input_tokens: 5,
      output_tokens: 12,
    },
  ])
    assert.deepEqual(measure({ usage }), {
      input: 60,
      output: 12,
      cached: 20,
      estimated: false,
      missing: false,
    })
})
test('missing provider counts are labelled or absent on failures', () => {
  const usage = measure(
    { message: { content: 'abcdefgh' } },
    [{ role: 'user', content: 'hello' }],
    false,
  )
  assert(usage.estimated && usage.input > 0 && usage.output === 2)
  assert.equal(measure(undefined, [], true).missing, true)
  assert.equal(monthlyUsage({ monthUsageAllowance: 0, remaining: 0 }), null)
  assert.deepEqual(monthlyUsage({ monthUsageAllowance: 100, remaining: -10 }), {
    used: 110,
    limit: 100,
  })
})
