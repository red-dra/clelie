// Shared by the private host's download button and the public starter build.
// Read only the fixed game assets. Never serialize the live DOM or host state.
export async function playableCopy(asset, layout, online = false) {
  const files = {
    'isles-core': 'vendor/three.core.min.js',
    'isles-three': 'vendor/three.module.min.js',
    'isles-materials': 'materials.js',
    'isles-scene': 'scene.js',
    'isles-crew': 'crew.js',
    'isles-board': 'board.js',
    'isles-workspace': 'workspace.js',
    'isles-calls': 'calls.js',
    'isles-markdown': 'markdown.js',
    'isles-marked': 'vendor/marked.esm.js',
    'isles-room': 'room.js',
    'isles-world': 'world.js',
    'isles-studio': 'studio.js',
    'isles-proposal': 'proposal.js',
    'isles-circuit': 'circuit.js',
    'isles-evolution': 'evolution.js',
    'isles-release': 'release.js',
    'isles-models': 'models.js',
    ...(online
      ? {
          'isles-online': 'online.js',
          'isles-puter-usage': 'puter-usage.js',
          'isles-tasks': 'tasks.js',
          'isles-characters': 'characters.js',
        }
      : {}),
  }
  const imports = Object.fromEntries(Object.keys(files).map((name) => [name, null]))
  await Promise.all(
    Object.entries(files).map(async ([name, path]) => {
      let source = await asset(path)
      for (const [key, file] of Object.entries(files)) {
        const relative = path.startsWith('vendor/') ? file.replace('vendor/', '') : file
        source = source
          .replaceAll("from '" + './' + relative + "'", "from '" + key + "'")
          .replaceAll('from"./' + relative + '"', 'from"' + key + '"')
      }
      const bytes = new TextEncoder().encode(source)
      let encoded = ''
      for (let i = 0; i < bytes.length; i += 8192)
        encoded += String.fromCharCode(...bytes.subarray(i, i + 8192))
      imports[name] = 'data:text/javascript;base64,' + btoa(encoded)
    }),
  )
  const [html, css, license, projectLicense] = await Promise.all(
    ['', 'world.css', 'vendor/THREE-LICENSE', 'LICENSE'].map(asset),
  )
  const contracts = online
    ? {
        brief: await asset('workflow/01-brief/CONTEXT.md'),
        delivery: await asset('workflow/05-delivery/CONTEXT.md'),
      }
    : undefined
  return html
    .replace('<link rel="stylesheet" href="world.css">', () => '<style>' + css + '</style>')
    .replace('<script type="module" src="world.js"></script>', () =>
      [
        '<!-- ' + projectLicense + ' -->',
        '<!-- ' + license + ' -->',
        online
          ? `<meta http-equiv="Content-Security-Policy" content="connect-src https://*.puter.com wss://*.puter.com https://puter.com; object-src 'none'; base-uri 'none'">`
          : '<meta http-equiv="Content-Security-Policy" content="connect-src \'none\'; object-src \'none\'">',
        '<script>window.aetherCopy=' +
          JSON.stringify({ layout, contracts }).replaceAll('<', '\\u003c') +
          '</script>',
        '<script type="importmap">' + JSON.stringify({ imports }) + '</script>',
        online ? '<script type="module">import "isles-online"</script>' : '',
        '<script type="module">import "isles-world"</script>',
      ].join('\n'),
    )
}
