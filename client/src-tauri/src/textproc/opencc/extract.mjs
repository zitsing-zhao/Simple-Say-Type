#!/usr/bin/env node
// Extracts the exact OpenCC dictionaries used by opencc-js `t2cn` (from: "tw", to: "cn")
// and `cn2t` (from: "cn", to: "tw") into compact raw-deflate blobs for Rust `textproc`.
//
// Usage: node client/src-tauri/src/textproc/opencc/extract.mjs

import fs from 'node:fs'
import path from 'node:path'
import zlib from 'node:zlib'
import { fileURLToPath } from 'node:url'

const here = path.dirname(fileURLToPath(import.meta.url))
const clientDir = path.resolve(here, '../../../..')
const dictDir = path.join(clientDir, 'node_modules/opencc-js/dist/esm-lib/dict')

function loadDict(name) {
  const txt = fs.readFileSync(path.join(dictDir, `${name}.js`), 'utf8')
  const match = txt.match(/export default "(.*)"/s)
  if (!match) throw new Error(`Failed to parse opencc-js dict: ${name}`)
  const raw = JSON.parse(`"${match[1]}"`)
  if (!raw) return []
  return raw.split('|').map((line) => {
    const idx = line.indexOf(' ')
    if (idx === -1) throw new Error(`Bad entry in ${name}: ${line}`)
    return [line.slice(0, idx), line.slice(idx + 1)]
  })
}

// Mirrors opencc-js Trie.loadDictGroup: later dicts in the array are loaded first,
// so earlier dicts override later ones on duplicate keys.
function mergeDictGroup(names) {
  const map = new Map()
  for (const name of [...names].reverse()) {
    for (const [k, v] of loadDict(name)) {
      map.set(k, v)
    }
  }
  return [...map.entries()].sort((a, b) => (a[0] < b[0] ? -1 : a[0] > b[0] ? 1 : 0))
}

function encodeSection(entries) {
  const lines = []
  for (const [k, v] of entries) {
    if (/[\x00\x01\t\n]/.test(k) || /[\x00\x01\t\n]/.test(v)) {
      throw new Error(`Reserved control character in entry: ${JSON.stringify([k, v])}`)
    }
    const kc = [...k]
    const vc = [...v]
    let encV = v
    if (kc.length === vc.length) {
      encV = vc.map((c, i) => (c === kc[i] ? '\x01' : c)).join('')
    }
    lines.push(`${k}\t${encV}`)
  }
  return lines.join('\n')
}

function writeBlob(filename, sections) {
  const plain = Buffer.from(sections.map(encodeSection).join('\x00'), 'utf8')
  const compressed = zlib.deflateRawSync(plain, { level: 9 })
  const outPath = path.join(here, filename)
  fs.writeFileSync(outPath, compressed)
  console.log(
    `${filename.padEnd(14)} raw=${String(plain.length).padStart(7)} B  deflate=${String(compressed.length).padStart(7)} B`,
  )
}

// Shared normalization chain: CJK_Compatibility_Ideographs
writeBlob('norm.deflate', [mergeDictGroup(['CJK_Compatibility_Ideographs'])])

// t2cn (from: "tw", to: "cn") -> opencc-js config `tw2s`:
//   segmentation: [TSPhrases]
//   conversionChain: [[TWVariantsRevPhrases, TWVariantsRev], [TSPhrases, TSCharacters]]
writeBlob('tw2s.deflate', [
  mergeDictGroup(['TWVariantsRevPhrases', 'TWVariantsRev']),
  mergeDictGroup(['TSPhrases']),
  mergeDictGroup(['TSCharacters']),
])

// cn2t (from: "cn", to: "tw") -> opencc-js config `s2tw`:
//   segmentation: [STPhrases, STPhrases_GeneratedFromRegionalPhrases]
//   conversionChain: [[STPhrases, STPhrases_GeneratedFromRegionalPhrases, STCharacters], [TWVariantsPhrases, TWVariants]]
writeBlob('s2tw.deflate', [
  mergeDictGroup(['STPhrases', 'STPhrases_GeneratedFromRegionalPhrases']),
  mergeDictGroup(['STCharacters']),
  mergeDictGroup(['TWVariantsPhrases', 'TWVariants']),
])
