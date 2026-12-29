// Node 22.12+. Use exactly the in-game exporter with the default starter world.
import { readFile, writeFile, mkdir, copyFile } from 'node:fs/promises'
import { execFileSync } from 'node:child_process'
import { fileURLToPath } from 'node:url'
import { playableCopy } from '../docs/aether/copy.js'

process.chdir(fileURLToPath(new URL('../', import.meta.url)))
const path = 'target/launch'
const site = path + '/public'
const asset = (file) => readFile('docs/aether/' + (file || 'index.html'), 'utf8')
const game = await playableCopy(asset)
if (
  !game.includes('window.aetherCopy={}') ||
  !game.includes('three.js authors') ||
  /\/Users\/|127\.0\.0\.1|https?:\/\/localhost/.test(game)
)
  throw Error('Unexpected demo content')
await mkdir(site, { recursive: true })
await mkdir(path + '/release', { recursive: true })
await writeFile(site + '/play.html', game)
await writeFile(site + '/live.html', await playableCopy(asset, undefined, true))
await copyFile(site + '/play.html', path + '/release/Aether-Isles.html')
const work = path + '/embed'
await mkdir(work, { recursive: true })
await copyFile(site + '/play.html', work + '/index.html')
const archive = execFileSync('zip', ['-Xq', '-', 'index.html'], {
  cwd: work,
  maxBuffer: 20 * 1024 * 1024,
})
await writeFile(path + '/Aether-Isles.zip', archive)
console.log('Built standalone HTML and single-entry web archive')

const mac = process.argv.includes('--mac')
const repo = 'https://github.com/Ismail-Mokoena/clelie-play'
const home = 'https://ismail-mokoena.github.io/clelie-play/'
const tag = 'v0.1.0-alpha.4'
const template = (name) => readFile('distribution/site/' + name, 'utf8')
const liveReadme = `## Live crew on Apple silicon Mac

[Get the Mac preview](${repo}/releases/tag/${tag}) and extract the folder. Open **Start Clelie.command → Models / Sign in**. Load your ChatGPT models through the installed Codex CLI, sign in, or select a local model. Choose **Meet**. Each model can choose its own character. Ask the whole crew or message one character directly.

Group chat calls every joined model and can consume paid quota. Expand the names under an answer to read individual contributions. Check **Activity** for token counts, context usage and each model’s share. **Tasks** lets you schedule recurring work while the host is open.

The Mac build is experimental and lacks Apple notarization. macOS may block it. The offline edition uses a simulated crew.`
const render = (text) =>
  text.replaceAll('{{home}}', home).replaceAll('{{repo}}', repo).replaceAll('{{tag}}', tag)
    .replaceAll('{{size}}', (Buffer.byteLength(game) / 1048576).toFixed(1))
    .replaceAll('{{liveLink}}', mac ? '<a href="#mac">Live crew on Mac ↓</a>' : '')
    .replaceAll('{{liveReadme}}', mac ? liveReadme : '')
const html = (await template('index.html')).replace(
  '{{mac}}',
  mac ? await template('mac.html') : '',
)
const mark = game
  .match(/<div class="brand">(<svg.*?<\/svg>)/)[1]
  .replace('<svg ', '<svg xmlns="http://www.w3.org/2000/svg" ')
await writeFile(site + '/index.html', render(html))
await writeFile(site + '/mark.svg', mark)
for (const file of ['style.css', 'plaza.jpg'])
  await copyFile('distribution/site/' + file, site + '/' + file)
await writeFile(site + '/.nojekyll', '')
await writeFile(site + '/README.md', render(await template('README.md')))
console.log('Built Pages site with ' + (mac ? 'Mac preview link' : 'browser demo only'))
