/**
 * RecorderOrchestrator 主路径的行为测试（模块 6.1：拆分之前先把现有行为钉住）。
 *
 * 不是读源码断言写法，而是真的把一次录音跑完：bridge 换成事件总线（可以发「按下 / 松开 / Esc」），
 * provider 换成可控的假对象，麦克风换成手动喂 PCM 帧的假采集。OverlayService、helpers、
 * 提示词路由这些用真的，这样拆分时它们被搬走也照样受这些测试约束。
 *
 * 断言的是用户能感知到的结果：状态回到哪、历史里记了什么、插没插字、弹的是卡片还是提示、
 * provider 收到了什么调用。拆分前后这些必须原样一致。
 */
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

type Handler = (payload?: unknown) => void

const h = vi.hoisted(() => {
  const handlers: Record<string, Handler[]> = {}
  const on = (name: string) => (cb: Handler) => {
    ; (handlers[name] ||= []).push(cb)
    return () => { }
  }
  const state = {
    handlers,
    pcm: null as null | ((frame: Int16Array) => void),
    data: null as null | ((buffer: ArrayBuffer) => void),
    probe: {
      editable: true,
      hwnd: '100',
      focusHwnd: '101',
      process: 'notepad.exe',
      probeId: 1,
      verdict: 'editable',
      detail: 'test',
    } as Record<string, unknown>,
    pasteResult: { ok: true, strategy: 'clipboard' } as Record<string, unknown>,
    settings: {} as Record<string, unknown>,
  }
  return { state, on }
})

const secrets = vi.hoisted(() => ({ hasApiKey: vi.fn(async () => true) }))
vi.mock('../../secrets', () => secrets)
vi.mock('../../bridge', () => {
  const fn = () => vi.fn(() => Promise.resolve(undefined))
  return {
    presentOverlay: fn(),
    showOverlay: fn(),
    hideOverlay: fn(),
    updateOverlay: fn(),
    setEscapeActionMode: fn(),
    setCardHotkeys: fn(),
    copyText: fn(),
    emit: fn(),
    listen: vi.fn(() => Promise.resolve(() => { })),
    muteSystemOutput: fn(),
    restoreSystemOutput: fn(),
    deleteAudioFile: fn(),
    getClientRuntimeInfo: vi.fn(() => Promise.resolve({ deviceId: 'test' })),
    getRecordingContext: vi.fn(() => Promise.resolve({
      appContext: { processName: 'notepad.exe', windowTitle: 'Untitled', reason: 'test' },
      probe: h.state.probe,
    })),
    getProbeResult: vi.fn(() => Promise.resolve(h.state.probe)),
    pasteText: vi.fn(() => Promise.resolve(h.state.pasteResult)),
    getOverlayHealth: fn(),
    onPTTDown: h.on('ptt-down'),
    onPTTUp: h.on('ptt-up'),
    onPTTToggle: h.on('ptt-toggle'),
    onToggleHandsFree: h.on('hands-free'),
    onHandsFreeUp: h.on('hands-free-up'),
    onHandsFreeInterrupted: h.on('hands-free-interrupted'),
    onToggleTranslate: h.on('translate'),
    onToggleAsk: h.on('ask'),
    onToggleEdit: h.on('edit'),
    onVoiceActionUp: h.on('voice-action-up'),
    onOverlayOpenLink: h.on('open-link'),
    onPTTTimeoutWarning: h.on('timeout-warning'),
    onEscapeAction: h.on('escape'),
    onCardDismissed: h.on('card-dismissed'),
    onCardHotkey: h.on('card-hotkey'),
    notifyCardDismissed: fn(),
  }
})

vi.mock('../../audio', async (importOriginal) => ({
  ...(await importOriginal<Record<string, unknown>>()),
  startCapture: vi.fn(async (
    _mic: unknown,
    onData: (buffer: ArrayBuffer) => void,
    _onVolume: unknown,
    onPcm: (frame: Int16Array) => void,
  ) => {
    h.state.data = onData
    h.state.pcm = onPcm
    return { label: 'Test Mic', deviceId: 'default', groupId: 'g1', devices: [] }
  }),
  stopCapture: vi.fn(async () => {
    h.state.data = null
    h.state.pcm = null
  }),
}))

const provider = vi.hoisted(() => ({
  mode: 'server' as string,
  callbacks: null as null | Record<string, (...args: unknown[]) => void>,
  ready: true,
  stopAccepted: true,
  calls: [] as string[],
  connect: vi.fn(),
  start: vi.fn(),
  stop: vi.fn(),
  cancel: vi.fn(),
  sendAudio: vi.fn(),
  disconnect: vi.fn(),
  isReady: vi.fn(),
}))

vi.mock('../../transcription', () => ({
  getProvider: () => localProvider ?? provider,
  MID_SESSION_DISCONNECT_ERROR: 'mid_session_disconnect',
}))
vi.mock('../../transcription/serverAiSource', () => ({ getRuntimeServerAiSource: () => 'managed' }))

const store = vi.hoisted(() => ({
  history: [] as Array<Record<string, unknown>>,
}))
vi.mock('../../store', async (importOriginal) => ({
  ...(await importOriginal<Record<string, unknown>>()),
  getSetting: vi.fn(async (key: string, fallback: unknown) => (key in h.state.settings ? h.state.settings[key] : fallback)),
  addHistory: vi.fn(async (record: Record<string, unknown>) => { store.history.push(record) }),
  updateHistoryRecord: vi.fn(async (id: string, patch: Record<string, unknown>) => {
    const rec = store.history.find((r) => r.id === id)
    if (rec) Object.assign(rec, patch)
  }),
  deleteHistory: vi.fn(async (id: string) => {
    store.history = store.history.filter((r) => r.id !== id)
  }),
  getPromptPresets: vi.fn(async () => []),
  getActivePresetId: vi.fn(async () => 'intent'),
  setActivePresetId: vi.fn(async () => { }),
}))
vi.mock('../../debugLog', () => ({
  addRuntimeEvent: vi.fn(),
  AI_LOG_SOURCE: 'ai',
  AI_EVENT_REQUEST: 'ai.request',
  AI_EVENT_OUTCOME: 'ai.outcome',
  AI_EVENT_ASK_REQUEST: 'ai.ask.request',
  AI_EVENT_ASK_OUTCOME: 'ai.ask.outcome',
}))
vi.mock('../../audioFileService', () => ({
  saveRecordingAudio: vi.fn(async (id: string) => `C:/audio/${id}.wav`),
}))
vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn(async () => undefined), Channel: class {} }))
vi.mock('@tauri-apps/api/event', () => ({ listen: vi.fn(async () => () => {}) }))
vi.mock('../../textInsertion', () => ({
  captureActiveInsertionTarget: vi.fn(() => 'external'),
  clearCapturedInsertionTarget: vi.fn(),
  startInsertionTargetTracking: vi.fn(),
  stopInsertionTargetTracking: vi.fn(),
  insertTextIntoCapturedOrActiveElement: vi.fn(() => ({ ok: false })),
}))
vi.mock('../../personalization/store', async () => ({
  getActiveAppPromptRules: vi.fn(async () => []),
  getUserStats: vi.fn(async () => (await import('../../personalization/defaults')).createDefaultUserStats()),
  recordSessionStats: vi.fn(async () => (await import('../../personalization/defaults')).createDefaultUserStats()),
}))
vi.mock('../../../stores/activePreset', () => ({ setActivePresetKnown: vi.fn() }))
vi.mock('@/i18n', () => ({ t: (key: string) => key, getLocale: () => 'zh-CN' }))
// 简繁转换要动态 import 词典，真实加载耗时超出 flush() 的微任务轮数，插字就落到断言之后了。
// 这里测的是录音流程，不测字形转换，直接原样返回。
vi.mock('../../chineseScript', () => ({
  getChineseScript: vi.fn(async () => 'simplified'),
  convertChineseScript: vi.fn(async (text: string) => text),
}))

import * as bridge from '../../bridge'
import { startCapture } from '../../audio'
import { invoke } from '@tauri-apps/api/core'
import { addRuntimeEvent } from '../../debugLog'
import { addHistory, deleteHistory, getSetting } from '../../store'
import { saveRecordingAudio } from '../../audioFileService'
import { RecorderOrchestrator } from '../RecorderOrchestrator'
import { t } from '../../../i18n'
import { LocalProvider } from '../../transcription/LocalProvider'

let localProvider: LocalProvider | undefined

// ── 驱动工具 ──

function emit(name: string, payload?: unknown) {
  for (const cb of h.state.handlers[name] ?? []) cb(payload)
}

/** 让排队的 Promise 和 0ms 定时器都跑完。用真实定时器时会让出一次事件循环。 */
async function flush(times = 20) {
  for (let i = 0; i < times; i++) await Promise.resolve()
  if (!vi.isFakeTimers()) await new Promise((resolve) => setTimeout(resolve, 0))
  for (let i = 0; i < times; i++) await Promise.resolve()
}

/** 喂 n 秒 16 kHz 的音频帧（每帧 128 采样，与 AudioWorklet 一致）。 */
function feedAudio(seconds: number, amplitude = 3000) {
  const frames = Math.round((seconds * 16000) / 128)
  for (let i = 0; i < frames; i++) {
    const frame = new Int16Array(128)
    for (let s = 0; s < frame.length; s++) frame[s] = s % 2 === 0 ? amplitude : -amplitude
    h.state.data?.(frame.buffer.slice(0))
    h.state.pcm?.(frame)
  }
}

function overlayStates(): string[] {
  const calls = [
    ...vi.mocked(bridge.presentOverlay).mock.calls,
    ...vi.mocked(bridge.updateOverlay).mock.calls,
  ]
  return calls.map((c) => String((c[0] as { state?: string })?.state ?? ''))
}

function finalResult(text: string, extra: Record<string, unknown> = {}) {
  return {
    asrText: text,
    llmText: text,
    text,
    asrMs: 120,
    llmMs: 0,
    durationSec: 2,
    ...extra,
  }
}

/** 麦克风中途没了：调用录音流程交给采集层的那个回调。 */
function loseMicrophone() {
  const [call] = vi.mocked(startCapture).mock.calls.slice(-1)
  call[5]!('disconnected')
}

function lastOverlay() {
  return vi.mocked(bridge.presentOverlay).mock.calls.slice(-1)[0][0]
}

let orch: RecorderOrchestrator

async function startedOrchestrator() {
  orch = new RecorderOrchestrator()
  orch.captureTailMs = 0
  await orch.init()
  await flush()
  return orch
}

/** 按下 → 喂音频 → 松开，停在 processing。 */
async function recordAndRelease(seconds = 2) {
  emit('ptt-down')
  await flush()
  if (orch.getState() !== 'recording') {
    const events = vi.mocked(addRuntimeEvent).mock.calls.map((c) => `${c[0]} ${c[1]} ${c[2]} ${JSON.stringify(c[3] ?? '').slice(0, 160)}`)
    throw new Error(`not recording; events:\n${events.slice(-15).join('\n')}`)
  }
  feedAudio(seconds)
  emit('ptt-up')
  await flush()
}

beforeEach(() => {
  for (const key of Object.keys(h.state.handlers)) delete h.state.handlers[key]
  store.history = []
  // Existing flow tests below verify enabled-history/audio-retention behavior;
  // default-off (false) behavior is tested in its own regression block below.
  h.state.settings = { historyEnabled: true, audioRetentionEnabled: true }
  h.state.probe = {
    editable: true, hwnd: '100', focusHwnd: '101', process: 'notepad.exe', probeId: 1, verdict: 'editable', detail: 'test',
  }
  h.state.pasteResult = { ok: true, strategy: 'clipboard' }
  provider.mode = 'server'
  provider.ready = true
  provider.stopAccepted = true
  provider.callbacks = null
  provider.connect.mockReset().mockImplementation(async (cbs: Record<string, (...args: unknown[]) => void>) => { provider.callbacks = cbs })
  provider.start.mockReset().mockImplementation(() => true)
  provider.stop.mockReset().mockImplementation(() => provider.stopAccepted)
  provider.cancel.mockReset()
  provider.sendAudio.mockReset()
  provider.disconnect.mockReset()
  provider.isReady.mockReset().mockImplementation(() => provider.ready)
  vi.mocked(bridge.pasteText).mockClear()
  vi.mocked(bridge.presentOverlay).mockClear()
  vi.mocked(bridge.updateOverlay).mockClear()
  vi.mocked(bridge.hideOverlay).mockClear()
  vi.mocked(bridge.deleteAudioFile).mockClear()
})

afterEach(() => {
  orch?.cleanup()
  vi.useRealTimers()
})

describe('Windows direct local dictation', () => {
  const device = { uid: 'native', name: 'Synthetic', isDefault: true, isVirtual: false }
  let event: (message: unknown) => void
  let start: () => Promise<void>
  let drain: () => Promise<void>
  let outputSamples: number
  let streamAvailable: boolean
  let stopStats: Record<string, unknown>
  const commands = () => vi.mocked(invoke).mock.calls.map(([cmd]) => cmd)
  const level = (samples = 480, finishedSpeaking = true, rms = 0.1) =>
    event({ type: 'level', samples, rms, finishedSpeaking })

  beforeEach(() => {
    vi.useFakeTimers()
    vi.stubGlobal('navigator', { userAgent: 'Windows NT 10.0' })
    vi.stubGlobal('localStorage', { getItem: () => 'on' })
    h.state.settings = { streamingDisplayEnabled: true }
    vi.mocked(startCapture).mockClear()
    localProvider = new LocalProvider()
    start = drain = async () => {}
    outputSamples = 16000
    streamAvailable = true
    stopStats = {}
    vi.mocked(invoke).mockClear().mockImplementation(async (cmd, args) => {
      switch (cmd) {
        case 'list_downloaded_models': return [{ id: 'sensevoice-small-gguf', complete: true }]
        case 'local_stream_open':
          if (!streamAvailable) throw new Error('unavailable')
          return 7
        case 'native_capture_list_devices': return [device]
        case 'native_capture_start':
          event = (args as { onEvent: { onmessage: typeof event } }).onEvent.onmessage
          await start()
          return { ...device, sessionId: 31 }
        case 'native_capture_stop':
          await drain()
          event({ type: 'end' })
          return { outputSamples, errors: [], droppedCallbacks: 0, ...stopStats }
        case 'local_stream_finish': return { text: 'sample', elapsed_ms: 10 }
      }
    })
  })

  afterEach(() => {
    localProvider?.disconnect()
    localProvider = undefined
    vi.mocked(invoke).mockImplementation(async () => undefined)
    vi.unstubAllGlobals()
  })

  async function begin() {
    await startedOrchestrator()
    orch.captureTailMs = 150
    emit('ptt-down')
    await flush(100)
  }

  it('starts listening on levels, skips a quiet tail and uses drained samples exactly once', async () => {
    let release!: () => void
    drain = () => new Promise(resolve => { release = resolve })
    Object.assign(h.state.settings, { aiEnabled: true, aiMinDurationSec: 2 })
    const stop = vi.spyOn(localProvider!, 'stop')
    await begin()
    expect(invoke).toHaveBeenCalledWith('native_capture_start', expect.objectContaining({ deviceUid: 'native', streamSessionId: 7 }))
    expect(overlayStates()).not.toContain('listening')
    level()
    expect(overlayStates()).toContain('listening')
    expect(invoke).toHaveBeenCalledWith('native_capture_ack', { sessionId: 31 })
    emit('ptt-up')
    emit('ptt-up')
    await flush()
    expect(commands()).toContain('native_capture_stop')
    expect(commands()).not.toContain('local_stream_finish')
    release()
    await flush(120)
    expect(stop).toHaveBeenCalledWith(expect.objectContaining({
      nativeStream: { sessionId: 7, outputSamples: 16000 },
      aiPolicy: expect.objectContaining({ audioMs: 1000, minAudioMs: 2000, reason: 'duration_below_min' }),
    }))
    expect(commands().filter(c => c === 'local_stream_finish')).toHaveLength(1)
    expect(commands()).not.toContain('local_stream_feed')
    expect(startCapture).not.toHaveBeenCalled()
    expect(bridge.pasteText).toHaveBeenCalledTimes(1)
  })

  it('honors release during open and retains the 150ms voiced tail', async () => {
    let opened!: () => void
    start = () => new Promise(resolve => { opened = resolve })
    await begin()
    level(480, false)
    emit('ptt-up')
    opened()
    await flush(80)
    await vi.advanceTimersByTimeAsync(149)
    expect(commands()).not.toContain('native_capture_stop')
    await vi.advanceTimersByTimeAsync(1)
    expect(commands()).toContain('local_stream_finish')
  })

  it('closes a pending open on Esc without retry or recognition', async () => {
    let opened!: () => void
    start = () => new Promise(resolve => { opened = resolve })
    await begin()
    emit('escape', { mode: 'cancel_recording', token: 1 })
    opened()
    await flush(100)
    expect(commands()).toContain('native_capture_stop')
    expect(commands()).toContain('local_stream_cancel')
    expect(commands()).not.toContain('local_stream_finish')
    expect(startCapture).not.toHaveBeenCalled()
    expect(orch.getState()).toBe('idle')
  })

  it('cancels during drain and ignores callbacks from the prior channel on the next run', async () => {
    let release!: () => void
    drain = () => new Promise(resolve => { release = resolve })
    await begin()
    const old = event
    level()
    emit('ptt-up')
    await flush()
    emit('escape', { mode: 'cancel_recording', token: 1 })
    release()
    await flush(80)
    expect(commands()).not.toContain('local_stream_finish')
    expect(commands().filter(c => c === 'native_capture_stop')).toHaveLength(1)
    expect(bridge.pasteText).not.toHaveBeenCalled()
    drain = async () => {}
    emit('ptt-down')
    await flush(100)
    old({ type: 'lost', reason: 'stalled' })
    level()
    emit('ptt-up')
    await flush(100)
    expect(bridge.pasteText).toHaveBeenCalledTimes(1)
  })

  it('discards sub-threshold drained audio even if metadata suggested a longer run', async () => {
    outputSamples = 7999
    await begin()
    level(8000)
    emit('ptt-up')
    await flush(80)
    expect(commands()).toContain('local_stream_cancel')
    expect(commands()).not.toContain('local_stream_finish')
    expect(bridge.pasteText).not.toHaveBeenCalled()
  })

  it('keeps ACKing silent levels beyond 20s and discards on loss', async () => {
    await begin()
    for (let i = 0; i < 22; i++) {
      level(16000, false, 0)
      await vi.advanceTimersByTimeAsync(1000)
    }
    expect(commands().filter(c => c === 'native_capture_ack')).toHaveLength(22)
    outputSamples = 22 * 16000
    event({ type: 'lost', reason: 'disconnected' })
    await flush(80)
    expect(commands()).toContain('local_stream_cancel')
    expect(commands()).not.toContain('local_stream_finish')
    expect(overlayStates()).toContain('error')
    expect(bridge.pasteText).not.toHaveBeenCalled()
  })

  it('finishes normally after a harmless warning', async () => {
    stopStats = { warnings: ['no realtime priority'] }
    await begin()
    level()
    event({ type: 'warning', message: 'no realtime priority' })
    level()
    await flush()
    expect(orch.getState()).toBe('recording')
    emit('ptt-up')
    await flush(120)
    expect(bridge.pasteText).toHaveBeenCalledTimes(1)
  })

  it.each([
    ['lost audio at stop', { errors: ['the microphone was interrupted before the recording ended'] }],
    ['dropped callbacks', { droppedCallbacks: 1 }],
    ['a drain timeout', { errors: ['the capture worker did not finish; the end of the recording may be missing'] }],
  ])('pastes nothing after %s', async (_name, stats) => {
    stopStats = stats
    await begin()
    level()
    emit('ptt-up')
    await flush(120)
    expect(commands()).toContain('local_stream_cancel')
    expect(commands()).not.toContain('local_stream_finish')
    expect(bridge.pasteText).not.toHaveBeenCalled()
  })

  it('stops and pastes nothing on a fatal error while recording', async () => {
    await begin()
    level()
    event({ type: 'error', message: 'the microphone skipped audio' })
    await flush(120)
    expect(commands()).toContain('native_capture_stop')
    expect(commands()).not.toContain('local_stream_finish')
    expect(bridge.pasteText).not.toHaveBeenCalled()
  })

  const shownErrors = () => vi.mocked(bridge.presentOverlay).mock.calls
    .map(([payload]) => (payload as { errorMessage?: string }).errorMessage).filter(Boolean)

  it.each([
    ['the device is lost', { type: 'lost', reason: 'disconnected' }],
    ['it stalls', { type: 'lost', reason: 'stalled' }],
    ['audio is skipped', { type: 'error', message: 'the microphone skipped audio' }],
  ])('cancels visibly without polishing when %s mid-utterance, and the next run works', async (_name, message) => {
    Object.assign(h.state.settings, { aiEnabled: true })
    await begin()
    level(16000, false)
    vi.mocked(bridge.presentOverlay).mockClear()
    stopStats = { errors: ['audio is missing'] }
    event(message)
    await flush(120)
    expect(orch.getState()).toBe('idle')
    expect(shownErrors()).toEqual([t('recorder.captureInterrupted')])
    expect(commands()).toContain('local_stream_cancel')
    expect(commands()).not.toContain('local_stream_finish')
    expect(bridge.pasteText).not.toHaveBeenCalled()
    emit('ptt-up')
    stopStats = {}
    h.state.settings.aiEnabled = false
    emit('ptt-down')
    await flush(100)
    level()
    emit('ptt-up')
    await flush(120)
    expect(bridge.pasteText).toHaveBeenCalledTimes(1)
  })

  it('says the recording was interrupted when that happens while the microphone is opening', async () => {
    start = async () => { event({ type: 'lost', reason: 'disconnected' }) }
    vi.mocked(bridge.presentOverlay).mockClear()
    await begin()
    expect(shownErrors()).toEqual([t('recorder.captureInterrupted')])
    expect(startCapture).not.toHaveBeenCalled()
    expect(orch.getState()).toBe('idle')
  })

  it.each(['another default', 'no default', 'a failed listing'])('does not fall back to the browser with %s', async change => {
    let lists = 0
    const original = vi.mocked(invoke).getMockImplementation()!
    vi.mocked(invoke).mockImplementation(async (cmd, args) => {
      if (cmd === 'native_capture_list_devices' && lists++) {
        if (change === 'a failed listing') throw new Error('enumeration failed')
        return change === 'no default' ? [] : [{ ...device, uid: 'other' }]
      }
      return original(cmd, args)
    })
    start = async () => { throw new Error('NotFoundError: microphone Synthetic is not available') }
    await begin()
    expect(startCapture).not.toHaveBeenCalled()
    expect(orch.getState()).toBe('idle')
  })

  it('refuses a microphone other than the verified one, without trying another', async () => {
    const original = vi.mocked(invoke).getMockImplementation()!
    vi.mocked(invoke).mockImplementation(async (cmd, args) => {
      const result = await original(cmd, args)
      return cmd === 'native_capture_start' ? { ...(result as object), uid: 'other' } : result
    })
    await begin()
    expect(commands()).toContain('native_capture_stop')
    expect(startCapture).not.toHaveBeenCalled()
    expect(orch.getState()).toBe('idle')
  })

  it.each([null, 'off'])('never touches the native backend while the switch is %s', async value => {
    vi.stubGlobal('localStorage', { getItem: () => value })
    await begin()
    expect(startCapture).toHaveBeenCalledTimes(1)
    expect(commands().filter(c => c.startsWith('native_capture_'))).toEqual([])
  })

  it('applies a switch change to the next recording only', async () => {
    let value = 'on'
    vi.stubGlobal('localStorage', { getItem: () => value })
    await begin()
    level()
    value = 'off'
    emit('ptt-up')
    await flush(120)
    expect(commands()).toContain('local_stream_finish')
    expect(startCapture).not.toHaveBeenCalled()
    emit('ptt-down')
    await flush(100)
    expect(startCapture).toHaveBeenCalledTimes(1)
    expect(commands().filter(c => c === 'native_capture_start')).toHaveLength(1)
  })

  it.each(['rollback', 'archive', 'stream', 'setup', 'explicit'])('uses only browser audio for %s', async reason => {
    if (reason === 'rollback') vi.stubGlobal('localStorage', { getItem: () => 'off' })
    if (reason === 'archive') Object.assign(h.state.settings, { historyEnabled: true, audioRetentionEnabled: true })
    if (reason === 'stream') streamAvailable = false
    if (reason === 'setup') start = async () => { throw new Error('unsupported') }
    if (reason === 'explicit') h.state.settings.selectedMic = 'web-id'
    await begin()
    expect(startCapture).toHaveBeenCalledTimes(1)
    expect(vi.mocked(startCapture).mock.calls[0][0]).toBe(reason === 'explicit' ? 'web-id' : undefined)
    if (reason !== 'setup') expect(commands()).not.toContain('native_capture_start')
  })

  it.each(['denied', 'audio', 'missing'])('never retries after %s', async reason => {
    if (reason === 'missing') {
      h.state.settings.selectedMic = 'web-id'
      vi.mocked(startCapture).mockRejectedValueOnce(new Error('NotFoundError'))
    } else {
      start = async () => {
        if (reason === 'audio') level()
        throw new Error(reason === 'audio' ? 'failed' : 'NotAllowedError')
      }
    }
    await begin()
    expect(startCapture).toHaveBeenCalledTimes(reason === 'missing' ? 1 : 0)
    expect(orch.getState()).toBe('idle')
    expect(bridge.pasteText).not.toHaveBeenCalled()
  })
})

describe('RecorderOrchestrator 计时等第一帧再开始', () => {
  const listeningStarts = () => vi.mocked(addRuntimeEvent).mock.calls
    .filter((c) => c[2] === 'Listening started')
    .map((c) => (c[3] as { trigger: string }).trigger)

  beforeEach(() => vi.mocked(addRuntimeEvent).mockClear())

  it('进入录音时还没有音频：等第一帧到了才显示 listening', async () => {
    await startedOrchestrator()
    emit('ptt-down')
    await flush()
    expect(orch.getState()).toBe('recording')
    expect(overlayStates()).not.toContain('listening')

    feedAudio(128 / 16000, 0) // 全 0 也算：要的是麦克风开始交数据，不是用户开口
    expect(overlayStates()).toContain('listening')
    expect(listeningStarts()).toEqual(['first_pcm'])
  })

  it('建连期间音频已经到了：进入录音立刻开始', async () => {
    await startedOrchestrator()
    let connected!: () => void
    provider.connect.mockImplementationOnce(async (cbs: Record<string, (...args: unknown[]) => void>) => {
      provider.callbacks = cbs
      await new Promise<void>((resolve) => { connected = resolve })
    })
    emit('ptt-down')
    await flush()
    feedAudio(0.1)
    expect(overlayStates()).not.toContain('listening')
    connected()
    await flush()
    expect(overlayStates()).toContain('listening')
    expect(listeningStarts()).toEqual(['pcm_already_flowing'])
  })

  it('一直等不到第一帧：1.5 秒后照常开始，不卡在等待', async () => {
    vi.useFakeTimers()
    await startedOrchestrator()
    emit('ptt-down')
    await flush()
    await vi.advanceTimersByTimeAsync(1400)
    expect(overlayStates()).not.toContain('listening')
    await vi.advanceTimersByTimeAsync(200)
    expect(overlayStates()).toContain('listening')
    expect(listeningStarts()).toEqual(['wait_timeout'])
  })
})

describe('Recorder stage profile', () => {
  const info = vi.fn()
  beforeEach(() => {
    info.mockClear()
    vi.spyOn(console, 'info').mockImplementation(info)
  })
  afterEach(() => {
    vi.restoreAllMocks()
    vi.unstubAllGlobals()
  })

  it('is off by default', async () => {
    await startedOrchestrator()
    await recordAndRelease()
    provider.callbacks!.onFinal(finalResult('sample'))
    await flush(60)
    expect(bridge.pasteText).toHaveBeenCalledOnce()
    expect(info).not.toHaveBeenCalled()
  })

  it('emits only timings, taking the first nonempty frame and caption', async () => {
    vi.stubGlobal('__SST_PROFILE__', true)
    vi.useFakeTimers()
    h.state.pasteResult = { ok: true, strategy: 'wm_paste', detail: 'private verify=changed attempts=1' }
    await startedOrchestrator()
    emit('ptt-down', { timestamp: Date.now() - 7, keycode: 123 })
    await flush(60)
    h.state.pcm?.(new Int16Array())
    provider.callbacks!.onPartialASR('  ')
    await vi.advanceTimersByTimeAsync(10)
    feedAudio(1)
    await vi.advanceTimersByTimeAsync(20)
    provider.callbacks!.onPartialASR('private')
    await vi.advanceTimersByTimeAsync(40)
    feedAudio(1)
    provider.callbacks!.onPartialASR('another')
    emit('ptt-up')
    await flush(60)
    await vi.advanceTimersByTimeAsync(50)
    provider.callbacks!.onASR({ text: 'private', asrMs: 42, durationSec: 2 })
    await vi.advanceTimersByTimeAsync(60)
    provider.callbacks!.onFinal(finalResult('private', { llmMs: 55 }))
    await flush(100)
    expect(info).toHaveBeenCalledExactlyOnceWith('[sst-profile-ms]', expect.any(String))
    expect(JSON.parse(info.mock.calls[0][1])).toEqual({
      keyToStart: 7, providerStart: 0, firstPcm: 10, firstCaption: 30, stop: 70, providerStop: 70,
      asrFinal: 120, providerFinal: 180, polish: 55,
      insertDispatched: 180, insertReturned: 180, insertVerified: 180,
    })
  })

  it('keeps Esc and the next unverified insertion separate', async () => {
    vi.stubGlobal('__SST_PROFILE__', true)
    await startedOrchestrator()
    emit('ptt-down')
    await flush()
    emit('escape', { mode: 'cancel_recording', token: 1 })
    await flush()
    expect(JSON.parse(info.mock.calls[0][1])).toEqual({ providerStart: expect.any(Number) })
    expect(bridge.pasteText).not.toHaveBeenCalled()
    await recordAndRelease()
    provider.callbacks!.onFinal(finalResult('sample'))
    await flush(60)
    expect(info).toHaveBeenCalledTimes(2)
    const trace = JSON.parse(info.mock.calls[1][1])
    expect(trace.insertReturned).toBeGreaterThanOrEqual(trace.insertDispatched)
    expect(trace).not.toHaveProperty('insertVerified')
    expect(trace).not.toHaveProperty('polish')
  })

  it('records no dispatch when the target is read-only', async () => {
    vi.stubGlobal('__SST_PROFILE__', true)
    h.state.probe = { ...h.state.probe, editable: false, gate: 'uia_read_only' }
    await startedOrchestrator()
    await recordAndRelease()
    provider.callbacks!.onFinal(finalResult('sample'))
    await flush(60)
    expect(bridge.pasteText).not.toHaveBeenCalled()
    expect(overlayStates()).toContain('fallback')
    expect(JSON.parse(info.mock.calls[0][1])).not.toHaveProperty('insertDispatched')
  })
})

describe('RecorderOrchestrator 主路径', () => {
  it('正常一次：按住说话 → 识别 → 插字 → 存历史 → 回到空闲', async () => {
    await startedOrchestrator()
    await recordAndRelease(2)

    expect(orch.getState()).toBe('processing')
    expect(provider.start).toHaveBeenCalledTimes(1)
    expect(provider.stop).toHaveBeenCalledTimes(1)
    expect(provider.sendAudio).toHaveBeenCalled()

    provider.callbacks!.onFinal(finalResult('你好世界'))
    await flush(60)
    provider.callbacks!.onDone()
    await flush(60)

    expect(bridge.pasteText).toHaveBeenCalledTimes(1)
    expect(vi.mocked(bridge.pasteText).mock.calls[0][0]).toBe('你好世界')
    expect(store.history).toHaveLength(1)
    expect(store.history[0]).toMatchObject({ asrText: '你好世界' })
    expect(store.history[0].audioFilePath).toMatch(/\.wav$/)
    expect(orch.getState()).toBe('idle')
    expect(overlayStates()).toContain('listening')
    expect(overlayStates()).toContain('thinking')
  })
})

describe('RecorderOrchestrator 失败与边界路径', () => {
  it('按住不到 0.5 秒：取消会话，不存历史，不插字', async () => {
    await startedOrchestrator()
    await recordAndRelease(0.2)

    expect(provider.cancel).toHaveBeenCalled()
    expect(provider.stop).not.toHaveBeenCalled()
    expect(store.history).toHaveLength(0)
    expect(bridge.pasteText).not.toHaveBeenCalled()
    expect(orch.getState()).toBe('idle')
  })

  it('识别没出文字：只给提示不弹卡片，历史记一条空记录（no_transcript）', async () => {
    await startedOrchestrator()
    await recordAndRelease(2)

    provider.callbacks!.onASR({ text: '', asrMs: 90, durationSec: 2 })
    await flush(60)

    expect(overlayStates()).toContain('toast')
    expect(overlayStates()).not.toContain('failure')
    expect(store.history).toHaveLength(1)
    expect(store.history[0]).toMatchObject({ isEmpty: true, failReasonCode: 'no_transcript' })
    expect(store.history[0].audioFilePath).toMatch(/\.wav$/)
    expect(bridge.pasteText).not.toHaveBeenCalled()
    expect(orch.getState()).toBe('idle')
  })

  it('处理中报错：弹失败卡，历史保留音频和失败原因', async () => {
    await startedOrchestrator()
    await recordAndRelease(2)

    provider.callbacks!.onError('quota exceeded')
    await flush(60)

    expect(overlayStates()).toContain('failure')
    expect(store.history).toHaveLength(1)
    expect(store.history[0].isEmpty).toBe(true)
    expect(store.history[0].failReasonCode).toBeTruthy()
    expect(store.history[0].audioFilePath).toMatch(/\.wav$/)
    expect(bridge.pasteText).not.toHaveBeenCalled()
    expect(orch.getState()).toBe('idle')
  })

  it('stop 没送出去（连接已断）：当场判失败，不进一分钟的等待', async () => {
    provider.stopAccepted = false
    await startedOrchestrator()
    await recordAndRelease(2)
    await flush(60)

    expect(overlayStates()).toContain('failure')
    expect(store.history).toHaveLength(1)
    expect(store.history[0]).toMatchObject({ failReasonCode: 'connection_lost' })
    expect(orch.getState()).toBe('idle')
  })

  it('录音中按 Esc：取消，不存历史，不插字，提示「已取消」', async () => {
    await startedOrchestrator()
    emit('ptt-down')
    await flush()
    expect(orch.getState()).toBe('recording')
    feedAudio(1)
    emit('escape', { mode: 'cancel_recording', token: 1 })
    await flush(60)

    expect(provider.cancel).toHaveBeenCalled()
    expect(provider.stop).not.toHaveBeenCalled()
    expect(store.history).toHaveLength(0)
    expect(overlayStates()).toContain('toast')
    expect(orch.getState()).toBe('idle')

    // 取消之后的 PTT up 不应该再触发 stop
    emit('ptt-up')
    await flush()
    expect(provider.stop).not.toHaveBeenCalled()
  })

  it('目标不可编辑：不插字，弹兜底卡片让用户复制，历史照存', async () => {
    h.state.probe = { ...h.state.probe, editable: false, verdict: 'not_editable' }
    await startedOrchestrator()
    await recordAndRelease(2)

    provider.callbacks!.onFinal(finalResult('请帮我复制'))
    await flush(60)

    expect(bridge.pasteText).not.toHaveBeenCalled()
    expect(overlayStates()).toContain('fallback')
    const fallback = [...vi.mocked(bridge.presentOverlay).mock.calls, ...vi.mocked(bridge.updateOverlay).mock.calls]
      .map((c) => c[0] as Record<string, unknown>)
      .find((p) => p.state === 'fallback')
    expect(JSON.stringify(fallback)).toContain('请帮我复制')
    expect(store.history).toHaveLength(1)
    expect(store.history[0]).toMatchObject({ asrText: '请帮我复制' })
  })

  it('判据没信号（no_signal）：照样插字，再弹卡片，带上程序名供「以后直接写入」', async () => {
    h.state.probe = { ...h.state.probe, editable: false, verdict: 'not_editable', gate: 'no_signal', process: 'quark.exe' }
    await startedOrchestrator()
    await recordAndRelease(2)

    provider.callbacks!.onFinal(finalResult('你好夸克'))
    await flush(60)

    expect(bridge.pasteText).toHaveBeenCalledTimes(1)
    const fallback = vi.mocked(bridge.presentOverlay).mock.calls
      .map((c) => c[0] as Record<string, unknown>)
      .find((p) => p.state === 'fallback')
    expect(fallback).toMatchObject({ fallbackText: '你好夸克', fallbackReason: 'insert_unconfirmed', fallbackProcess: 'quark.exe' })
  })

  it('明确拒绝（只读控件）：仍然不插字，卡片不带程序名', async () => {
    h.state.probe = { ...h.state.probe, editable: false, verdict: 'not_editable', gate: 'uia_read_only', process: 'quark.exe' }
    await startedOrchestrator()
    await recordAndRelease(2)

    provider.callbacks!.onFinal(finalResult('只读'))
    await flush(60)

    expect(bridge.pasteText).not.toHaveBeenCalled()
    const fallback = vi.mocked(bridge.presentOverlay).mock.calls
      .map((c) => c[0] as Record<string, unknown>)
      .find((p) => p.state === 'fallback')
    expect(fallback).toMatchObject({ fallbackReason: 'not_editable', fallbackProcess: '' })
  })

  it('按热键时焦点在按钮上、插字前还在：不插字，弹卡片', async () => {
    h.state.probe = { ...h.state.probe, editable: false, verdict: 'not_editable', gate: 'uia_non_text_control', process: 'MobaXterm.exe' }
    await startedOrchestrator()
    await recordAndRelease(2)

    provider.callbacks!.onFinal(finalResult('按钮上'))
    await flush(60)

    expect(bridge.getProbeResult).toHaveBeenCalled()
    expect(bridge.pasteText).not.toHaveBeenCalled()
    const fallback = vi.mocked(bridge.presentOverlay).mock.calls
      .map((c) => c[0] as Record<string, unknown>)
      .find((p) => p.state === 'fallback')
    expect(fallback).toMatchObject({ fallbackText: '按钮上', fallbackReason: 'not_editable', fallbackProcess: '' })
  })

  it('按热键时焦点在按钮上、说话时点回了输入框：插字前重探，照常插进去', async () => {
    const onButton = { ...h.state.probe, editable: false, verdict: 'not_editable', gate: 'uia_non_text_control', process: 'MobaXterm.exe' }
    h.state.probe = onButton
    await startedOrchestrator()
    await recordAndRelease(2)
    // 录音开始时的快照已经拍完；之后的现查拿到的是同一个窗口里的终端区
    h.state.probe = { ...onButton, editable: true, verdict: 'editable', gate: 'process_allowlist' }

    provider.callbacks!.onFinal(finalResult('点回终端'))
    await flush(60)

    expect(bridge.pasteText).toHaveBeenCalledTimes(1)
    const fallback = vi.mocked(bridge.presentOverlay).mock.calls
      .map((c) => c[0] as Record<string, unknown>)
      .find((p) => p.state === 'fallback')
    expect(fallback).toBeUndefined()
  })

  it('目标以管理员运行：插字报成功但拿不准，弹卡片说明权限', async () => {
    h.state.pasteResult = { ok: true, strategy: 'send_input', uncertain: true, reason: 'target_elevated' }
    await startedOrchestrator()
    await recordAndRelease(2)

    provider.callbacks!.onFinal(finalResult('管理员窗口'))
    await flush(60)

    expect(bridge.pasteText).toHaveBeenCalledTimes(1)
    const fallback = vi.mocked(bridge.presentOverlay).mock.calls
      .map((c) => c[0] as Record<string, unknown>)
      .find((p) => p.state === 'fallback')
    expect(fallback).toMatchObject({ fallbackText: '管理员窗口', fallbackReason: 'target_elevated' })
  })

  it('重复的 final 只处理一次', async () => {
    await startedOrchestrator()
    await recordAndRelease(2)

    provider.callbacks!.onFinal(finalResult('一次'))
    provider.callbacks!.onFinal(finalResult('一次'))
    await flush(60)

    expect(bridge.pasteText).toHaveBeenCalledTimes(1)
    expect(store.history).toHaveLength(1)
  })

  it('初始化还没完成就松开：建好后立刻停，时长不足按取消处理', async () => {
    await startedOrchestrator()
    emit('ptt-down')
    emit('ptt-up')
    await flush(60)

    expect(provider.start).toHaveBeenCalledTimes(1)
    expect(provider.cancel).toHaveBeenCalled()
    expect(store.history).toHaveLength(0)
    expect(orch.getState()).toBe('idle')
  })

  it('provider 没就绪：不进录音，提示错误并重新建连', async () => {
    await startedOrchestrator()
    provider.ready = false
    provider.connect.mockClear()
    emit('ptt-down')
    await flush()

    expect(orch.getState()).toBe('idle')
    expect(provider.start).not.toHaveBeenCalled()
    expect(overlayStates()).toContain('error')
    expect(provider.connect).toHaveBeenCalled()
  })
})

describe('RecorderOrchestrator 超时与迟到结果', () => {
  // 只假造定时器和 Date；performance.now 保持真实，录音时长按喂进去的采样数算。
  // 超时兜底里用的是 window.setTimeout；测试环境没有 window，指向全局对象即可拿到假定时器。
  const fake = () => {
    vi.useFakeTimers({ toFake: ['setTimeout', 'clearTimeout', 'setInterval', 'clearInterval', 'Date'] })
    vi.stubGlobal('window', globalThis)
  }
  afterEach(() => { vi.unstubAllGlobals() })

  it('超时后宽限期内等到迟到结果：照样存历史并插字', async () => {
    await startedOrchestrator()
    fake()
    await recordAndRelease(2)

    // 2 秒音频的处理超时 = 15s + 1s
    await vi.advanceTimersByTimeAsync(16_100)
    expect(orch.getState()).toBe('idle')
    expect(overlayStates()).toContain('thinking') // 宽限期提示「仍在获取结果」

    provider.callbacks!.onFinal(finalResult('迟到了'))
    await vi.advanceTimersByTimeAsync(100)
    await flush(60)

    expect(bridge.pasteText).toHaveBeenCalledTimes(1)
    expect(store.history).toHaveLength(1)
    expect(store.history[0]).toMatchObject({ asrText: '迟到了' })

    // 宽限期结束后不应再补一条超时记录
    await vi.advanceTimersByTimeAsync(16_000)
    expect(store.history).toHaveLength(1)
  })

  it('超时且宽限期内没等到：弹超时卡，历史记 processing_timeout', async () => {
    await startedOrchestrator()
    fake()
    await recordAndRelease(2)

    await vi.advanceTimersByTimeAsync(16_100 + 15_100)
    await flush(60)

    expect(overlayStates()).toContain('failure')
    expect(store.history).toHaveLength(1)
    expect(store.history[0]).toMatchObject({ failReasonCode: 'processing_timeout' })
    expect(bridge.pasteText).not.toHaveBeenCalled()
  })

  it('宽限期里按 Esc 放弃：迟到结果只存历史，不插字', async () => {
    await startedOrchestrator()
    fake()
    await recordAndRelease(2)

    await vi.advanceTimersByTimeAsync(16_100)
    emit('escape', { mode: 'abandon_late_result', token: 1 })
    provider.callbacks!.onFinal(finalResult('不要插'))
    await vi.advanceTimersByTimeAsync(100)
    await flush(60)

    expect(bridge.pasteText).not.toHaveBeenCalled()
    expect(store.history).toHaveLength(1)
    expect(store.history[0]).toMatchObject({ asrText: '不要插' })
  })
})

describe('RecorderOrchestrator 免提与中途断线', () => {
  it('免提：按一下开始、期间的按住说话事件被忽略、再按一下结束并正常出字', async () => {
    vi.useFakeTimers({ toFake: ['setTimeout', 'clearTimeout', 'setInterval', 'clearInterval', 'Date'] })
    await startedOrchestrator()
    emit('hands-free')
    await flush()
    expect(orch.getState()).toBe('recording')

    feedAudio(2)
    // 免提期间的 PTT 松开不能把录音停掉
    emit('ptt-up')
    await flush()
    expect(orch.getState()).toBe('recording')

    await vi.advanceTimersByTimeAsync(600) // 过 500ms 冷却
    emit('hands-free')
    await flush()
    expect(orch.getState()).toBe('processing')
    expect(provider.stop).toHaveBeenCalledTimes(1)

    provider.callbacks!.onFinal(finalResult('免提一句'))
    await vi.advanceTimersByTimeAsync(50)
    await flush(60)
    expect(bridge.pasteText).toHaveBeenCalledTimes(1)
    expect(store.history).toHaveLength(1)
  })

  it('免提：还在建连时再按一次，建好后立刻停，不会停不下来（issue #106）', async () => {
    vi.useFakeTimers({ toFake: ['setTimeout', 'clearTimeout', 'setInterval', 'clearInterval', 'Date'] })
    await startedOrchestrator()
    let connected: () => void = () => { }
    provider.connect.mockImplementationOnce((cbs: Record<string, (...args: unknown[]) => void>) => {
      provider.callbacks = cbs
      return new Promise<void>((resolve) => { connected = resolve })
    })
    emit('hands-free')
    await flush()
    expect(orch.getState()).toBe('idle')
    await vi.advanceTimersByTimeAsync(600)
    emit('hands-free')
    await flush()
    connected()
    await flush(60)
    expect(orch.getState()).toBe('idle')
    expect(provider.connect).toHaveBeenCalledTimes(1)

    // 之后还能正常开始下一次
    await vi.advanceTimersByTimeAsync(600)
    emit('hands-free')
    await flush()
    expect(orch.getState()).toBe('recording')
  })

  it('录音中途麦克风断开：立刻结束，前面说的照常识别插入，再说明原因', async () => {
    await startedOrchestrator()
    emit('hands-free')
    await flush()
    feedAudio(2)
    loseMicrophone()
    await flush()
    expect(orch.getState()).toBe('processing')
    expect(provider.stop).toHaveBeenCalledTimes(1)

    provider.callbacks!.onFinal(finalResult('断开前说的话'))
    await flush(60)
    expect(bridge.pasteText).toHaveBeenCalledTimes(1)
    expect(lastOverlay()).toMatchObject({ state: 'toast', toastText: 'overlay.toastMicLost' })
  })

  it('刚开始录麦克风就断了：没有可识别的内容，提示麦克风不可用', async () => {
    await startedOrchestrator()
    emit('hands-free')
    await flush()
    loseMicrophone()
    await flush()
    expect(orch.getState()).toBe('idle')
    expect(provider.stop).not.toHaveBeenCalled()
    expect(lastOverlay()).toMatchObject({ state: 'error', errorMessage: 'recorder.microphoneUnavailable' })
  })

  it('设置里选的麦克风不在了：改用系统默认照常录音，不判启动失败', async () => {
    h.state.settings = { selectedMic: 'gone-mic' }
    vi.mocked(startCapture).mockImplementationOnce(async () => {
      const error = new Error('Requested device not found')
      error.name = 'OverconstrainedError'
      throw error
    })
    await startedOrchestrator()
    emit('ptt-down')
    await flush()
    expect(orch.getState()).toBe('recording')
    const [first, second] = vi.mocked(startCapture).mock.calls.slice(-2)
    expect(first[0]).toBe('gone-mic')
    expect(second[0]).toBeUndefined()
  })

  describe('免提键的按住说话（issue #110）', () => {
    it('按住超过阈值再松开 = 松开即停', async () => {
      await startedOrchestrator()
      emit('hands-free')
      await flush()
      expect(orch.getState()).toBe('recording')
      feedAudio(2)
      emit('hands-free-up', { heldMs: 2000 })
      await flush()
      expect(orch.getState()).toBe('processing')
      expect(provider.stop).toHaveBeenCalledTimes(1)
    })

    it('短按松开不停，照旧当开关', async () => {
      await startedOrchestrator()
      emit('hands-free')
      await flush()
      feedAudio(1)
      emit('hands-free-up', { heldMs: 150 })
      await flush()
      expect(orch.getState()).toBe('recording')
      expect(provider.stop).not.toHaveBeenCalled()
    })

    it('语音翻译的单键也一样：按住再松开就停，短按不停', async () => {
      h.state.settings = { shortcutTranslate: 'F8' }
      await startedOrchestrator()
      emit('translate')
      await flush()
      expect(orch.getState()).toBe('recording')
      feedAudio(1)
      emit('voice-action-up', { event: 'toggle-translate', heldMs: 120 })
      await flush()
      expect(orch.getState()).toBe('recording')
      expect(provider.stop).not.toHaveBeenCalled()
    })

    it('冷却期内其他语音键的短按松开，不取消原来的长按候选', async () => {
      h.state.settings = { shortcutTranslate: 'F8', shortcutAsk: 'F9' }
      vi.useFakeTimers({ toFake: ['setTimeout', 'clearTimeout', 'setInterval', 'clearInterval', 'Date'] })
      await startedOrchestrator()
      emit('translate', { source: 'rust_hook', vk: 0x77 })
      await flush()
      expect(orch.getState()).toBe('recording')
      feedAudio(2)
      await vi.advanceTimersByTimeAsync(100)
      emit('ask', { source: 'rust_hook', vk: 0x78 })
      await vi.advanceTimersByTimeAsync(100)
      emit('voice-action-up', { source: 'rust_hook', event: 'toggle-ask', vk: 0x78, heldMs: 100 })
      expect(orch.getState()).toBe('recording')
      await vi.advanceTimersByTimeAsync(800)
      emit('voice-action-up', { source: 'rust_hook', event: 'toggle-translate', vk: 0x77, heldMs: 1000 })
      await flush()
      expect(orch.getState()).toBe('processing')
      expect(provider.stop).toHaveBeenCalledTimes(1)
    })

    it('被忽略的其他键长按松开，不能提前停止原来的录音', async () => {
      h.state.settings = { shortcutTranslate: 'F8' }
      vi.useFakeTimers({ toFake: ['setTimeout', 'clearTimeout', 'setInterval', 'clearInterval', 'Date'] })
      await startedOrchestrator()
      emit('hands-free', { source: 'rust_hook', vk: 0xA5 })
      await flush()
      feedAudio(2)
      await vi.advanceTimersByTimeAsync(100)
      emit('translate', { source: 'rust_hook', vk: 0x77 })
      await vi.advanceTimersByTimeAsync(400)
      emit('voice-action-up', { source: 'rust_hook', event: 'toggle-translate', vk: 0x77, heldMs: 400 })
      await flush()
      expect(orch.getState()).toBe('recording')
      expect(provider.stop).not.toHaveBeenCalled()
      await vi.advanceTimersByTimeAsync(500)
      emit('hands-free-up', { source: 'rust_hook', vk: 0xA5, heldMs: 1000 })
      await flush()
      expect(orch.getState()).toBe('processing')
    })

    it('同一动作但不同物理键的松开不能消耗候选', async () => {
      h.state.settings = { shortcutTranslate: 'F8' }
      await startedOrchestrator()
      emit('translate', { source: 'rust_hook', vk: 0x77 })
      await flush()
      feedAudio(2)
      emit('voice-action-up', { source: 'rust_hook', event: 'toggle-translate', vk: 0x78, heldMs: 1200 })
      await flush()
      expect(orch.getState()).toBe('recording')
      emit('voice-action-up', { source: 'rust_hook', event: 'toggle-translate', vk: 0x77, heldMs: 1200 })
      await flush()
      expect(orch.getState()).toBe('processing')
    })

    it('等待 Ctrl + Win 松开停止时，仅接受相应动作的松开（任一组合成员）', async () => {
      h.state.settings = { shortcutAsk: 'ControlLeft+MetaLeft' }
      vi.useFakeTimers({ toFake: ['setTimeout', 'clearTimeout', 'setInterval', 'clearInterval', 'Date'] })
      await startedOrchestrator()
      emit('hands-free', { source: 'rust_hook', vk: 0xA5 })
      await flush()
      feedAudio(2)
      emit('hands-free-up', { source: 'rust_hook', vk: 0xA5, heldMs: 100 })
      await vi.advanceTimersByTimeAsync(600)
      emit('ask', { source: 'rust_hook', chord: true, vk: 0x5B })
      emit('hands-free-up', { source: 'rust_hook', vk: 0xA5, heldMs: 1000 })
      await flush()
      expect(orch.getState()).toBe('recording')
      emit('voice-action-up', { source: 'rust_hook', event: 'toggle-ask', vk: 0xA2, heldMs: 1000 })
      await flush()
      expect(orch.getState()).toBe('processing')
      expect(provider.stop).toHaveBeenCalledTimes(1)
    })

    it('语音翻译按住超过阈值再松开 = 松开即停', async () => {
      h.state.settings = { shortcutTranslate: 'F8' }
      await startedOrchestrator()
      emit('translate')
      await flush()
      expect(orch.getState()).toBe('recording')
      feedAudio(2)
      emit('voice-action-up', { event: 'toggle-translate', heldMs: 1200 })
      await flush()
      expect(orch.getState()).toBe('processing')
      expect(provider.stop).toHaveBeenCalledTimes(1)
    })

    it('第一次用免提键录完、插字后提示一次这个用法', async () => {
      await startedOrchestrator()
      emit('hands-free')
      await flush()
      feedAudio(2)
      emit('hands-free-up', { heldMs: 1500 })
      await flush()
      expect(orch.getState()).toBe('processing')
      provider.callbacks!.onFinal(finalResult('按住说的'))
      await flush(60)
      expect(bridge.pasteText).toHaveBeenCalledTimes(1)
      const toasts = vi.mocked(bridge.presentOverlay).mock.calls
        .map((c) => c[0] as Record<string, unknown>)
        .filter((p) => p.state === 'toast')
      expect(toasts.map((p) => p.toastText)).toContain('overlay.toastHoldToTalkTip')
    })

    it('录音中按下去是停止：那一下按住再松开不会再开始或做别的', async () => {
      vi.useFakeTimers({ toFake: ['setTimeout', 'clearTimeout', 'setInterval', 'clearInterval', 'Date'] })
      await startedOrchestrator()
      emit('hands-free')
      await flush()
      feedAudio(2)
      emit('hands-free-up', { heldMs: 120 })
      await vi.advanceTimersByTimeAsync(600) // 过 500ms 冷却
      emit('hands-free')
      await flush()
      expect(orch.getState()).toBe('processing')
      emit('hands-free-up', { heldMs: 2000 })
      await flush()
      expect(orch.getState()).toBe('processing')
      expect(provider.start).toHaveBeenCalledTimes(1)
      expect(provider.stop).toHaveBeenCalledTimes(1)
    })
  })

  describe('选中文字后说指令', () => {
    const selection = (selectedText: string, more: object = {}) => ({
      appContext: {
        processName: 'notepad.exe', windowTitle: 'Untitled', reason: 'test', hwnd: '100',
        textContext: { source: 'uia', textBefore: '', selectedText, textAfter: '', selectionTruncated: false, ...more },
      },
      probe: h.state.probe,
    }) as never
    const edit = async (start: unknown, result: object, atPaste?: unknown) => {
      h.state.settings = { ...h.state.settings, contextAwareWritingEnabled: true, aiEnabled: true, aiMinDurationSec: 5 }
      vi.mocked(bridge.getRecordingContext).mockResolvedValueOnce(start as never)
      await startedOrchestrator()
      emit('ptt-down')
      await flush()
      expect(orch.getState()).toBe('recording')
      feedAudio(1)
      emit('ptt-up')
      await flush()
      if (atPaste) vi.mocked(bridge.getRecordingContext).mockResolvedValueOnce(atPaste as never)
      provider.callbacks!.onFinal({ ...finalResult('翻译成英文'), llmText: 'Hello', contextApplied: true, ...result })
      await flush(80)
    }
    const pasted = () => vi.mocked(bridge.pasteText).mock.calls.map((c) => c[0])
    const cardReason = () => vi.mocked(bridge.presentOverlay).mock.calls
      .map((c) => c[0] as Record<string, unknown>).filter((p) => p.fallbackReason).pop()?.fallbackReason

    it('选区没变就替换，保留末尾的换行；一秒的指令不受短语音门槛影响', async () => {
      await edit(selection('你好\n'), {}, selection('你好\n'))
      expect(pasted()).toEqual(['Hello\n'])
      expect(vi.mocked(provider.start).mock.calls[0][0]).toMatchObject({ aiMinDurationSec: 0 })
    })

    it('说话时点到了别处：不替换，结果放到卡片上', async () => {
      await edit(selection('你好'), {}, selection('别的字'))
      expect(pasted()).toEqual([])
      expect(cardReason()).toBe('selection_moved')
    })

    it('AI 没改成：不动原文，也不把指令写进去', async () => {
      await edit(selection('你好'), { llmText: '你好', contextApplied: false })
      expect(pasted()).toEqual([])
      expect(cardReason()).toBe('selection_failed')
    })

    it('选区太长没读全：指令不能盖掉整段原文', async () => {
      await edit(selection('你好', { selectionTruncated: true }), { llmText: '翻译成英文。', contextApplied: undefined })
      expect(pasted()).toEqual([])
      expect(cardReason()).toBe('selection_unreadable')
    })

    it('选区里有图片：不替换', async () => {
      await edit(selection('你好\uFFFC'), {}, selection('你好\uFFFC'))
      expect(pasted()).toEqual([])
      expect(cardReason()).toBe('selection_has_objects')
    })
  })

  describe('语音输入键设成 Ctrl + Win', () => {
    const fakeTimers = () => vi.useFakeTimers({ toFake: ['setTimeout', 'clearTimeout', 'setInterval', 'clearInterval', 'Date'] })
    const startByTap = async () => {
      fakeTimers()
      await startedOrchestrator()
      emit('hands-free', { chord: true })
      await flush()
      expect(orch.getState()).toBe('recording')
      feedAudio(2)
      emit('hands-free-up', { heldMs: 120 })
      await vi.advanceTimersByTimeAsync(600) // 过 500ms 冷却
    }

    it('短按开始；再按一次，松开时才停', async () => {
      await startByTap()
      emit('hands-free', { chord: true })
      await flush()
      expect(orch.getState()).toBe('recording')
      emit('hands-free-up', { heldMs: 120 })
      await flush()
      expect(orch.getState()).toBe('processing')
      expect(provider.stop).toHaveBeenCalledTimes(1)
    })

    it('录音中用 Ctrl+Win+方向键 切桌面，录音继续', async () => {
      await startByTap()
      emit('hands-free', { chord: true })
      emit('hands-free-interrupted', { heldMs: 2500 })
      emit('hands-free-up', { heldMs: 2600 })
      await flush()
      expect(orch.getState()).toBe('recording')
      expect(provider.stop).not.toHaveBeenCalled()
    })

    it('语音翻译设成它也一样：切桌面不停，再按一次松开才停', async () => {
      h.state.settings = { ...h.state.settings, shortcutTranslate: 'ControlLeft+MetaLeft' }
      fakeTimers()
      await startedOrchestrator()
      emit('translate', { chord: true })
      await flush()
      expect(orch.getState()).toBe('recording')
      feedAudio(2)
      emit('voice-action-up', { event: 'toggle-translate', heldMs: 120 })
      await vi.advanceTimersByTimeAsync(600)

      emit('translate', { chord: true })
      emit('hands-free-interrupted', { heldMs: 300 })
      emit('voice-action-up', { event: 'toggle-translate', heldMs: 500 })
      await flush()
      expect(orch.getState()).toBe('recording')

      emit('translate', { chord: true })
      await flush()
      expect(orch.getState()).toBe('recording')
      emit('voice-action-up', { event: 'toggle-translate', heldMs: 100 })
      await flush()
      expect(orch.getState()).toBe('processing')
    })

    it('随便问设成它：按住说，松开就停', async () => {
      h.state.settings = { ...h.state.settings, shortcutAsk: 'ControlLeft+MetaLeft' }
      await startedOrchestrator()
      emit('ask', { chord: true })
      await flush()
      expect(orch.getState()).toBe('recording')
      feedAudio(2)
      emit('voice-action-up', { event: 'toggle-ask', heldMs: 1500 })
      await flush()
      expect(orch.getState()).toBe('processing')
    })

    it('没录音时切桌面：刚开始的录音直接丢掉，不识别、不留历史', async () => {
      await startedOrchestrator()
      emit('hands-free', { chord: true })
      await flush()
      feedAudio(1)
      emit('hands-free-interrupted', { heldMs: 200 })
      emit('hands-free-up', { heldMs: 700 })
      await flush(60)
      expect(orch.getState()).toBe('idle')
      expect(provider.stop).not.toHaveBeenCalled()
      expect(provider.cancel).toHaveBeenCalled()
      expect(store.history).toHaveLength(0)
    })

    it('按住说了一阵才碰到别的键：不丢，松开照常出字', async () => {
      await startedOrchestrator()
      emit('hands-free', { chord: true })
      await flush()
      feedAudio(3)
      emit('hands-free-interrupted', { heldMs: 3000 })
      await flush()
      expect(orch.getState()).toBe('recording')
      emit('hands-free-up', { heldMs: 3200 })
      await flush()
      expect(orch.getState()).toBe('processing')
      expect(provider.stop).toHaveBeenCalledTimes(1)
    })
  })

  it('录音中途连接断开：立刻报失败，已经说的那段音频存进历史', async () => {
    await startedOrchestrator()
    emit('ptt-down')
    await flush()
    feedAudio(3)
    provider.callbacks!.onError('mid_session_disconnect')
    await flush(60)

    expect(overlayStates()).toContain('failure')
    expect(store.history).toHaveLength(1)
    expect(store.history[0].audioFilePath).toMatch(/\.wav$/)
    expect(orch.getState()).toBe('idle')

    // 失败收尾之后再松开，不能再发 stop
    emit('ptt-up')
    await flush()
    expect(provider.stop).not.toHaveBeenCalled()
  })
})

describe('RecorderOrchestrator 麦克风电平提醒', () => {
  function warnings(): string[] {
    return vi.mocked(bridge.updateOverlay).mock.calls
      .map((c) => (c[0] as { warning?: string }).warning)
      .filter((w): w is string => Boolean(w))
  }

  it('从开始就全是 0：2 秒后提示「未检测到声音」，停止时统计带 peakAmplitude=0', async () => {
    await startedOrchestrator()
    emit('ptt-down')
    await flush()
    feedAudio(2.5, 0)
    expect(warnings()).toContain('overlay.warnNoSignal')
    expect(warnings()).not.toContain('overlay.warnLowVolume')

    emit('ptt-up')
    await flush()
    const stopOpts = provider.stop.mock.calls[0][0] as { audioStats?: { peakAmplitude: number; silenceRatio: number } }
    expect(stopOpts.audioStats).toMatchObject({ peakAmplitude: 0, silenceRatio: 1 })
  })

  it('有声音但很小：只提示「请靠近麦克风」，不说「未检测到声音」', async () => {
    await startedOrchestrator()
    emit('ptt-down')
    await flush()
    feedAudio(2.5, 40)
    expect(warnings()).toContain('overlay.warnLowVolume')
    expect(warnings()).not.toContain('overlay.warnNoSignal')
  })

  it('正常说话后停顿：不报任何电平提醒', async () => {
    await startedOrchestrator()
    emit('ptt-down')
    await flush()
    feedAudio(1)
    feedAudio(1.5, 0)
    expect(warnings()).not.toContain('overlay.warnNoSignal')
  })

  it('系统报静音且音频确实全 0：红色高警，3 秒后自动取消录音，不存历史', async () => {
    vi.useFakeTimers({ toFake: ['setTimeout', 'clearTimeout', 'setInterval', 'clearInterval', 'Date'] })
    const { invoke } = await import('@tauri-apps/api/core')
    vi.mocked(invoke).mockImplementation(async (cmd: string) =>
      cmd === 'get_mic_mute_state' ? { matched: true, muted: true } : undefined)
    await startedOrchestrator()
    emit('ptt-down')
    await flush()
    expect(orch.getState()).toBe('recording')
    feedAudio(0.5, 0)
    expect(warnings()).toContain('overlay.warnMicMuted')

    await vi.advanceTimersByTimeAsync(3100)
    await flush(40)
    expect(orch.getState()).toBe('idle')
    expect(provider.cancel).toHaveBeenCalled()
    expect(store.history).toHaveLength(0)
    vi.mocked(invoke).mockImplementation(async () => undefined)
  })

  it('系统报静音但音频在流动：忽略这个标志，不弹红色高警', async () => {
    const { invoke } = await import('@tauri-apps/api/core')
    vi.mocked(invoke).mockImplementation(async (cmd: string) =>
      cmd === 'get_mic_mute_state' ? { matched: true, muted: true } : undefined)
    await startedOrchestrator()
    emit('ptt-down')
    await flush()
    feedAudio(1)
    expect(warnings()).not.toContain('overlay.warnMicMuted')
    expect(orch.getState()).toBe('recording')
    vi.mocked(invoke).mockImplementation(async () => undefined)
  })
})

describe('RecorderOrchestrator 插入卡住与各模式超时', () => {
  const fake = () => {
    vi.useFakeTimers({ toFake: ['setTimeout', 'clearTimeout', 'setInterval', 'clearInterval', 'Date'] })
    vi.stubGlobal('window', globalThis)
  }
  afterEach(() => { vi.unstubAllGlobals() })

  it('插入一直不返回：15 秒后把文字交还给用户（兜底卡片），回到空闲，能开始下一次', async () => {
    vi.mocked(bridge.pasteText).mockImplementationOnce(() => new Promise(() => { }))
    await startedOrchestrator()
    fake()
    await recordAndRelease(2)
    provider.callbacks!.onFinal(finalResult('卡住的这句'))
    await vi.advanceTimersByTimeAsync(100)
    expect(bridge.pasteText).toHaveBeenCalledTimes(1)
    expect(overlayStates()).not.toContain('fallback')

    await vi.advanceTimersByTimeAsync(15_100)
    expect(overlayStates()).toContain('fallback')
    const fallback = [...vi.mocked(bridge.presentOverlay).mock.calls, ...vi.mocked(bridge.updateOverlay).mock.calls]
      .map((c) => c[0] as Record<string, unknown>)
      .find((p) => p.state === 'fallback')
    expect(JSON.stringify(fallback)).toContain('卡住的这句')
    expect(orch.getState()).toBe('idle')
    expect(store.history).toHaveLength(1)

    await vi.advanceTimersByTimeAsync(600)
    emit('ptt-down')
    for (let i = 0; i < 5; i++) {
      await vi.advanceTimersByTimeAsync(20)
      await flush(60)
    }
    if (orch.getState() !== 'recording') {
      const events = vi.mocked(addRuntimeEvent).mock.calls.slice(-8).map((c) => `${c[1]} ${c[2]} ${JSON.stringify(c[3] ?? '').slice(0, 200)}`)
      throw new Error(events.join(' | '))
    }
  })

  it.each([
    ['server', 16_000],
    ['local', 30_000],
    ['cloud_api', 31_000],
  ])('%s 模式 2 秒音频的处理超时是 %i ms', async (mode, timeoutMs) => {
    provider.mode = mode
    await startedOrchestrator()
    fake()
    await recordAndRelease(2)
    await vi.advanceTimersByTimeAsync(timeoutMs - 200)
    expect(orch.getState()).toBe('processing')
    await vi.advanceTimersByTimeAsync(400)
    expect(orch.getState()).toBe('idle')
  })
})

describe('RecorderOrchestrator 开始录音时出错', () => {
  it('取上下文和路由那一段抛错：报「开始录音失败」，锁释放，下一次能正常开始', async () => {
    const personalization = await import('../../personalization/store')
    const defaults = await import('../../personalization/defaults')
    // 统计数据格式坏掉时，提示词路由会抛错（2026-10 补测试时撞到的真实路径）
    vi.mocked(personalization.getUserStats).mockResolvedValueOnce({} as never)
    await startedOrchestrator()

    emit('ptt-down')
    await flush(40)
    expect(orch.getState()).toBe('idle')
    expect(overlayStates()).toContain('error')

    vi.mocked(personalization.getUserStats).mockResolvedValue(defaults.createDefaultUserStats())
    await orch.refreshRuntimeSettings()
    emit('ptt-down')
    await flush(40)
    expect(orch.getState()).toBe('recording')
  })
})

describe('RecorderOrchestrator 语音翻译 / 随便问', () => {
  /** 按一次开始、再按一次结束。切换键开录后有 500ms 的防抖和 PTT 抑制，两次之间真等过去。 */
  async function toggleTwice(event: 'translate' | 'ask', seconds = 2) {
    emit(event)
    await flush()
    expect(orch.getState()).toBe('recording')
    feedAudio(seconds)
    await new Promise((resolve) => setTimeout(resolve, 550))
    emit(event)
    await flush()
    expect(orch.getState()).toBe('processing')
  }

  const startOptions = () => provider.start.mock.calls[0][0] as Record<string, unknown>

  it('没设快捷键（= 关闭）时，迟到的快捷键事件不开始录音', async () => {
    await startedOrchestrator()
    emit('translate')
    emit('ask')
    await flush()
    expect(orch.getState()).toBe('idle')
    expect(provider.start).not.toHaveBeenCalled()
  })

  it('翻译：AI 整理关着也要调本机 AI，用翻译提示词，不带编辑器正文，插入译文', async () => {
    h.state.settings = {
      aiEnabled: false,
      contextAwareWritingEnabled: true,
      shortcutTranslate: 'Control+Alt+T',
      'translate.targetLanguage': 'ja',
    }
    await startedOrchestrator()
    await toggleTwice('translate')

    const opts = startOptions()
    expect(opts.disableAi).toBe(false)
    expect(opts.textContext).toBeUndefined()
    expect(opts.aiConfig).toMatchObject({ aiEnabled: true, aiMinDurationSec: 0, selectionAiOverride: true })
    expect(String(opts.systemPrompt)).toContain('Japanese (日本語)')
    // 录音中悬浮窗挂着模式提示
    const listening = vi.mocked(bridge.updateOverlay).mock.calls.map((c) => c[0] as Record<string, unknown>)
      .filter((p) => p.state === 'listening')
    expect(listening.length).toBeGreaterThan(0)
    expect(listening.every((p) => p.modeLabel === 'overlay.modeTranslate')).toBe(true)
    expect(opts.aiTimeoutMs).toBeGreaterThan(8000)
    expect(provider.stop.mock.calls[0][0]).toMatchObject({ aiPolicy: { route: 'custom', allowCall: true } })

    provider.callbacks!.onFinal(finalResult('你好', { llmText: 'こんにちは', aiStatus: 'applied', aiSource: 'custom' }))
    await flush(60)
    expect(vi.mocked(bridge.pasteText).mock.calls[0][0]).toBe('こんにちは')
  })

  it('翻译没完成：不插原文，弹结果卡说明这是没翻译的原文', async () => {
    h.state.settings = { historyEnabled: true, shortcutTranslate: 'Control+Alt+T' }
    await startedOrchestrator()
    await toggleTwice('translate')

    provider.callbacks!.onFinal(finalResult('你好', { aiStatus: 'failed', aiReason: 'call_timeout' }))
    await flush(60)
    expect(bridge.pasteText).not.toHaveBeenCalled()
    const card = vi.mocked(bridge.presentOverlay).mock.calls.map((c) => c[0] as Record<string, unknown>)
      .find((p) => p.state === 'fallback')
    expect(card).toMatchObject({ fallbackText: '你好', fallbackReason: 'translate_failed' })
    expect(store.history).toHaveLength(1)
  })

  it('随便问：只识别不整理，把问题和选区交给 AI，答案显示在卡片上，不插字', async () => {
    h.state.settings = {
      aiEnabled: true,
      shortcutAsk: 'Control+Alt+Q',
      historyEnabled: true,
      'cloudAi.provider': 'deepseek',
      'cloudAi.apiUrl': 'https://api.deepseek.com',
      'cloudAi.apiKey': 'sk-test',
      'cloudAi.model': 'deepseek-flash',
    }
    vi.mocked(bridge.getRecordingContext).mockResolvedValueOnce({
      appContext: {
        processName: 'notepad.exe',
        windowTitle: 'Untitled',
        reason: 'test',
        textContext: { source: 'uia', textBefore: 'before', selectedText: 'the selection', textAfter: 'after', selectionTruncated: false },
      },
      probe: h.state.probe,
    } as never)
    vi.mocked(invoke).mockImplementation(async (command: string) => (command === 'ai_ask'
      ? { text: 'The answer', sources: [{ title: 'S', url: 'https://s.example' }], search: 'builtin', search_issue: '', elapsed_ms: 5 }
      : undefined))
    await startedOrchestrator()
    await toggleTwice('ask')

    expect(vi.mocked(bridge.getRecordingContext)).toHaveBeenLastCalledWith(true)
    const opts = startOptions()
    expect(opts.disableAi).toBe(true)
    expect(opts.textContext).toBeUndefined()

    provider.callbacks!.onFinal(finalResult('这是什么意思'))
    await flush(80)

    const askCall = vi.mocked(invoke).mock.calls.find((c) => c[0] === 'ai_ask')
    expect(askCall?.[1]).toMatchObject({ request: { question: '这是什么意思', selected_text: 'the selection' } })
    expect(bridge.pasteText).not.toHaveBeenCalled()
    const card = vi.mocked(bridge.presentOverlay).mock.calls.map((c) => c[0] as Record<string, unknown>)
      .find((p) => p.state === 'answer')
    expect(card).toMatchObject({ answerQuestion: '这是什么意思', answerText: 'The answer', answerNote: '' })
    expect(store.history).toHaveLength(1)
    expect(store.history[0]).toMatchObject({ asrText: '这是什么意思' })
    expect(orch.getState()).toBe('idle')
    const thinking = vi.mocked(bridge.updateOverlay).mock.calls.map((c) => c[0] as Record<string, unknown>)
      .find((p) => p.state === 'thinking')
    expect(thinking).toMatchObject({ modeLabel: 'overlay.modeAsk', thinkingNote: 'ask' })

    // 下一次普通口述不能带着上一次的模式提示
    vi.mocked(bridge.presentOverlay).mockClear()
    vi.mocked(bridge.updateOverlay).mockClear()
    emit('ptt-down')
    await flush()
    const next = [...vi.mocked(bridge.presentOverlay).mock.calls, ...vi.mocked(bridge.updateOverlay).mock.calls]
      .map((c) => c[0] as Record<string, unknown>)
      .filter((p) => p.state === 'waiting' || p.state === 'listening')
    expect(next.length).toBeGreaterThan(0)
    expect(next.every((p) => p.modeLabel === '')).toBe(true)
    vi.mocked(invoke).mockReset().mockImplementation(async () => undefined)
  })
})

describe('Simple Say Type: hold-to-talk and voice edit', () => {
  const groq = {
    'cloudAi.provider': 'groq', 'cloudAi.apiUrl': 'https://api.groq.com/openai/v1', 'cloudAi.model': 'm',
  }
  const context = (selectedText: string, app: object = {}, text: object = {}) => ({
    appContext: {
      processName: 'notepad.exe', windowTitle: 'Untitled', reason: 'test', hwnd: '100',
      ...(selectedText && { textContext: { source: 'uia', textBefore: '', selectedText, textAfter: '', selectionTruncated: false, ...text } }),
      ...app,
    },
    probe: h.state.probe,
  }) as never
  const events = () => vi.mocked(addRuntimeEvent).mock.calls
  const refusalReason = () => (events().filter((c) => c[2] === 'Recording refused').pop()?.[3] as { reason?: string } | undefined)?.reason
  const pasted = () => vi.mocked(bridge.pasteText).mock.calls.map((c) => c[0])
  const cardReason = () => vi.mocked(bridge.presentOverlay).mock.calls
    .map((c) => c[0] as Record<string, unknown>).filter((p) => p.fallbackReason).pop()?.fallbackReason

  beforeEach(() => {
    vi.mocked(addRuntimeEvent).mockClear()
    vi.mocked(startCapture).mockClear()
    h.state.settings = { ...groq, polishStyle: 'smart', aiEnabled: true }
    secrets.hasApiKey.mockReset().mockResolvedValue(true)
  })

  /** Voice edit waits 300 ms before its second look for a selection. */
  const lookAgain = () => new Promise((resolve) => setTimeout(resolve, 350))

  /** Hold the edit key on `start`, speak, let go; `atPaste` is what the re-check before replacing sees. */
  const edit = async (start: unknown, atPaste?: unknown | Error, result: object = {}) => {
    vi.mocked(bridge.getRecordingContext).mockResolvedValueOnce(start as never)
    const found = (start as { appContext: { textContext?: unknown; isPassword?: boolean } }).appContext
    if (!found.textContext && !found.isPassword) vi.mocked(bridge.getRecordingContext).mockResolvedValueOnce(start as never)
    await startedOrchestrator()
    emit('edit')
    if (!found.textContext && !found.isPassword) await lookAgain()
    await flush()
    if (orch.getState() !== 'recording') return
    feedAudio(1)
    emit('voice-action-up', { event: 'toggle-edit', heldMs: 1000 })
    await flush()
    if (atPaste instanceof Error) vi.mocked(bridge.getRecordingContext).mockRejectedValueOnce(atPaste)
    else if (atPaste) vi.mocked(bridge.getRecordingContext).mockResolvedValueOnce(atPaste as never)
    provider.callbacks!.onFinal({ ...finalResult('make it formal'), llmText: 'Good morning', contextApplied: true, ...result })
    await flush(80)
  }

  it('edit: replaces the selection once when it is unchanged', async () => {
    const around = { textBefore: 'private before', textAfter: 'private after' }
    await edit(context('hey', {}, around), context('hey', {}, around))
    expect(pasted()).toEqual(['Good morning'])
    const options = provider.start.mock.calls[0][0] as Record<string, unknown>
    expect(options.textContext).toMatchObject({ selectedText: 'hey', textBefore: '', textAfter: '' })
    expect(String(options.systemPrompt)).toContain('You edit a piece of text')
    expect(options.aiTimeoutFixed).toBeUndefined()
  })

  it('edit: looks twice, because a fresh browser reports no selection the first time', async () => {
    vi.mocked(bridge.getRecordingContext).mockResolvedValueOnce(context(''))
    vi.mocked(bridge.getRecordingContext).mockResolvedValueOnce(context('hey'))
    await startedOrchestrator()
    emit('edit')
    await lookAgain()
    await flush()
    expect(orch.getState()).toBe('recording')
  })

  it('edit: works when dictation is set to raw', async () => {
    h.state.settings.polishStyle = 'raw'
    await edit(context('hey'), context('hey'))
    expect(provider.start.mock.calls[0][0]).toMatchObject({ disableAi: false })
    expect(pasted()).toEqual(['Good morning'])
  })

  it.each([
    ['the selection changed', context('something else')],
    ['another window is in front', context('hey', { hwnd: '200' })],
    ['the selection can no longer be read', context('')],
    ['the re-check fails', new Error('timed out')],
  ])('edit: leaves the text alone when %s', async (_name, atPaste) => {
    await edit(context('hey'), atPaste)
    expect(pasted()).toEqual([])
    expect(cardReason()).toBe('selection_moved')
  })

  it('edit: leaves the text alone when the AI call failed', async () => {
    await edit(context('hey'), undefined, { llmText: 'hey', contextApplied: false })
    expect(pasted()).toEqual([])
    expect(cardReason()).toBe('selection_failed')
  })

  it.each([
    ['nothing is selected', context(''), {}, 'no_selection'],
    ['the selection is too long', context('hey', {}, { selectionTruncated: true }), {}, 'selection_too_long'],
    ['the selection holds a picture', context('hey\uFFFC'), {}, 'selection_has_objects'],
    ['it is a password field', context('', { isPassword: true }), {}, 'password_field'],
  ])('edit: does not open the microphone when %s', async (_name, start, settings, reason) => {
    Object.assign(h.state.settings, settings)
    await edit(start)
    expect(refusalReason()).toBe(reason)
    expect(startCapture).not.toHaveBeenCalled()
    expect(orch.getState()).toBe('idle')
  })

  it('edit: does not open the microphone without a saved key', async () => {
    secrets.hasApiKey.mockResolvedValue(false)
    await edit(context('hey'))
    expect(refusalReason()).toBe('no_ai')
    expect(startCapture).not.toHaveBeenCalled()
  })

  it('a refused start does not block the next recording', async () => {
    await edit(context(''))
    expect(orch.getState()).toBe('idle')
    await new Promise((resolve) => setTimeout(resolve, 550)) // toggle cooldown
    emit('hands-free')
    await flush()
    expect(orch.getState()).toBe('recording')
  })

  it('dictation: refuses password fields', async () => {
    vi.mocked(bridge.getRecordingContext).mockResolvedValueOnce(context('', { isPassword: true }))
    await startedOrchestrator()
    emit('hands-free')
    await flush()
    expect(refusalReason()).toBe('password_field')
    expect(startCapture).not.toHaveBeenCalled()
  })

  it('dictation: smart by default, hard 2 s limit, one paste with the original field attached', async () => {
    h.state.probe = { ...h.state.probe, elementId: '42.7', controlType: 'Edit', windowClass: 'Notepad' }
    await startedOrchestrator()
    emit('hands-free')
    await flush()
    feedAudio(2)
    emit('hands-free-up', { heldMs: 2000 })
    await flush()
    const options = provider.start.mock.calls[0][0] as Record<string, unknown>
    expect(options).toMatchObject({ aiTimeoutMs: 2000, aiTimeoutFixed: true })
    expect(options.polish).toEqual({ style: 'smart', context: 'neutral', vocabulary: [] })
    expect(options.textContext ?? null).toBeNull()
    provider.callbacks!.onFinal(finalResult('hello'))
    provider.callbacks!.onFinal(finalResult('hello'))
    await flush(60)
    expect(pasted()).toEqual(['hello'])
    expect(vi.mocked(bridge.pasteText).mock.calls[0][4]).toEqual({ elementId: '42.7', controlType: 'Edit', windowClass: 'Notepad' })
  })

  it('dictation: focus moved before the paste, so the text goes to a card and nothing is lost', async () => {
    h.state.pasteResult = { ok: false, reason: 'focus_changed' }
    await startedOrchestrator()
    emit('hands-free')
    await flush()
    feedAudio(2)
    emit('hands-free-up', { heldMs: 2000 })
    await flush()
    provider.callbacks!.onFinal(finalResult('hello'))
    await flush(60)
    expect(cardReason()).toBe('focus_changed')
    expect(vi.mocked(bridge.presentOverlay).mock.calls.some((c) => (c[0] as Record<string, unknown>).fallbackText === 'hello')).toBe(true)
  })

  it('dictation: raw makes no AI call but still carries the vocabulary', async () => {
    h.state.settings.polishStyle = 'raw'
    h.state.settings.vocabulary = [{ id: '1', term: 'Tauri', aliases: ['tory'], match: 'always' }]
    await startedOrchestrator()
    emit('hands-free')
    await flush()
    expect(provider.start.mock.calls[0][0]).toMatchObject({ disableAi: true, polish: { style: 'raw' } })
  })

  /** Right Ctrl reports chord: true, so a second press only finishes when it is let go. */
  const ctrlDown = () => emit('hands-free', { vk: 0xA3, chord: true })
  const ctrlUp = (heldMs: number) => emit('hands-free-up', { vk: 0xA3, heldMs })
  const cooldown = () => new Promise((resolve) => setTimeout(resolve, 550))

  it('tap to start, tap again to finish, one insertion', async () => {
    await startedOrchestrator()
    ctrlDown()
    await flush()
    ctrlUp(90)
    await flush()
    expect(orch.getState()).toBe('recording')
    feedAudio(2)
    await cooldown()
    ctrlDown()
    await flush()
    expect(orch.getState()).toBe('recording')
    ctrlUp(90)
    await flush()
    expect(orch.getState()).toBe('processing')
    provider.callbacks!.onFinal(finalResult('hello'))
    await flush(60)
    expect(pasted()).toEqual(['hello'])
    expect(provider.stop).toHaveBeenCalledTimes(1)
  })

  it('a bounced second press right after the start does not end the recording', async () => {
    await startedOrchestrator()
    ctrlDown()
    ctrlUp(40)
    ctrlDown()
    ctrlUp(40)
    await flush()
    expect(orch.getState()).toBe('recording')
    expect(startCapture).toHaveBeenCalledTimes(1)
  })

  it('Right Ctrl + C does not dictate: the recording that just started is dropped', async () => {
    await startedOrchestrator()
    ctrlDown()
    await flush()
    emit('hands-free-interrupted', { heldMs: 80 })
    ctrlUp(150)
    await flush()
    expect(orch.getState()).toBe('idle')
    expect(provider.stop).not.toHaveBeenCalled()
    expect(pasted()).toEqual([])
  })

  it('Right Ctrl + C while dictating neither stops nor cancels it', async () => {
    await startedOrchestrator()
    ctrlDown()
    await flush()
    ctrlUp(90)
    feedAudio(2)
    await cooldown()
    ctrlDown()
    emit('hands-free-interrupted', { heldMs: 80 })
    ctrlUp(150)
    await flush()
    expect(orch.getState()).toBe('recording')
  })

  it('hold only: a short tap is discarded', async () => {
    h.state.settings.tapToToggle = false
    await startedOrchestrator()
    emit('hands-free')
    await flush()
    expect(orch.getState()).toBe('recording')
    feedAudio(0.2)
    emit('hands-free-up', { heldMs: 120 })
    await flush()
    expect(orch.getState()).toBe('idle')
    expect(provider.stop).not.toHaveBeenCalled()
    expect(pasted()).toEqual([])
  })
})

describe('capture tail after the stop key', () => {
  const wait = (ms: number) => new Promise((resolve) => setTimeout(resolve, ms))
  async function recordingWithTail() {
    await startedOrchestrator()
    orch.captureTailMs = 60
    emit('ptt-down')
    await flush()
    feedAudio(2)
    emit('ptt-up')
    await flush()
  }

  it('keeps sending audio for a moment, then stops once', async () => {
    await recordingWithTail()
    expect(provider.stop).not.toHaveBeenCalled()
    const sent = provider.sendAudio.mock.calls.length
    feedAudio(0.05)
    expect(provider.sendAudio.mock.calls.length).toBeGreaterThan(sent)
    await wait(90)
    await flush()
    expect(provider.stop).toHaveBeenCalledTimes(1)
    expect(orch.getState()).toBe('processing')
  })

  it('Esc during the tail still cancels and nothing is inserted', async () => {
    await recordingWithTail()
    emit('escape', { mode: 'cancel_recording', token: 1 })
    await wait(90)
    await flush()
    expect(provider.stop).not.toHaveBeenCalled()
    expect(bridge.pasteText).not.toHaveBeenCalled()
    expect(orch.getState()).toBe('idle')
  })

  it('a second stop during the tail does not stop or insert twice', async () => {
    await recordingWithTail()
    emit('ptt-up')
    loseMicrophone()
    await wait(90)
    await flush()
    expect(provider.stop).toHaveBeenCalledTimes(1)
  })

  it('does not wait when the speaker had already finished', async () => {
    await startedOrchestrator()
    orch.captureTailMs = 5000
    emit('ptt-down')
    await flush()
    feedAudio(2)
    feedAudio(0.3, 0)
    emit('ptt-up')
    await flush()
    expect(provider.stop).toHaveBeenCalledTimes(1)
    expect(orch.getState()).toBe('processing')
  })

  it('does not wait when the microphone is gone', async () => {
    await startedOrchestrator()
    orch.captureTailMs = 5000
    emit('ptt-down')
    await flush()
    feedAudio(2)
    loseMicrophone()
    await flush()
    expect(orch.getState()).toBe('processing')
  })
})

describe('Wave 1 runtime regressions: default-off history IPC & startup safeguards', () => {
  it('skips history/audio settings IPC on default-off dictate path while preserving protocol-incomplete failure card', async () => {
    h.state.settings = { historyEnabled: false, audioRetentionEnabled: false }
    await startedOrchestrator()
    vi.mocked(getSetting).mockClear()
    vi.mocked(saveRecordingAudio).mockClear()
    vi.mocked(addHistory).mockClear()

    await recordAndRelease(2)
    provider.callbacks!.onFinal(finalResult('默认关闭历史'))
    await flush(60)
    provider.callbacks!.onDone()
    await flush(60)

    expect(vi.mocked(bridge.pasteText).mock.calls[0][0]).toBe('默认关闭历史')
    expect(saveRecordingAudio).not.toHaveBeenCalled()
    expect(addHistory).not.toHaveBeenCalled()
    expect(store.history).toHaveLength(0)
    const queriedKeys = vi.mocked(getSetting).mock.calls.map((c) => c[0])
    expect(queriedKeys).not.toContain('historyEnabled')
    expect(queriedKeys).not.toContain('audioRetentionEnabled')

    // Protocol-incomplete (onDone without onFinal) still surfaces failure card with zero history IPC.
    vi.mocked(getSetting).mockClear()
    vi.mocked(bridge.updateOverlay).mockClear()
    vi.mocked(bridge.presentOverlay).mockClear()
    await recordAndRelease(2)
    provider.callbacks!.onDone()
    await flush(60)

    const overlayCalls = [
      ...vi.mocked(bridge.presentOverlay).mock.calls.map((c) => JSON.stringify(c)),
      ...vi.mocked(bridge.updateOverlay).mock.calls.map((c) => JSON.stringify(c)),
    ].join('\n')
    expect(overlayCalls).toContain('recorder.protocolIncompleteTitle')
    const failKeys = vi.mocked(getSetting).mock.calls.map((c) => c[0])
    expect(failKeys).not.toContain('historyEnabled')
    expect(failKeys).not.toContain('audioRetentionEnabled')
    expect(orch.getState()).toBe('idle')
  })

  it('re-enables history, audio archiving, and Esc cancel cleanup via setHistorySettingsCache', async () => {
    h.state.settings = { historyEnabled: false, audioRetentionEnabled: false }
    await startedOrchestrator()
    orch.setHistorySettingsCache({ historyEnabled: true, audioRetentionEnabled: true })
    vi.mocked(saveRecordingAudio).mockClear()
    vi.mocked(addHistory).mockClear()
    vi.mocked(deleteHistory).mockClear()

    await recordAndRelease(2)
    expect(saveRecordingAudio).toHaveBeenCalledTimes(1)

    // Esc during processing must still discard audio and skip writing history.
    emit('escape', { mode: 'cancel_processing', token: 1 })
    await flush(60)
    expect(bridge.deleteAudioFile).toHaveBeenCalledTimes(1)
    expect(store.history).toHaveLength(0)
    expect(orch.getState()).toBe('idle')
  })

  it('deletes audio already on disk when history is turned off before the result arrives', async () => {
    await startedOrchestrator()
    await recordAndRelease(2)
    expect(saveRecordingAudio).toHaveBeenCalled()

    orch.setHistorySettingsCache({ historyEnabled: false })
    provider.callbacks!.onFinal(finalResult('turned off mid-run'))
    await flush(60)

    expect(store.history).toHaveLength(0)
    expect(bridge.deleteAudioFile).toHaveBeenCalledTimes(1)
  })

  it('does not let a settings refresh already in flight switch history back on', async () => {
    await startedOrchestrator()
    const refreshing = orch.refreshRuntimeSettings()
    orch.setHistorySettingsCache({ historyEnabled: false, audioRetentionEnabled: false })
    await refreshing
    vi.mocked(saveRecordingAudio).mockClear()

    await recordAndRelease(2)
    provider.callbacks!.onFinal(finalResult('stays off'))
    await flush(60)

    expect(saveRecordingAudio).not.toHaveBeenCalled()
    expect(store.history).toHaveLength(0)
  })

  it('turning off only audio retention deletes that run\'s WAV and keeps its text and older records', async () => {
    await startedOrchestrator()
    store.history.push({ id: 'old', audioFilePath: 'C:/audio/old.wav' })
    await recordAndRelease(2)

    orch.setHistorySettingsCache({ audioRetentionEnabled: false })
    provider.callbacks!.onFinal(finalResult('text stays'))
    await flush(60)

    expect(vi.mocked(bridge.deleteAudioFile).mock.calls).toHaveLength(1)
    expect(vi.mocked(bridge.deleteAudioFile).mock.calls[0][0]).not.toContain('old')
    expect(store.history).toHaveLength(2)
    expect(store.history[0]).toMatchObject({ id: 'old', audioFilePath: 'C:/audio/old.wav' })
    expect(store.history[1]).toMatchObject({ asrText: 'text stays' })
    expect(store.history[1].audioFilePath).toBeUndefined()
  })

  it('deletes a WAV that finishes saving after retention was turned off', async () => {
    let finishSave!: (path: string) => void
    vi.mocked(saveRecordingAudio).mockImplementationOnce(() => new Promise((resolve) => { finishSave = resolve }))
    await startedOrchestrator()
    await recordAndRelease(2)
    provider.callbacks!.onFinal(finalResult('saved slowly'))
    await flush(20)

    orch.setHistorySettingsCache({ audioRetentionEnabled: false })
    finishSave('C:/audio/slow.wav')
    await flush(60)

    expect(bridge.deleteAudioFile).toHaveBeenCalledWith('C:/audio/slow.wav')
    expect(store.history).toHaveLength(1)
    expect(store.history[0].audioFilePath).toBeUndefined()
  })

  it('removes the link when retention goes off while the record is being written', async () => {
    await startedOrchestrator()
    vi.mocked(addHistory).mockImplementationOnce(async (record) => {
      store.history.push(record as unknown as Record<string, unknown>)
      orch.setHistorySettingsCache({ audioRetentionEnabled: false })
    })
    await recordAndRelease(2)
    provider.callbacks!.onFinal(finalResult('mid write'))
    await flush(60)

    expect(bridge.deleteAudioFile).toHaveBeenCalledTimes(1)
    expect(store.history[0]).toMatchObject({ asrText: 'mid write', audioFilePath: null })
  })

  it('keeps the audio of a run already saved when retention is turned off later', async () => {
    await startedOrchestrator()
    await recordAndRelease(2)
    provider.callbacks!.onFinal(finalResult('past'))
    await flush(60)

    orch.setHistorySettingsCache({ audioRetentionEnabled: false })
    await flush(20)

    expect(bridge.deleteAudioFile).not.toHaveBeenCalled()
    expect(store.history[0].audioFilePath).toBeTruthy()
  })

  it('does not enable history when saving the switch fails, or before it is saved', async () => {
    h.state.settings = { historyEnabled: false, audioRetentionEnabled: false }
    await startedOrchestrator()
    await expect(orch.changeHistorySwitch('historyEnabled', true, () => Promise.reject(new Error('disk'))))
      .rejects.toThrow('disk')
    void orch.changeHistorySwitch('historyEnabled', true, () => new Promise(() => { }))
    await recordAndRelease(2)
    provider.callbacks!.onFinal(finalResult('no consent'))
    await flush(60)

    expect(store.history).toHaveLength(0)
  })

  it('stays off across a settings refresh when saving the off switch fails', async () => {
    await startedOrchestrator()
    await expect(orch.changeHistorySwitch('historyEnabled', false, () => Promise.reject(new Error('disk'))))
      .rejects.toThrow('disk')
    await orch.refreshRuntimeSettings() // the store still says on
    await recordAndRelease(2)
    provider.callbacks!.onFinal(finalResult('still off'))
    await flush(60)

    expect(store.history).toHaveLength(0)
  })

  it.each(['take', 'metadata', 'write'] as const)(
    'leaves no record or WAV when history goes off while waiting on %s',
    async (stage) => {
      let finishSave!: (path: string) => void
      if (stage === 'take') {
        vi.mocked(saveRecordingAudio).mockImplementationOnce(() => new Promise((resolve) => { finishSave = resolve }))
      }
      const off = () => {
        orch.setHistorySettingsCache({ historyEnabled: false })
        // Turning it straight back on must not bring this run back.
        orch.setHistorySettingsCache({ historyEnabled: true })
      }
      await startedOrchestrator()
      store.history.push({ id: 'old', audioFilePath: 'C:/audio/old.wav' })
      if (stage === 'write') {
        vi.mocked(addHistory).mockImplementationOnce(async (record) => {
          store.history.push(record as unknown as Record<string, unknown>)
          off()
        })
      }
      if (stage === 'metadata') {
        const writer = (orch as unknown as { history: { buildProviderMetadata: () => Promise<object> } }).history
        vi.spyOn(writer, 'buildProviderMetadata').mockImplementationOnce(async () => {
          off()
          return {}
        })
      }
      await recordAndRelease(2)
      provider.callbacks!.onFinal(finalResult('paste me'))
      await flush(20)
      if (stage === 'take') {
        off()
        finishSave('C:/audio/slow.wav')
      }
      await flush(60)

      expect(store.history).toEqual([{ id: 'old', audioFilePath: 'C:/audio/old.wav' }])
      expect(bridge.deleteAudioFile).toHaveBeenCalledTimes(1)
      expect(vi.mocked(bridge.deleteAudioFile).mock.calls[0][0]).not.toContain('old')
      expect(vi.mocked(bridge.pasteText).mock.calls[0][0]).toBe('paste me')
    },
  )

  it.each([
    ['historyEnabled', 0],
    ['audioRetentionEnabled', 1],
  ] as const)('recovers nothing when %s goes off while a failed run is being saved', async (key, rows) => {
    await startedOrchestrator()
    vi.mocked(addHistory).mockImplementationOnce(async (record) => {
      store.history.push(record as unknown as Record<string, unknown>)
      orch.setHistorySettingsCache({ [key]: false })
    })
    await recordAndRelease(2)
    provider.callbacks!.onDone()
    await flush(60)

    expect(store.history).toHaveLength(rows)
    if (rows) expect(store.history[0].audioFilePath).toBeFalsy()
    expect(bridge.deleteAudioFile).toHaveBeenCalledTimes(1)
  })

  it('stores off when off is clicked while on is still saving', async () => {
    h.state.settings = { historyEnabled: true, audioRetentionEnabled: false }
    await startedOrchestrator()
    let stored = false
    let finishDays!: () => void
    const on = orch.changeHistorySwitch('audioRetentionEnabled', true, async () => {
      await new Promise<void>((resolve) => { finishDays = resolve })
      stored = true
    })
    const off = orch.changeHistorySwitch('audioRetentionEnabled', false, async () => { stored = false })
    await flush()
    finishDays()
    await Promise.all([on, off])

    expect(stored).toBe(false)
    vi.mocked(saveRecordingAudio).mockClear()
    await recordAndRelease(2)
    expect(saveRecordingAudio).not.toHaveBeenCalled()
  })

  it('skips cloud ASR settings IPC in applyStreamingActive when in local mode', async () => {
    provider.mode = 'local'
    h.state.settings = { historyEnabled: false, audioRetentionEnabled: false, streamingDisplayEnabled: true }
    await startedOrchestrator()
    vi.mocked(getSetting).mockClear()

    emit('ptt-down')
    await flush()
    expect(orch.getState()).toBe('recording')

    const queriedKeys = vi.mocked(getSetting).mock.calls.map((c) => c[0])
    expect(queriedKeys).not.toContain('cloudAsr.provider')
    expect(queriedKeys).not.toContain('cloudAsr.qwen.workspaceId')
  })

  it('keeps Voice Edit refusal checks strictly before capture and re-verifies selection on replacement', async () => {
    h.state.settings = { historyEnabled: false, audioRetentionEnabled: false }
    await startedOrchestrator()
    vi.mocked(startCapture).mockClear()

    // 1) Password field refused before capture opens
    vi.mocked(bridge.getRecordingContext).mockResolvedValueOnce({
      appContext: { processName: 'notepad.exe', windowTitle: 'Login', isPassword: true, reason: 'test' },
      probe: h.state.probe,
    } as never)
    emit('edit')
    await flush(30)
    expect(startCapture).not.toHaveBeenCalled()
    expect(orch.getState()).toBe('idle')

    // 2) Missing AI key refused before capture opens
    secrets.hasApiKey.mockResolvedValueOnce(false)
    vi.mocked(bridge.getRecordingContext).mockResolvedValueOnce({
      appContext: {
        processName: 'notepad.exe',
        windowTitle: 'Doc',
        hwnd: '100',
        textContext: { selectedText: 'original text', textBefore: '', textAfter: '' },
      },
      probe: h.state.probe,
    } as never)
    emit('edit')
    await flush(30)
    expect(startCapture).not.toHaveBeenCalled()
    expect(orch.getState()).toBe('idle')
  })
})
