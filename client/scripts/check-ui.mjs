// UI convention check: keeps page code on the shared tokens and components.
//
// The rules mirror the design spec (tokens in src/themes/types.ts, components in src/components/ui/,
// gallery at dev-preview/gallery.html). Each rule counts violations in src/**/*.tsx and compares
// with scripts/ui-baseline.json: a count may go down, never up. That lets old code be cleaned up
// in batches while new code cannot add to the pile.
//
// Colors are checked in the style sheets and in the native bar too (see COLOR_RULES).
//
//   node scripts/check-ui.mjs            check against the baseline (used by run-tests.ps1)
//   node scripts/check-ui.mjs --list     print every violation with file:line
//   node scripts/check-ui.mjs --update   rewrite the baseline with the current counts
//
// Exit code 1 when any rule is above its baseline.

import fs from 'node:fs'
import path from 'node:path'
import { fileURLToPath } from 'node:url'
import { approvedColors, colorLiterals, isApproved } from './colors.mjs'

const here = path.dirname(fileURLToPath(import.meta.url))
const srcDir = path.resolve(here, '../src')
const baselineFile = path.join(here, 'ui-baseline.json')

// Not product UI, or deliberately off-system: the recording overlay (the website copies it 1:1),
// debug pages, the dev gallery, the welcome guide (brand type), tests.
const SKIP = /(^|\/)(overlay|update-notification|debug|dev|studio|__tests__)\/|PTTLab|WelcomeGuide|components\/welcome\/|kiro-/

const B = '(?<![\\w/\\[-])'
const E = '(?![\\w\\[.-])'
const PALETTE = 'slate|gray|zinc|neutral|stone|red|orange|amber|yellow|lime|green|emerald|teal|cyan|sky|blue|indigo|violet|purple|fuchsia|pink|rose'

/** @type {{ id: string, hint: string, re: RegExp, skip?: RegExp }[]} */
const RULES = [
  {
    id: 'text-opacity',
    hint: 'text levels: text-foreground / text-foreground/75 (long body text, softer than titles) / text-muted-foreground / text-faint',
    re: new RegExp(`${B}text-muted-foreground\\/(?!0${E})\\d+|${B}text-foreground\\/(?!75${E})\\d+`, 'g'),
  },
  {
    id: 'border-opacity',
    hint: 'lines have two levels: border-border (controls, cards) / border-divider (separators)',
    re: new RegExp(`${B}(?:border|divide)-(?:border|muted-foreground)\\/\\d+|${B}border-input${E}`, 'g'),
  },
  {
    id: 'surface-opacity',
    hint: 'use bg-panel for soft panels, bg-muted for wells, hover:bg-accent or hover:bg-accent/40 for hover',
    re: new RegExp(`${B}bg-(?:muted|secondary)\\/\\d+|${B}bg-accent\\/(?!40${E})\\d+`, 'g'),
    // the button component owns its own hover / pressed shades
    skip: /components\/ui\/button\.tsx/,
  },
  {
    id: 'font-size',
    hint: 'sizes are text-2xs 11 / text-xs 12 / text-note 13 (row descriptions only) / text-sm 14 / text-base 16 / text-2xl 24',
    re: new RegExp(`${B}text-(?:\\[\\d+(?:\\.\\d+)?(?:px|rem)\\]|lg|xl|[3-9]xl)${E}`, 'g'),
  },
  {
    id: 'font-weight',
    hint: 'weights are regular, font-medium and font-semibold; font-bold is for the logo only',
    re: new RegExp(`${B}font-(?:bold|extrabold|black)${E}`, 'g'),
  },
  {
    id: 'palette-color',
    hint: 'use theme tokens (text-warning-strong, bg-destructive/10, border-success ...), not Tailwind palette colors',
    re: new RegExp(`${B}(?:text|bg|border|ring|fill|stroke|decoration)-(?:${PALETTE})-\\d+`, 'g'),
    // diff view needs fixed red/green backgrounds; the appearance page draws the always-black overlay
    skip: /AsrDiffPreview|AppearancePage|CustomWaveEditor/,
  },
  {
    id: 'radius-shadow',
    hint: 'radius: rounded 4 / rounded-md 6 / rounded-lg 8 / rounded-xl 12 / rounded-full; shadow: shadow-sm / shadow-lg / shadow-2xl',
    re: new RegExp(`${B}(?:rounded-(?:2xl|3xl)|shadow-(?:md|xl)|shadow)${E}(?!-)`, 'g'),
    skip: /components\/ui\/switch\.tsx|TitleBar/,
  },
  {
    id: 'raw-field',
    hint: 'use Input / Textarea / inputClass() / textareaClass() from components/ui/input and Select from components/ui/select',
    // a raw text field or textarea whose className is a hand-written string, or any native <select>
    re: /<(?:input|textarea)\b(?![^>]*type="(?:checkbox|file|range|radio|color)")[^>]*className="[^"]*\bborder\b[^"]*"|<select\b/g,
    skip: /components\/ui\//,
  },
  {
    id: 'button-size-override',
    hint: 'set the size prop on <Button> (default 32px, xs 28px, lg 36px) instead of h-* / text-* classes',
    re: /<Button\b[^>]*className="[^"]*\b(?:h-\d+|text-(?:xs|sm))\b[^"]*"/g,
  },
]

// This app's own look: only colors of the reference page. The style sheets that came with SayIt may
// keep theirs, but not get more.
const COLOR_RULES = [
  {
    id: 'color-off-list',
    hint: 'use a color of docs/design/reference.html, through its variable; a new color goes there first',
    files: [/^src\/(simple|overlay)\/[^/]+\.(css|tsx?)$/, /^src-tauri\/src\/overlay_native\/(?!evidence)[^/]+\.rs$/],
    // tests, and a caption that only the old settings pages show
    skip: /\.test\.ts$|CaptionBubble/,
    allow: true,
  },
  {
    id: 'color-old-css',
    hint: 'these style sheets come from SayIt; put new styles into src/simple/simple.css',
    files: [/^src\/.+\.css$/],
    skip: /^src\/(simple|overlay)\//,
  },
]

function walk(dir, out = []) {
  for (const entry of fs.readdirSync(dir, { withFileTypes: true })) {
    const p = path.join(dir, entry.name).replace(/\\/g, '/')
    if (entry.isDirectory()) walk(p, out)
    else if (entry.name.endsWith('.tsx') && !SKIP.test(p)) out.push(p)
  }
  return out
}

const root = path.resolve(here, '..').replace(/\\/g, '/')
const filesIn = (dir) => fs.readdirSync(path.join(root, dir), { recursive: true, withFileTypes: true })
  .filter((entry) => entry.isFile())
  .map((entry) => path.relative(root, path.join(entry.parentPath ?? entry.path, entry.name)).replace(/\\/g, '/'))
const blank = (text, re) => text.replace(re, (m) => m.replace(/[^\n]/g, ' '))

const list = process.argv.includes('--list')
const update = process.argv.includes('--update')
const counts = Object.fromEntries([...RULES, ...COLOR_RULES].map((r) => [r.id, 0]))
const found = []

for (const file of walk(srcDir.replace(/\\/g, '/'))) {
  const text = fs.readFileSync(file, 'utf8')
  // comments explain old class names all the time; only look at code
  const code = text.replace(/\/\*[\s\S]*?\*\//g, (m) => m.replace(/[^\n]/g, ' ')).replace(/(^|[^:"'`])\/\/[^\n]*/g, (m, p) => p + ' '.repeat(m.length - p.length))
  for (const rule of RULES) {
    if (rule.skip && rule.skip.test(file)) continue
    rule.re.lastIndex = 0
    let m
    while ((m = rule.re.exec(code))) {
      counts[rule.id]++
      if (list) {
        const line = code.slice(0, m.index).split('\n').length
        found.push(`${rule.id}\t${path.relative(path.resolve(here, '..'), file).replace(/\\/g, '/')}:${line}\t${m[0].slice(0, 90).replace(/\s+/g, ' ')}`)
      }
    }
  }
}

const approved = approvedColors(path.join(root, '../docs/design/reference.html'))
const colorFiles = [...filesIn('src'), ...filesIn('src-tauri/src/overlay_native')]
for (const rule of COLOR_RULES) {
  const files = colorFiles.filter((file) => rule.files.some((re) => re.test(file)) && !rule.skip.test(file))
  // A moved folder must not turn the check off without anybody noticing.
  for (const re of rule.files) if (!files.some((file) => re.test(file))) throw new Error(`check-ui: ${rule.id} finds no file for ${re}`)
  for (const file of files) {
    const kind = file.endsWith('.css') ? 'css' : file.endsWith('.rs') ? 'rust' : 'script'
    let code = blank(fs.readFileSync(path.join(root, file), 'utf8'), /\/\*[\s\S]*?\*\//g)
    if (kind !== 'css') code = blank(code, /(?<=^|\s)\/\/[^\n]*/g)
    for (const color of colorLiterals(code, kind)) {
      if (rule.allow && isApproved(color, approved)) continue
      counts[rule.id]++
      const line = `${rule.id}\t${file}:${code.slice(0, color.index).split('\n').length}\t${color.text}`
      if (list) found.push(line)
      else if (rule.allow) console.error(`check-ui: ${line}`)
    }
  }
}

if (list) console.log(found.sort().join('\n'))

if (update) {
  fs.writeFileSync(baselineFile, JSON.stringify(counts, null, 2) + '\n')
  console.log('check-ui: baseline updated', counts)
  process.exit(0)
}

const baseline = fs.existsSync(baselineFile) ? JSON.parse(fs.readFileSync(baselineFile, 'utf8')) : {}
let failed = false
for (const rule of [...RULES, ...COLOR_RULES]) {
  const allowed = baseline[rule.id] ?? 0
  const now = counts[rule.id]
  if (now > allowed) {
    failed = true
    console.error(`check-ui: ${rule.id} has ${now} violations, baseline allows ${allowed}.\n  ${rule.hint}\n  run: node scripts/check-ui.mjs --list`)
  } else if (now < allowed) {
    console.log(`check-ui: ${rule.id} is down to ${now} (baseline ${allowed}). Lower the baseline: node scripts/check-ui.mjs --update`)
  }
}
if (failed) process.exit(1)
console.log(`check-ui: ok (${[...RULES, ...COLOR_RULES].map((r) => `${r.id} ${counts[r.id]}`).join(', ')})`)
