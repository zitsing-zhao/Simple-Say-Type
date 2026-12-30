import { describe, expect, it } from 'vitest'
import type { VocabularyEntry } from '@/services/polish'
import {
  mergeAliases,
  parseAliasInput,
  describeRemoval,
  removeVocabularyEntry,
  restoreVocabularyEntry,
  upsertVocabularyEntry,
  validateVocabularyDraft,
} from './dictionaryModel'

// i18n-allow-start: CJK sample data for personal dictionary validation tests
const EXISTING: VocabularyEntry[] = [
  { id: '1', term: 'Claude', aliases: ['Cloud', '克劳德'], match: 'context' },
  { id: '2', term: 'Tauri', aliases: ['Tory', '塔里'], match: 'always' },
]

describe('dictionary alias parsing', () => {
  it('splits English/Chinese commas, semicolons, and newlines, trimming and deduplicating', () => {
    expect(parseAliasInput(' Cloud, 克劳德，cloud ; 劳德\n  ')).toEqual(['Cloud', '克劳德', '劳德'])
    expect(parseAliasInput('   ')).toEqual([])
  })

  it('merges chips and pending input without duplicating or copying the exact term', () => {
    expect(mergeAliases(['Cloud'], 'Claude, 克劳德, cloud', 'Claude')).toEqual(['Cloud', '克劳德'])
    // Different casing from term is kept so capitalization fixes still work
    expect(mergeAliases([], 'claude, cloud', 'Claude')).toEqual(['claude', 'cloud'])
  })
})

describe('dictionary validation', () => {
  it('rejects empty or whitespace-only terms', () => {
    expect(validateVocabularyDraft({ term: '', aliases: ['Cloud'], match: 'always' }, EXISTING)).toEqual({
      ok: false,
      error: 'empty_term',
    })
    expect(validateVocabularyDraft({ term: '   ', aliases: [], match: 'context' }, EXISTING)).toEqual({
      ok: false,
      error: 'empty_term',
    })
  })

  it('rejects duplicate terms case-insensitively when adding or editing another entry', () => {
    expect(validateVocabularyDraft({ term: 'claude', aliases: ['Cloud'], match: 'context' }, EXISTING)).toEqual({
      ok: false,
      error: 'duplicate_term',
    })
    expect(validateVocabularyDraft({ term: ' TAURI ', aliases: ['Tory'], match: 'always' }, EXISTING, '1')).toEqual({
      ok: false,
      error: 'duplicate_term',
    })
  })

  it('allows saving an edited entry with its own term unchanged or re-cased', () => {
    const res = validateVocabularyDraft(
      { term: 'Claude', aliases: ['Cloud'], pendingAlias: '克劳德', match: 'context' },
      EXISTING,
      '1',
    )
    expect(res).toEqual({
      ok: true,
      value: { term: 'Claude', aliases: ['Cloud', '克劳德'], match: 'context' },
    })
  })

  it('accepts valid new entries with both match modes and CJK terms/aliases', () => {
    const res = validateVocabularyDraft(
      { term: '  Lody  ', aliases: ['Lottie'], pendingAlias: '罗迪, lottie', match: 'always' },
      EXISTING,
    )
    expect(res).toEqual({
      ok: true,
      value: { term: 'Lody', aliases: ['Lottie', '罗迪'], match: 'always' },
    })
  })
})
// i18n-allow-end

describe('dictionary CRUD helpers', () => {
  it('prepends new entries, updates existing entries in place, and deletes by id', () => {
    const added = upsertVocabularyEntry(
      EXISTING,
      { term: 'Vitest', aliases: ['V test'], match: 'always' },
      null,
      () => '3',
    )
    expect(added.map((e) => e.id)).toEqual(['3', '1', '2'])

    const updated = upsertVocabularyEntry(
      added,
      { term: 'Claude Code', aliases: ['Cloud Code'], match: 'always' },
      '1',
    )
    expect(updated.find((e) => e.id === '1')).toEqual({
      id: '1',
      term: 'Claude Code',
      aliases: ['Cloud Code'],
      match: 'always',
    })

    const removed = removeVocabularyEntry(updated, '2')
    expect(removed.map((e) => e.id)).toEqual(['3', '1'])
  })
})

describe('undo of a removed term', () => {
  const list = ['a', 'b', 'c'].map((id) => ({ id, term: `Term ${id}`, aliases: [id], match: 'always' as const }))
  const undo = (id: string, change = (entries: typeof list) => entries) =>
    restoreVocabularyEntry(change(removeVocabularyEntry(list, id) as typeof list), describeRemoval(list, id)!)

  it('puts the first, a middle and the last term back in their old places, unchanged', () => {
    for (const { id } of list) expect(undo(id)).toEqual(list)
    expect(restoreVocabularyEntry([], describeRemoval([list[0]], 'a')!)).toEqual([list[0]])
  })

  it('keeps the place when a term was added meanwhile', () => {
    const added = { id: 'n', term: 'New', aliases: [], match: 'always' as const }
    expect(undo('b', (entries) => [added, ...entries]).map((e) => e.id)).toEqual(['n', 'a', 'b', 'c'])
  })

  it('does not make a second copy of a term that was added again', () => {
    const again = { id: 'n', term: 'term B', aliases: [], match: 'always' as const }
    expect(undo('b', (entries) => [again, ...entries]).map((e) => e.id)).toEqual(['n', 'a', 'c'])
  })

  it('has nothing to undo for an unknown term', () => {
    expect(describeRemoval(list, 'x')).toBeNull()
  })
})
