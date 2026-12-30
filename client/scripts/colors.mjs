// Finds colors written as values, for check-ui.mjs. The approved ones are in docs/design/reference.html.
import fs from 'node:fs'

const NAMES = 'aliceblue|antiquewhite|aqua|aquamarine|azure|beige|bisque|black|blanchedalmond|blue|blueviolet|brown|burlywood|cadetblue|chartreuse|chocolate|coral|cornflowerblue|cornsilk|crimson|cyan|darkblue|darkcyan|darkgoldenrod|darkgr[ae]y|darkgreen|darkkhaki|darkmagenta|darkolivegreen|darkorange|darkorchid|darkred|darksalmon|darkseagreen|darkslateblue|darkslategr[ae]y|darkturquoise|darkviolet|deeppink|deepskyblue|dimgr[ae]y|dodgerblue|firebrick|floralwhite|forestgreen|fuchsia|gainsboro|ghostwhite|gold|goldenrod|gr[ae]y|green|greenyellow|honeydew|hotpink|indianred|indigo|ivory|khaki|lavender|lavenderblush|lawngreen|lemonchiffon|lightblue|lightcoral|lightcyan|lightgoldenrodyellow|lightgr[ae]y|lightgreen|lightpink|lightsalmon|lightseagreen|lightskyblue|lightslategr[ae]y|lightsteelblue|lightyellow|lime|limegreen|linen|magenta|maroon|mediumaquamarine|mediumblue|mediumorchid|mediumpurple|mediumseagreen|mediumslateblue|mediumspringgreen|mediumturquoise|mediumvioletred|midnightblue|mintcream|mistyrose|moccasin|navajowhite|navy|oldlace|olive|olivedrab|orange|orangered|orchid|palegoldenrod|palegreen|paleturquoise|palevioletred|papayawhip|peachpuff|peru|pink|plum|powderblue|purple|rebeccapurple|red|rosybrown|royalblue|saddlebrown|salmon|sandybrown|seagreen|seashell|sienna|silver|skyblue|slateblue|slategr[ae]y|snow|springgreen|steelblue|tan|teal|thistle|tomato|turquoise|violet|wheat|white|whitesmoke|yellow|yellowgreen'
const NUM = '[\\d.]+'
const HEX = /(?<![\w&-])#(?:[0-9a-f]{8}|[0-9a-f]{6}|[0-9a-f]{3,4})(?![\w-])/gi
const RGB = new RegExp(`\\brgba?\\(\\s*(${NUM})[\\s,]+(${NUM})[\\s,]+(${NUM})(?:[\\s,/]+(${NUM}%?))?\\s*\\)`, 'gi')
const HSL = new RegExp(`\\bhsla?\\(\\s*(${NUM})(?:deg)?[\\s,]+(${NUM})%[\\s,]+(${NUM})%(?:[\\s,/]+(${NUM}%?))?\\s*\\)`, 'gi')
const TRIPLET = new RegExp(`(?<=--[\\w-]+:\\s*)(${NUM}) (${NUM})% (${NUM})%(?=\\s*(?:;|\\}|/))`, 'g')
const OTHER = /\b(?:hwb|lab|lch|oklab|oklch|color)\(/gi
const NAMED = new RegExp(`(?<![\\w-])(?:${NAMES})(?![\\w(-])`, 'gi')
const UTILITY = /(?<![\w-])(?:text|bg|border|ring|fill|stroke|decoration|outline|from|via|to)-(?:white|black)(?![\w-])/g
const RUST = /\b0x([0-9a-f]{6})\b/gi

const alphaOf = (raw) => raw === undefined ? 1 : raw.endsWith('%') ? parseFloat(raw) / 100 : parseFloat(raw)
const parseHex = (hex) => {
  const digits = hex.slice(1), wide = digits.length < 5 ? [...digits].map((d) => d + d).join('') : digits
  const part = (i) => parseInt(wide.slice(i, i + 2), 16)
  return { rgb: [part(0), part(2), part(4)], alpha: wide.length === 8 ? part(6) / 255 : 1 }
}
const parseHsl = (h, s, l) => {
  const a = (s / 100) * Math.min(l / 100, 1 - l / 100)
  return [0, 8, 4].map((n) => {
    const k = (n + h / 30) % 12
    return 255 * (l / 100 - a * Math.max(-1, Math.min(k - 3, 9 - k, 1)))
  })
}

/** Every color literal in `code`: { index, text, rgb, alpha }. `rgb` is null if it cannot be compared. */
export function colorLiterals(code, kind) {
  const found = []
  const add = (re, read) => { for (const m of code.matchAll(re)) found.push({ index: m.index, text: m[0], ...read(m) }) }
  const unknown = () => ({ rgb: null, alpha: 1 })
  if (kind === 'rust') {
    add(RUST, (m) => parseHex('#' + m[1]))
    return found
  }
  add(HEX, (m) => parseHex(m[0]))
  add(RGB, (m) => ({ rgb: [m[1], m[2], m[3]].map(Number), alpha: alphaOf(m[4]) }))
  add(HSL, (m) => ({ rgb: parseHsl(+m[1], +m[2], +m[3]), alpha: alphaOf(m[4]) }))
  add(OTHER, unknown)
  if (kind === 'css') {
    add(TRIPLET, (m) => ({ rgb: parseHsl(+m[1], +m[2], +m[3]), alpha: 1 }))
    // Only in values: a selector or a font may contain the same word.
    for (const m of code.matchAll(/(?<=[{;]\s*)(?!font)([\w-]+)\s*:([^;{}]*)/g)) {
      const start = m.index + m[0].length - m[2].length
      const value = m[2].replace(/"[^"]*"|'[^']*'|url\([^)]*\)/g, (s) => ' '.repeat(s.length))
      for (const n of value.matchAll(NAMED)) found.push({ index: start + n.index, text: n[0], ...unknown() })
    }
  } else {
    add(UTILITY, unknown)
  }
  return found
}

const near = (a, b) => a.every((v, i) => Math.abs(v - b[i]) <= 1)

/** The colors of the reference page, and the one the app makes from two of them. */
export function approvedColors(referenceFile) {
  const html = fs.readFileSync(referenceFile, 'utf8')
  const tokens = [...html.matchAll(/(--[\w-]+): (#[0-9a-f]{6});/g)].map((m) => [m[1], parseHex(m[2]).rgb])
  const all = (name) => tokens.filter(([n]) => n === name).map(([, rgb]) => rgb)
  const cards = all('--card'), texts = all('--foreground')
  if (tokens.length < 38 || cards.length !== 2 || texts.length !== 2) throw new Error('check-ui: cannot read the colors of docs/design/reference.html')
  // Hover, --accent: 8% of the text color on a group.
  const hover = cards.map((card, i) => card.map((v, n) => v + (texts[i][n] - v) * 0.08))
  return [...tokens.map(([, rgb]) => rgb), ...hover]
}

/** Black is allowed only as a shadow. */
export const isApproved = ({ rgb, alpha }, approved) => rgb !== null
  && (alpha < 0.5 ? near(rgb, [0, 0, 0]) : approved.some((color) => near(rgb, color)))
