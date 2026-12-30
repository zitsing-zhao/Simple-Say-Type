import { describe, expect, it } from 'vitest'
import { nextFirstRunStep, parseFirstRunStep, storedFirstRunStep, type FirstRunEvent, type FirstRunStep } from './firstRun'

const run = (step: FirstRunStep, ...events: FirstRunEvent[]) => events.reduce(nextFirstRunStep, step)

describe('first run', () => {
  it('goes from the download to the try box to the key', () => {
    expect(run('', { type: 'download' }, { type: 'ready' })).toBe('try')
    expect(run('try', { type: 'dictated', keySaved: false })).toBe('key')
    expect(run('key', { type: 'keySaved' })).toBe('done')
  })

  it('is over at once for somebody whose speech model is already there, also after a later download', () => {
    expect(run('', { type: 'ready' })).toBe('done')
    expect(run('done', { type: 'download' }, { type: 'ready' }, { type: 'dictated', keySaved: false })).toBe('done')
  })

  it('never asks for a key before a dictation has worked', () => {
    expect(run('try', { type: 'ready' })).toBe('try')
    expect(run('try', { type: 'keySaved' })).toBe('try')
    expect(run('try', { type: 'close' })).toBe('done')
  })

  it('does not ask for a key that is saved already', () => {
    expect(run('try', { type: 'dictated', keySaved: true })).toBe('works')
    expect(storedFirstRunStep('works')).toBe('done')
  })

  it('treats an unknown stored value as undecided', () => {
    expect(parseFirstRunStep(undefined)).toBe('')
    expect(parseFirstRunStep('works')).toBe('')
    expect(parseFirstRunStep('key')).toBe('key')
  })
})
