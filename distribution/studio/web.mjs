// Both the planner and the model tools use one fixed, read-only HTTPS service.
// The local host never connects to a URL selected by a model or a web page.
import { isIP } from 'node:net'

const endpoint = 'https://mcp.exa.ai/mcp?tools=web_search_exa,crawling_exa'
const bad = /[\p{Cc}\p{Cs}\u202a-\u202e\u2066-\u2069]|(?:gh[pousr]_|github_pat_|sk-|AKIA)[\w-]{12,}|\bbearer\s+\S+|\b(?:password|authorization|api[_-]?key|access[_-]?token)\s*[:=]|-----BEGIN .*KEY-----|\/Users\/|\/home\/|\b[\w.+-]+@[\w.-]+\.[a-z]+\b/iu
const privateQuery = /https?:|localhost|\b(?:\d{1,3}\.){3}\d{1,3}\b|\b[0-9a-f]{8}-(?:[0-9a-f]{4}-){3}[0-9a-f]{12}\b/i
const sensitiveParam = /^(?:key|sig|auth|code|token|signature|x-amz-.+|x-goog-.+|access_token|api[-_]?key|session(?:id)?|password|credential)$/i

export function publicURL(raw) {
  if (typeof raw !== 'string' || raw.length > 600 || bad.test(raw)) return
  const u = URL.parse(raw)
  if (!u || u.protocol !== 'https:' || u.port || u.username || u.password) return
  const host = u.hostname.replace(/\.$/, '')
  if (!host.includes('.') || isIP(host) || host.includes(':') ||
      /(?:^|\.)(localhost|local|home|lan|internal|test|invalid|onion|arpa)$/.test(host)) return
  if ([...u.searchParams.keys()].some((name) => sensitiveParam.test(name))) return
  try {
    if (bad.test(decodeURIComponent(u.pathname + u.search))) return
  } catch { return }
  u.hash = ''
  const href = u.href.replaceAll('(', '%28').replaceAll(')', '%29')
  if (href.length <= 600) return href
}

export function webRead(read) {
  if (!read || typeof read !== 'object' || Object.keys(read).length !== 1) return false
  if (Object.hasOwn(read, 'url')) return !!publicURL(read.url)
  const q = read.query
  return typeof q === 'string' && q.trim().length > 1 && q.length <= 240 &&
    !bad.test(q) && !privateQuery.test(q)
}

const clean = (value, limit) => Array.from(value.replace(/[\p{Cc}\p{Cs}\u202a-\u202e\u2066-\u2069]/gu, ' ')
  .replace(/\s+/g, ' ').trim()).slice(0, limit).join('')

function parse(text, requested) {
  const results = []
  for (const entry of text.split(/(?=^Title: )/m)) {
    const url = publicURL(entry.match(/^URL: (\S+)/m)?.[1])
    if (!url || results.some((item) => item.url === url)) continue
    const title = clean(entry.match(/^(?:Title:|#) (.+)$/m)?.[1] || new URL(url).hostname, 100)
    const body = entry.replace(/^(?:Title|URL|Published|Author|Highlights|Text|Content):[^\n]*$/gm,
      (line) => /^(Highlights|Text|Content):/.test(line) ? line.slice(line.indexOf(':') + 1) : '')
    const excerpt = clean(body, requested ? 3800 : 1100)
    if (excerpt) results.push({ title, url, excerpt })
    if (results.length === (requested ? 1 : 3)) break
  }
  if (!results.length) throw Error('No usable web results.')
  return results
}

export function citation({title, url}) {
  const label = title.replace(/[^\p{L}\p{N} .,:–-]/gu, '').trim().slice(0, 90)
  return '[' + (label || new URL(url).hostname) + '](' + url + ')'
}

export async function readWeb(read, request = fetch) {
  if (!webRead(read)) throw Error('Use a short public topic or a public HTTPS page. Omit private data.')
  const url = publicURL(read.url)
  const params = url
    ? { name: 'crawling_exa', arguments: { urls: [url], maxCharacters: 5000 } }
    : { name: 'web_search_exa', arguments: { query: read.query.trim(), numResults: 3,
        objective: 'Find reliable, relevant primary sources for the topic and return evidence with URLs.' } }
  const response = await request(endpoint, {
    method: 'POST', redirect: 'error', signal: AbortSignal.timeout(18000),
    headers: { 'Content-Type': 'application/json', Accept: 'application/json, text/event-stream' },
    body: JSON.stringify({ jsonrpc: '2.0', id: 1, method: 'tools/call', params }),
  })
  if (!response.ok) throw Error('Web service unavailable (' + response.status + ').')
  const chunks = []
  let size = 0
  for await (const part of response.body) {
    if ((size += part.length) > 256000) throw Error('Web response too large.')
    chunks.push(part)
  }
  const body = Buffer.concat(chunks).toString()
  const line = body.split('\n').find((s) => s.startsWith('data:') && s.includes('"result"'))
  const reply = JSON.parse(line ? line.slice(5) : body)
  if (reply.result?.isError || !Array.isArray(reply.result?.content)) throw Error('Web search failed.')
  const text = reply.result.content.filter((c) => c.type === 'text').map((c) => c.text).join('\n')
  return parse(text, url)
}
