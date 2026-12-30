import type { VocabularyEntry } from '@/services/polish'

export type VocabularyValidationError = 'empty_term' | 'duplicate_term'

export interface VocabularyDraft {
  term: string
  aliases: string[]
  pendingAlias?: string
  match: 'always' | 'context'
}

export type VocabularyValidationResult =
  | { ok: true; value: Omit<VocabularyEntry, 'id'> }
  | { ok: false; error: VocabularyValidationError }

const ALIAS_SPLIT_RE = /[,;\uFF0C\uFF1B\r\n]+/

/** Split user input into clean, non-empty, deduplicated alias tokens. */
export function parseAliasInput(raw: string): string[] {
  if (!raw) return []
  const seen = new Set<string>()
  const out: string[] = []
  for (const part of raw.split(ALIAS_SPLIT_RE)) {
    const cleaned = part.trim()
    if (!cleaned) continue
    const key = cleaned.toLowerCase()
    if (seen.has(key)) continue
    seen.add(key)
    out.push(cleaned)
  }
  return out
}

/** Combine existing alias chips with any uncommitted text, removing duplicates and exact matches to the term. */
export function mergeAliases(existing: ReadonlyArray<string>, pendingRaw: string, term: string): string[] {
  const trimmedTerm = term.trim()
  const seen = new Set<string>()
  const merged: string[] = []
  const candidates = [...existing, ...parseAliasInput(pendingRaw)]
  for (const raw of candidates) {
    const cleaned = raw.trim()
    if (!cleaned || cleaned === trimmedTerm) continue
    const key = cleaned.toLowerCase()
    if (seen.has(key)) continue
    seen.add(key)
    merged.push(cleaned)
  }
  return merged
}

/** Validate a dictionary draft against existing entries (case-insensitive duplicate check, ignoring the edited item). */
export function validateVocabularyDraft(
  draft: VocabularyDraft,
  entries: ReadonlyArray<VocabularyEntry>,
  editingId: string | null = null,
): VocabularyValidationResult {
  const term = draft.term.trim()
  if (!term) return { ok: false, error: 'empty_term' }

  const normalizedTerm = term.toLowerCase()
  const duplicate = entries.some(
    (entry) => entry.id !== editingId && entry.term.trim().toLowerCase() === normalizedTerm,
  )
  if (duplicate) return { ok: false, error: 'duplicate_term' }

  const aliases = mergeAliases(draft.aliases, draft.pendingAlias ?? '', term)
  return {
    ok: true,
    value: {
      term,
      aliases,
      match: draft.match === 'context' ? 'context' : 'always',
    },
  }
}

export function createVocabularyId(): string {
  if (typeof crypto !== 'undefined' && typeof crypto.randomUUID === 'function') {
    return crypto.randomUUID()
  }
  return `vocab-${Date.now().toString(36)}-${Math.random().toString(36).slice(2, 8)}`
}

export function upsertVocabularyEntry(
  entries: ReadonlyArray<VocabularyEntry>,
  value: Omit<VocabularyEntry, 'id'>,
  editingId: string | null,
  makeId: () => string = createVocabularyId,
): VocabularyEntry[] {
  if (editingId) {
    return entries.map((entry) => (entry.id === editingId ? { id: entry.id, ...value } : entry))
  }
  return [{ id: makeId(), ...value }, ...entries]
}

export function removeVocabularyEntry(
  entries: ReadonlyArray<VocabularyEntry>,
  id: string,
): VocabularyEntry[] {
  return entries.filter((entry) => entry.id !== id)
}

/** What Undo needs. `beforeId` is the next term, so a term added meanwhile does not shift the place. */
export interface RemovedEntry {
  entry: VocabularyEntry
  beforeId: string | null
}

export function describeRemoval(entries: ReadonlyArray<VocabularyEntry>, id: string): RemovedEntry | null {
  const index = entries.findIndex((entry) => entry.id === id)
  if (index < 0) return null
  return { entry: entries[index], beforeId: entries[index + 1]?.id ?? null }
}

/** Where the removed term was. At the end if it was last. */
export function removedIndex(entries: ReadonlyArray<VocabularyEntry>, { beforeId }: RemovedEntry): number {
  const index = entries.findIndex((entry) => entry.id === beforeId)
  return index < 0 ? entries.length : index
}

/** Puts the term back in its old place, unless the same term was added again meanwhile. */
export function restoreVocabularyEntry(
  entries: ReadonlyArray<VocabularyEntry>,
  removed: RemovedEntry,
): VocabularyEntry[] {
  const { entry } = removed
  if (!validateVocabularyDraft(entry, entries).ok) return [...entries]
  const index = removedIndex(entries, removed)
  return [...entries.slice(0, index), entry, ...entries.slice(index)]
}
