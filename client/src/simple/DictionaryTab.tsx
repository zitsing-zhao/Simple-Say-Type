import { useEffect, useState, type KeyboardEvent } from 'react'
import { ArrowRight, BookText, Pencil, Plus, Trash2, X } from 'lucide-react'
import { Button } from '@/components/ui/button'
import { IconButton } from '@/components/ui/icon-button'
import { Input } from '@/components/ui/input'
import { useT } from '@/i18n/useT'
import { cn } from '@/lib/utils'
import { parseVocabulary, VOCABULARY_KEY, type VocabularyEntry } from '@/services/polish'
import { refreshRecorderSettings } from '@/services/recorder'
import { getSetting, setSetting } from '@/services/store'
import {
  mergeAliases,
  removeVocabularyEntry,
  upsertVocabularyEntry,
  validateVocabularyDraft,
  type VocabularyValidationError,
} from './dictionaryModel'
import { CardGroup, SectionLabel } from './SettingPrimitives'

interface EditorState {
  editingId: string | null
  term: string
  aliases: string[]
  aliasInput: string
  match: 'always' | 'context'
  error: VocabularyValidationError | null
}

const emptyEditor = (): EditorState => ({
  editingId: null,
  term: '',
  aliases: [],
  aliasInput: '',
  match: 'always',
  error: null,
})

export function DictionaryTab() {
  const t = useT()
  const [entries, setEntries] = useState<VocabularyEntry[]>([])
  const [loaded, setLoaded] = useState(false)
  const [editor, setEditor] = useState<EditorState | null>(null)

  useEffect(() => {
    let active = true
    void getSetting<unknown>(VOCABULARY_KEY, []).then((raw) => {
      if (!active) return
      setEntries(parseVocabulary(raw))
      setLoaded(true)
    })
    return () => { active = false }
  }, [])

  const saveEntries = async (next: VocabularyEntry[]) => {
    setEntries(next)
    await setSetting(VOCABULARY_KEY, next)
    await refreshRecorderSettings()
  }

  const openAdd = () => setEditor(emptyEditor())

  const openEdit = (entry: VocabularyEntry) => {
    setEditor({
      editingId: entry.id,
      term: entry.term,
      aliases: [...entry.aliases],
      aliasInput: '',
      match: entry.match,
      error: null,
    })
  }

  const commitAliasInput = () => {
    if (!editor || !editor.aliasInput.trim()) return
    const nextAliases = mergeAliases(editor.aliases, editor.aliasInput, editor.term)
    setEditor({ ...editor, aliases: nextAliases, aliasInput: '' })
  }

  const handleAliasKeyDown = (event: KeyboardEvent<HTMLInputElement>) => {
    if (!editor) return
    if (event.key === 'Enter' || event.key === ',' || event.key === '\uFF0C') {
      event.preventDefault()
      commitAliasInput()
      return
    }
    if (event.key === 'Backspace' && !editor.aliasInput && editor.aliases.length > 0) {
      setEditor({ ...editor, aliases: editor.aliases.slice(0, -1) })
    }
  }

  const removeAlias = (target: string) => {
    if (!editor) return
    setEditor({ ...editor, aliases: editor.aliases.filter((item) => item !== target) })
  }

  const handleSubmit = async () => {
    if (!editor) return
    const check = validateVocabularyDraft(
      {
        term: editor.term,
        aliases: editor.aliases,
        pendingAlias: editor.aliasInput,
        match: editor.match,
      },
      entries,
      editor.editingId,
    )
    if (!check.ok) {
      setEditor({ ...editor, error: check.error })
      return
    }
    const next = upsertVocabularyEntry(entries, check.value, editor.editingId)
    setEditor(null)
    await saveEntries(next)
  }

  const handleDelete = async (id: string) => {
    if (editor?.editingId === id) setEditor(null)
    const next = removeVocabularyEntry(entries, id)
    await saveEntries(next)
  }

  const countLabel = entries.length === 1
    ? t('simple.dict.countOne')
    : t('simple.dict.count', { count: entries.length })

  const errorText = editor?.error === 'empty_term'
    ? t('simple.dict.errorEmptyTerm')
    : editor?.error === 'duplicate_term'
      ? t('simple.dict.errorDuplicateTerm')
      : ''

  return (
    <div className="space-y-3.5">
      <div className="flex items-center justify-between gap-2 px-1">
        <SectionLabel className="mb-0 px-0">
          {entries.length > 0 ? `${t('simple.dict.title')} · ${countLabel}` : t('simple.dict.title')}
        </SectionLabel>
        {!editor && entries.length > 0 && (
          <Button variant="outline" size="xs" onClick={openAdd}>
            <Plus className="h-3.5 w-3.5" aria-hidden />
            {t('simple.dict.add')}
          </Button>
        )}
      </div>

      {editor && (
        <CardGroup className="space-y-3.5 p-3.5">
          <p className="text-sm font-semibold leading-5 text-foreground">
            {t(editor.editingId ? 'simple.dict.formEditTitle' : 'simple.dict.formAddTitle')}
          </p>

          <div className="space-y-1.5">
            <label htmlFor="dict-term" className="block text-xs font-medium text-foreground">
              {t('simple.dict.termLabel')}
            </label>
            <Input
              id="dict-term"
              autoFocus
              value={editor.term}
              aria-invalid={Boolean(errorText)}
              placeholder={t('simple.dict.termPlaceholder')}
              onChange={(e) => setEditor({ ...editor, term: e.target.value, error: null })}
              onKeyDown={(e) => { if (e.key === 'Enter') void handleSubmit() }}
            />
            {errorText && (
              <p className="text-xs leading-4 text-destructive-strong" role="alert">
                {errorText}
              </p>
            )}
          </div>

          <div className="space-y-1.5">
            <label htmlFor="dict-aliases" className="block text-xs font-medium text-foreground">
              {t('simple.dict.aliasesLabel')}
            </label>
            {editor.aliases.length > 0 && (
              <div className="flex flex-wrap gap-1.5">
                {editor.aliases.map((alias) => (
                  <span
                    key={alias}
                    className="inline-flex items-center gap-1 rounded-md border border-border bg-panel px-2 py-0.5 text-xs text-foreground"
                  >
                    <span>{alias}</span>
                    <button
                      type="button"
                      onClick={() => removeAlias(alias)}
                      aria-label={t('simple.dict.removeAliasAria', { alias })}
                      className="rounded text-muted-foreground transition-colors hover:text-foreground focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring"
                    >
                      <X className="h-3 w-3" aria-hidden />
                    </button>
                  </span>
                ))}
              </div>
            )}
            <Input
              id="dict-aliases"
              value={editor.aliasInput}
              placeholder={t('simple.dict.aliasesPlaceholder')}
              onChange={(e) => setEditor({ ...editor, aliasInput: e.target.value })}
              onKeyDown={handleAliasKeyDown}
              onBlur={commitAliasInput}
            />
            <p className="text-2xs leading-4 text-muted-foreground">{t('simple.dict.aliasesHint')}</p>
          </div>

          <div className="space-y-1.5">
            <p id="dict-match-label" className="text-xs font-medium text-foreground">
              {t('simple.dict.matchLabel')}
            </p>
            <div role="radiogroup" aria-labelledby="dict-match-label" className="grid grid-cols-1 gap-2">
              {(
                [
                  {
                    value: 'always' as const,
                    title: t('simple.dict.matchAlways'),
                    desc: t('simple.dict.matchAlwaysDesc'),
                  },
                  {
                    value: 'context' as const,
                    title: t('simple.dict.matchContext'),
                    desc: t('simple.dict.matchContextDesc'),
                  },
                ]
              ).map((option) => {
                const selected = editor.match === option.value
                return (
                  <button
                    key={option.value}
                    type="button"
                    role="radio"
                    aria-checked={selected}
                    onClick={() => setEditor({ ...editor, match: option.value })}
                    className={cn(
                      'flex items-start gap-2.5 rounded-lg border px-3 py-2 text-left transition-colors',
                      'focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring focus-visible:ring-offset-2 focus-visible:ring-offset-card',
                      selected
                        ? 'border-foreground bg-panel'
                        : 'border-border bg-card hover:bg-accent/40',
                    )}
                  >
                    <span
                      aria-hidden
                      className={cn(
                        'mt-0.5 flex h-4 w-4 shrink-0 items-center justify-center rounded-full border',
                        selected ? 'border-foreground' : 'border-muted-foreground',
                      )}
                    >
                      {selected && <span className="h-2 w-2 rounded-full bg-foreground" />}
                    </span>
                    <span className="min-w-0">
                      <span className="block text-xs font-medium leading-4 text-foreground">{option.title}</span>
                      <span className="mt-0.5 block text-2xs leading-4 text-muted-foreground">{option.desc}</span>
                    </span>
                  </button>
                )
              })}
            </div>
          </div>

          <div className="flex items-center justify-end gap-2 pt-1">
            <Button variant="ghost" size="sm" onClick={() => setEditor(null)}>
              {t('simple.dict.cancel')}
            </Button>
            <Button size="sm" onClick={() => { void handleSubmit() }}>
              {t('simple.dict.save')}
            </Button>
          </div>
        </CardGroup>
      )}

      {loaded && entries.length === 0 && !editor && (
        <CardGroup className="flex flex-col items-center px-5 py-8 text-center">
          <div className="flex h-10 w-10 items-center justify-center rounded-xl bg-panel text-muted-foreground">
            <BookText className="h-5 w-5" aria-hidden />
          </div>
          <p className="mt-3 text-sm font-semibold leading-5 text-foreground">
            {t('simple.dict.emptyTitle')}
          </p>
          <p className="mt-1 max-w-xs text-xs leading-5 text-muted-foreground">
            {t('simple.dict.emptyNote')}
          </p>
          <div className="mt-3.5 inline-flex items-center gap-1.5 rounded-lg border border-border bg-panel px-2.5 py-1 text-2xs text-muted-foreground">
            <span>Cloud</span>
            <ArrowRight className="h-3 w-3" aria-hidden />
            <span className="font-medium text-foreground">Claude</span>
          </div>
          <Button size="sm" className="mt-4" onClick={openAdd}>
            <Plus className="h-3.5 w-3.5" aria-hidden />
            {t('simple.dict.add')}
          </Button>
        </CardGroup>
      )}

      {entries.length > 0 && (
        <CardGroup divided>
          {entries.map((entry) => (
            <div key={entry.id} className="flex items-start justify-between gap-2.5 px-3.5 py-3">
              <div className="min-w-0 flex-1">
                <div className="flex flex-wrap items-center gap-2">
                  <span className="text-sm font-medium leading-5 text-foreground">{entry.term}</span>
                  <span className="rounded-full bg-panel px-2 py-0.5 text-2xs font-medium text-muted-foreground">
                    {t(entry.match === 'context' ? 'simple.dict.badgeContext' : 'simple.dict.badgeAlways')}
                  </span>
                </div>
                {entry.aliases.length > 0 ? (
                  <div className="mt-1.5 flex flex-wrap gap-1">
                    {entry.aliases.map((alias) => (
                      <span
                        key={alias}
                        className="rounded-md bg-panel px-1.5 py-0.5 text-xs leading-4 text-muted-foreground"
                      >
                        {alias}
                      </span>
                    ))}
                  </div>
                ) : (
                  <p className="mt-1 text-2xs leading-4 text-muted-foreground">
                    {t('simple.dict.noAliases')}
                  </p>
                )}
              </div>

              <div className="flex shrink-0 items-center gap-0.5">
                <IconButton
                  label={t('simple.dict.editAria', { term: entry.term })}
                  size="sm"
                  onClick={() => openEdit(entry)}
                >
                  <Pencil className="h-3.5 w-3.5" aria-hidden />
                </IconButton>
                <IconButton
                  label={t('simple.dict.deleteAria', { term: entry.term })}
                  size="sm"
                  tone="danger"
                  onClick={() => { void handleDelete(entry.id) }}
                >
                  <Trash2 className="h-3.5 w-3.5" aria-hidden />
                </IconButton>
              </div>
            </div>
          ))}
        </CardGroup>
      )}
    </div>
  )
}
