import { useState } from 'react'
import { Mic } from 'lucide-react'
import { Button } from '@/components/ui/button'
import { Kbd } from '@/components/ui/kbd'
import { useT } from '@/i18n/useT'
import type { FirstRun } from './firstRun'
import { ReadyIcon } from './SettingPrimitives'

/** Takes the place of the status block until the first dictation has worked. */
export function FirstRunCard({ firstRun, dictateKey, onAddKey }: {
  firstRun: FirstRun
  dictateKey: string
  onAddKey: () => void
}) {
  const t = useT()
  const { step, send, dictated } = firstRun
  const [words, setWords] = useState('')
  // Still there after it worked, because the words in it are the proof.
  const [box] = useState(step === 'try')
  const trying = step === 'try'

  return (
    <section className="simple-status" data-state="ready">
      {trying ? <Mic size={20} aria-hidden /> : <ReadyIcon />}
      <div>
        <h2 id="first-run-title" role="status">{t(trying ? 'simple.firstRun.tryTitle' : 'simple.firstRun.worksTitle')}</h2>
        {trying && (
          <p id="first-run-how">Click the box, then tap or hold <Kbd size="text">{dictateKey}</Kbd> and speak.</p>
        )}
        {box && (
          <textarea
            autoFocus
            value={words}
            aria-labelledby="first-run-title"
            aria-describedby={trying ? 'first-run-how' : undefined}
            onChange={(event) => {
              setWords(event.target.value)
              // Dictated text is pasted. Typing proves nothing.
              if ((event.nativeEvent as InputEvent).inputType === 'insertFromPaste') dictated()
            }}
          />
        )}
        {step === 'key' && <p>{t('simple.firstRun.keyNote')}</p>}
        <div className="simple-actions">
          {step === 'key' ? (
            <>
              <Button variant="ghost" onClick={() => send({ type: 'close' })}>{t('simple.firstRun.notNow')}</Button>
              <Button onClick={onAddKey}>{t('simple.firstRun.addKey')}</Button>
            </>
          ) : (
            <Button variant="outline" onClick={() => send({ type: 'close' })}>
              {t(trying ? 'simple.firstRun.skip' : 'simple.firstRun.done')}
            </Button>
          )}
        </div>
      </div>
    </section>
  )
}
