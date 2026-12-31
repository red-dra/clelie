// One request per child. The owner supplies the private, empty destination.
// Export only committed source blobs, never checkout files, Git config, links,
// host credentials, untracked work, build output or private world records.
import { execFileSync } from 'node:child_process'
import { mkdirSync, writeFileSync } from 'node:fs'
import { dirname, join } from 'node:path'
import { citation, readWeb } from './web.mjs'
import { areas, section, sectionLimit } from '../../docs/aether/proposal.js'

function snapshot(dir, revision) {
  let ref = 'HEAD'
  let target
  if (revision !== undefined) {
    const { base, area, code } = revision
    if (typeof base !== 'string' || !/^[0-9a-f]{40}$/.test(base) ||
        typeof area !== 'string' || !Object.hasOwn(areas, area) ||
        typeof code !== 'string' || !code.length || code.length > sectionLimit)
      throw Error('Invalid candidate.')
    ref = base
    // Derive the file from the same trusted table as the publisher. Never
    // accept a model-supplied filesystem path or evaluate candidate code.
    target = 'docs/aether/' + areas[area][1]
  }
  const git = (args, input) => execFileSync('git', args, {
    input, timeout: 8000, maxBuffer: 32 * 1024 * 1024, stdio: ['pipe', 'pipe', 'ignore'],
  })
  const files = []
  for (const row of git(['ls-tree', '-rz', ref]).toString().split('\0')) {
    const match = /^(?:100644|100755) blob ([0-9a-f]{40,64})\t(.+)$/.exec(row)
    if (!match) continue
    const [, hash, name] = match
    if (!/^(?:README\.md|LICENSE|Cargo\.(?:toml|lock)|(?:docs|crates|distribution|tests)\/[\w./ -]+\.(?:rs|toml|js|mjs|cjs|json|css|md|html|py|sh|c|txt))$/.test(name)) continue
    if (name.split('/').some((s) => !s || s.startsWith('.')) || /(?:secret|credential|password|\.env)/i.test(name)) continue
    files.push({hash, name})
  }
  const data = git(['cat-file', '--batch'], files.map(({hash}) => hash + '\n').join(''))
  let offset = 0
  for (const {hash, name} of files) {
    const line = data.indexOf(10, offset)
    const [oid, type, size] = data.toString('ascii', offset, line).split(' ')
    if (oid !== hash || type !== 'blob' || !/^\d+$/.test(size)) throw Error('Invalid blob.')
    let bytes = data.subarray(line + 1, line + 1 + Number(size))
    offset = line + 2 + Number(size)
    if (bytes.length > 1024 * 1024 && name !== 'docs/aether/index.html') continue
    if (name === target) {
      const source = bytes.toString()
      const original = section(source, revision.area)
      if (source.indexOf(original) !== source.lastIndexOf(original)) throw Error('Ambiguous section.')
      const candidate = source.replace(original, () => revision.code)
      if (section(candidate, revision.area) !== revision.code) throw Error('Section mismatch.')
      bytes = Buffer.from(candidate)
      target = undefined
    }
    const file = join(dir, name)
    mkdirSync(dirname(file), { recursive: true, mode: 0o700 })
    writeFileSync(file, name === 'docs/aether/index.html'
      ? bytes.toString().replace(/data:image\/[\w.+-]+;base64,[a-z0-9+/=]+/gi, '[image omitted]')
      : bytes, { mode: 0o600, flag: 'wx' })
  }
  if (target) throw Error('Missing candidate file.')
}

try {
  if (process.argv[2] === 'snapshot') {
    let revision
    if (process.argv[4] === 'revision') {
      let input = ''
      for await (const chunk of process.stdin.setEncoding('utf8')) input += chunk
      revision = JSON.parse(input)
    }
    snapshot(process.argv[3], revision)
  } else {
    let data = ''
    for await (const chunk of process.stdin) data += chunk
    const results = await readWeb(JSON.parse(data))
    console.log(JSON.stringify({ results, citations: results.map(citation) }))
  }
} catch {
  process.exitCode = 1
}
