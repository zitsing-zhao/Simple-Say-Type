import { Fragment, useEffect, useState, type KeyboardEvent } from 'react'
import { ArrowRight, Pencil, Plus, X } from 'lucide-react'
import { Button } from '@/components/ui/button'
import { IconButton } from '@/components/ui/icon-button'
import { Input } from '@/components/ui/input'
import { useT } from '@/i18n/useT'
import { parseVocabulary, VOCABULARY_KEY, type VocabularyEntry } from '@/services/polish'
import { refreshRecorderSettings } from '@/services/recorder'
import { getSetting, setSetting } from '@/services/store'
import {
  describeRemoval,
  mergeAliases,
  removedIndex,
  removeVocabularyEntry,
  restoreVocabularyEntry,
  upsertVocabularyEntry,
  validateVocabularyDraft,
  type RemovedEntry,
  type VocabularyValidationError,
} from './dictionaryModel'
import { CardGroup, Message, PageHeading, SectionLabel } from './SettingPrimitives'

interface EditorState {
  editingId: string | null
  term: string
  aliases: string[]
  aliasInput: string
  match: 'always' | 'context'
  error: VocabularyValidationError | null
}

const UNDO_MS = 8000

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
  const [removed, setRemoved] = useState<RemovedEntry | null>(null)

  useEffect(() => {
    let active = true
    void getSetting<unknown>(VOCABULARY_KEY, []).then((raw) => {
      if (!active) return
      setEntries(parseVocabulary(raw))
      setLoaded(true)
    })
    return () => { active = false }
  }, [])

  useEffect(() => {
    if (!removed) return
    const timer = window.setTimeout(() => setRemoved(null), UNDO_MS)
    return () => window.clearTimeout(timer)
  }, [removed])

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
    // The same term is back, so there is nothing left to undo.
    if (removed && !validateVocabularyDraft(removed.entry, next).ok) setRemoved(null)
    await saveEntries(next)
  }

  const handleDelete = async (id: string) => {
    if (editor?.editingId === id) setEditor(null)
    const next = removeVocabularyEntry(entries, id)
    setRemoved(describeRemoval(entries, id))
    await saveEntries(next)
  }

  const handleUndo = async () => {
    if (!removed) return
    setRemoved(null)
    await saveEntries(restoreVocabularyEntry(entries, removed))
  }

  const countLabel = entries.length === 1
    ? t('simple.dict.countOne')
    : t('simple.dict.count', { count: entries.length })

  const errorText = editor?.error === 'empty_term'
    ? t('simple.dict.errorEmptyTerm')
    : editor?.error === 'duplicate_term'
      ? t('simple.dict.errorDuplicateTerm')
      : ''

  // A plain element, not a component: a component made here would lose the focus at every key.
  const form = editor && (
    <div className="simple-dict-editor">
      <h2>{t(editor.editingId ? 'simple.dict.formEditTitle' : 'simple.dict.formAddTitle')}</h2>

      <div className="simple-field">
        <label htmlFor="dict-term">{t('simple.dict.termLabel')}</label>
        <Input
          id="dict-term"
          autoFocus
          value={editor.term}
          aria-invalid={Boolean(errorText)}
          placeholder={t('simple.dict.termPlaceholder')}
          onChange={(e) => setEditor({ ...editor, term: e.target.value, error: null })}
          onKeyDown={(e) => { if (e.key === 'Enter') void handleSubmit() }}
        />
        {errorText && <Message>{errorText}</Message>}
      </div>

      <div className="simple-field">
        <label htmlFor="dict-aliases">{t('simple.dict.aliasesLabel')}</label>
        {editor.aliases.length > 0 && (
          <div className="simple-aliases">
            {editor.aliases.map((alias) => (
              <span key={alias} className="simple-alias">
                {alias}
                <button type="button" onClick={() => removeAlias(alias)} aria-label={t('simple.dict.removeAliasAria', { alias })}>
                  <X size={14} aria-hidden />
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
        />
      </div>

      <div className="simple-field" role="radiogroup" aria-labelledby="dict-match-label">
        <p id="dict-match-label">{t('simple.dict.matchLabel')}</p>
        {([
          ['always', t('simple.dict.matchAlways')],
          ['context', t('simple.dict.matchContext')],
        ] as const).map(([value, title]) => (
          <label key={value} className="simple-match-choice">
            <input type="radio" name="dictionary-match" checked={editor.match === value}
              onChange={() => setEditor({ ...editor, match: value })} />
            {title}
          </label>
        ))}
      </div>

      <div className="simple-actions">
        {editor.editingId && (
          <Button variant="outline" className="simple-apart" onClick={() => { void handleDelete(editor.editingId!) }}>
            {t('simple.dict.remove')}
          </Button>
        )}
        <Button variant="ghost" onClick={() => setEditor(null)}>{t('simple.dict.cancel')}</Button>
        <Button onClick={() => { void handleSubmit() }}>{t('simple.dict.save')}</Button>
      </div>
    </div>
  )

  const addButton = (
    <Button onClick={openAdd}>
      <Plus size={14} aria-hidden />
      {t('simple.dict.add')}
    </Button>
  )

  // Where the term was, so it is seen without looking for it.
  const undoRow = removed && (
    <div key="undo" className="simple-row" role="status">
      <p>{t('simple.dict.removed', { term: removed.entry.term })}</p>
      <Button autoFocus variant="outline" onClick={() => { void handleUndo() }}>{t('simple.dict.undo')}</Button>
    </div>
  )

  const rows = entries.map((entry) => editor?.editingId === entry.id ? <Fragment key={entry.id}>{form}</Fragment> : (
    <div key={entry.id} className="simple-row">
      <div className="min-w-0">
        <b>{entry.term}</b>
        {entry.aliases.length > 0 && (
          <p className="simple-heard">
            {t('simple.dict.heard', { aliases: entry.aliases.join(', ') })}
            {t(entry.match === 'context' ? 'simple.dict.heardContext' : 'simple.dict.matchAlways')}
          </p>
        )}
      </div>
      <IconButton
        label={t('simple.dict.editAria', { term: entry.term })}
        size="md"
        className="simple-row-icon"
        onClick={() => openEdit(entry)}
      >
        <Pencil aria-hidden />
      </IconButton>
    </div>
  ))
  if (removed) rows.splice(removedIndex(entries, removed), 0, undoRow!)

  return (
    <>
      <PageHeading>{t('simple.tab.dictionary')}</PageHeading>
      {loaded && entries.length > 0 && (
        <div className="simple-dict-toolbar">
          <SectionLabel>{countLabel}</SectionLabel>
          {!editor && addButton}
        </div>
      )}

      {editor && !editor.editingId && <CardGroup>{form}</CardGroup>}

      {rows.length > 0 && <CardGroup divided>{rows}</CardGroup>}

      {loaded && entries.length === 0 && !editor && (
        <CardGroup className="simple-dict-empty">
          <p>{t('simple.dict.emptyNote')}</p>
          <p className="simple-dict-example" aria-label="For example, replace Cloud with Claude">
            Cloud<ArrowRight size={16} aria-hidden /><b>Claude</b>
          </p>
          {addButton}
        </CardGroup>
      )}
    </>
  )
}
