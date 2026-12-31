// One request per child. The owner supplies the private, empty destination.
// Export only committed source blobs, never checkout files, Git config, links,
// host credentials, untracked work, build output or private world records.
import { execFileSync } from 'node:child_process'
import { mkdirSync, writeFileSync } from 'node:fs'
import { dirname, join } from 'node:path'
import { citation, readWeb } from './web.mjs'

function snapshot(dir) {
  const git = (args, input) => execFileSync('git', args, {
    input, timeout: 8000, maxBuffer: 32 * 1024 * 1024, stdio: ['pipe', 'pipe', 'ignore'],
  })
  const files = []
  for (const row of git(['ls-tree', '-rz', 'HEAD']).toString().split('\0')) {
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
    const bytes = data.subarray(line + 1, line + 1 + Number(size))
    offset = line + 2 + Number(size)
    if (bytes.length > 1024 * 1024 && name !== 'docs/aether/index.html') continue
    const file = join(dir, name)
    mkdirSync(dirname(file), { recursive: true, mode: 0o700 })
    writeFileSync(file, name === 'docs/aether/index.html'
      ? bytes.toString().replace(/data:image\/[\w.+-]+;base64,[a-z0-9+/=]+/gi, '[image omitted]')
      : bytes, { mode: 0o600, flag: 'wx' })
  }
}

try {
  if (process.argv[2] === 'snapshot') {
    snapshot(process.argv[3])
  } else {
    let data = ''
    for await (const chunk of process.stdin) data += chunk
    const results = await readWeb(JSON.parse(data))
    console.log(JSON.stringify({ results, citations: results.map(citation) }))
  }
} catch {
  process.exitCode = 1
}
