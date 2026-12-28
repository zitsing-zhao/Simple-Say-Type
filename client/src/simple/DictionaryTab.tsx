import { useEffect, useState, type KeyboardEvent } from 'react'
import { ArrowRight, Pencil, Plus, Trash2, X } from 'lucide-react'
import { Button } from '@/components/ui/button'
import { IconButton } from '@/components/ui/icon-button'
import { Input } from '@/components/ui/input'
import { useT } from '@/i18n/useT'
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
import { CardGroup, PageHeading } from './SettingPrimitives'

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
    <>
      <PageHeading aside={entries.length > 0 && <span className="simple-count">{countLabel}</span>}>
        {t('simple.tab.dictionary')}
      </PageHeading>
      {loaded && entries.length > 0 && !editor && (
        <div className="simple-dict-toolbar">
          <Button className="simple-primary" size="sm" onClick={openAdd}>
            <Plus className="h-3.5 w-3.5" aria-hidden />
            {t('simple.dict.add')}
          </Button>
        </div>
      )}

      {editor && (
        <CardGroup className="simple-dict-editor space-y-3.5">
          <h2 className="text-sm font-semibold leading-5 text-foreground">
            {t(editor.editingId ? 'simple.dict.formEditTitle' : 'simple.dict.formAddTitle')}
          </h2>

          <div className="space-y-1.5">
            <label htmlFor="dict-term" className="simple-field-label">
              {t('simple.dict.termLabel')}
            </label>
            <Input
              id="dict-term"
              autoFocus
              value={editor.term}
              aria-invalid={Boolean(errorText)}
              aria-describedby={errorText ? 'dict-term-error' : undefined}
              placeholder={t('simple.dict.termPlaceholder')}
              onChange={(e) => setEditor({ ...editor, term: e.target.value, error: null })}
              onKeyDown={(e) => { if (e.key === 'Enter') void handleSubmit() }}
            />
            {errorText && (
              <p id="dict-term-error" className="text-xs leading-4 text-destructive-strong" role="alert">
                {errorText}
              </p>
            )}
          </div>

          <div className="space-y-1.5">
            <label htmlFor="dict-aliases" className="simple-field-label">
              {t('simple.dict.aliasesLabel')}
            </label>
            {editor.aliases.length > 0 && (
              <div className="flex flex-wrap gap-1.5">
                {editor.aliases.map((alias) => (
                  <span
                    key={alias}
                    className="simple-alias"
                  >
                    <span className="[overflow-wrap:anywhere]">{alias}</span>
                    <button
                      type="button"
                      onClick={() => removeAlias(alias)}
                      aria-label={t('simple.dict.removeAliasAria', { alias })}
                      className="simple-remove-alias"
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
            <div role="radiogroup" aria-labelledby="dict-match-label" className="simple-dict-matches">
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
                  <label key={option.value} className="simple-match-choice">
                    <input type="radio" name="dictionary-match" checked={selected}
                      aria-describedby={`dict-match-${option.value}-note`}
                      onChange={() => setEditor({ ...editor, match: option.value })} />
                    <span className="min-w-0">
                      <span className="block text-xs font-semibold">{option.title}</span>
                      <span id={`dict-match-${option.value}-note`} className="block text-xs text-muted-foreground">
                        {option.desc}
                      </span>
                    </span>
                  </label>
                )
              })}
            </div>
          </div>

          <div className="flex items-center justify-end gap-2 pt-1">
            <Button variant="ghost" size="sm" onClick={() => setEditor(null)}>
              {t('simple.dict.cancel')}
            </Button>
            <Button className="simple-primary" size="sm" onClick={() => { void handleSubmit() }}>
              {t('simple.dict.save')}
            </Button>
          </div>
        </CardGroup>
      )}

      {loaded && entries.length === 0 && !editor && (
        <div className="simple-dict-empty">
          <div className="simple-dict-example" aria-label="For example, replace Cloud with Claude">
            <span>Cloud</span><ArrowRight size={17} aria-hidden /><strong>Claude</strong>
          </div>
          <h2>{t('simple.dict.emptyTitle')}</h2>
          <p>{t('simple.dict.emptyNote')}</p>
          <Button className="simple-primary mt-4" size="sm" onClick={openAdd}>
            <Plus className="h-3.5 w-3.5" aria-hidden />
            {t('simple.dict.add')}
          </Button>
        </div>
      )}

      {entries.length > 0 && (
        <CardGroup divided>
          {entries.map((entry) => (
            <div key={entry.id} className="simple-dict-entry">
              <div className="min-w-0 flex-1">
                <div className="flex flex-wrap items-center gap-2">
                  <span className="text-sm font-semibold leading-5 text-foreground [overflow-wrap:anywhere]">{entry.term}</span>
                  <span className="simple-dict-match-tag">
                    {t(entry.match === 'context' ? 'simple.dict.badgeContext' : 'simple.dict.badgeAlways')}
                  </span>
                </div>
                {entry.aliases.length > 0 ? (
                  <div className="mt-1.5 flex flex-wrap gap-1">
                    {entry.aliases.map((alias) => (
                      <span
                        key={alias}
                        className="simple-alias [overflow-wrap:anywhere]"
                      >
                        {alias}
                      </span>
                    ))}
                  </div>
                ) : (
                  <p className="mt-1 text-xs leading-4 text-muted-foreground">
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
    </>
  )
}
