// Marked provides the GFM lexer only. Build a small, inert DOM from its tokens.
// In particular, never pass model HTML to a parser or load remote images.
import { lexer } from './vendor/marked.esm.js'

function child(parent, tag) {
  const el = document.createElement(tag)
  parent.append(el)
  return el
}

function table(parent, { header, rows }) {
  const scroll = child(parent, 'div')
  scroll.className = 'tableScroll'
  scroll.tabIndex = 0
  const grid = child(scroll, 'table')
  const row = (section, cells, tag) => {
    const tr = child(section, 'tr')
    for (const cell of cells) append(child(tr, tag), cell.tokens)
  }
  row(child(grid, 'thead'), header, 'th')
  const body = child(grid, 'tbody')
  for (const cells of rows) row(body, cells, 'td')
}

function append(parent, tokens) {
  for (const t of tokens) {
    switch (t.type) {
      case 'space':
      case 'def':
        break
      case 'heading':
        append(child(parent, 'h' + Math.min(6, t.depth + 1)), t.tokens)
        break
      case 'paragraph':
        append(child(parent, 'p'), t.tokens)
        break
      case 'blockquote':
      case 'strong':
      case 'em':
      case 'del':
        append(child(parent, t.type), t.tokens)
        break
      case 'hr':
      case 'br':
        child(parent, t.type)
        break
      case 'list': {
        const list = child(parent, t.ordered ? 'ol' : 'ul')
        if (t.ordered) list.start = t.start
        for (const item of t.items) append(child(list, 'li'), item.tokens)
        break
      }
      case 'checkbox':
        parent.append(t.checked ? '☑ ' : '☐ ')
        break
      case 'table':
        table(parent, t)
        break
      case 'codespan':
      case 'code':
        child(t.type === 'code' ? child(parent, 'pre') : parent, 'code').textContent = t.text
        break
      case 'link': {
        const url = URL.parse(t.href)
        if (url?.protocol !== 'https:' || url.username || url.password) {
          append(parent, t.tokens)
          break
        }
        const a = child(parent, 'a')
        a.href = url.href
        a.title = url.href
        a.rel = 'noopener noreferrer'
        a.target = '_blank'
        append(a, t.tokens)
        break
      }
      default:
        if (t.type === 'text' && t.tokens) append(parent, t.tokens)
        else parent.append(t.text ?? t.raw)
    }
  }
}

export function renderMarkdown(root, text) {
  root.classList.add('markdown')
  const body = document.createDocumentFragment()
  try {
    append(body, lexer(text, { gfm: true }))
    root.replaceChildren(body)
  } catch {
    // The original answer must remain readable even for malformed input.
    root.replaceChildren()
    child(root, 'pre').textContent = text
  }
}
