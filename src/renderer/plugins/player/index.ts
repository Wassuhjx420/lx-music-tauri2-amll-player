import { invoke } from '@tauri-apps/api/core'
import { listen, type UnlistenFn } from '@tauri-apps/api/event'
import { onWindowFocus, onWindowWake } from '@renderer/core/windowLifecycle'

const hasTauri = () => typeof window !== 'undefined' && '__TAURI_INTERNALS__' in window

export const freqs = [31, 62, 125, 250, 500, 1000, 2000, 4000, 8000, 16000] as const
type Freqs = (typeof freqs)[number]

export const freqsPreset = [
  { name: 'pop', hz31: 6, hz62: 5, hz125: -3, hz250: -2, hz500: 5, hz1000: 4, hz2000: -4, hz4000: -3, hz8000: 6, hz16000: 4 },
  { name: 'dance', hz31: 4, hz62: 3, hz125: -4, hz250: -6, hz500: 0, hz1000: 0, hz2000: 3, hz4000: 4, hz8000: 4, hz16000: 5 },
  { name: 'rock', hz31: 7, hz62: 6, hz125: 2, hz250: 1, hz500: -3, hz1000: -4, hz2000: 2, hz4000: 1, hz8000: 4, hz16000: 5 },
  { name: 'classical', hz31: 6, hz62: 7, hz125: 1, hz250: 2, hz500: -1, hz1000: 1, hz2000: -4, hz4000: -6, hz8000: -7, hz16000: -8 },
  { name: 'vocal', hz31: -5, hz62: -6, hz125: -4, hz250: -3, hz500: 3, hz1000: 4, hz2000: 5, hz4000: 4, hz8000: -3, hz16000: -3 },
  { name: 'slow', hz31: 5, hz62: 4, hz125: 2, hz250: 0, hz500: -2, hz1000: 0, hz2000: 3, hz4000: 6, hz8000: 7, hz16000: 8 },
  { name: 'electronic', hz31: 6, hz62: 5, hz125: 0, hz250: -5, hz500: -4, hz1000: 0, hz2000: 6, hz4000: 8, hz8000: 8, hz16000: 7 },
  { name: 'subwoofer', hz31: 8, hz62: 7, hz125: 5, hz250: 4, hz500: 0, hz1000: 0, hz2000: 0, hz4000: 0, hz8000: 0, hz16000: 0 },
  { name: 'soft', hz31: -5, hz62: -5, hz125: -4, hz250: -4, hz500: 3, hz1000: 2, hz2000: 4, hz4000: 4, hz8000: 0, hz16000: 0 },
] as const

export const convolutions = [
  { name: 'telephone', mainGain: 0.0, sendGain: 3.0, source: 'filter-telephone.wav' },
  { name: 's2_r4_bd', mainGain: 1.8, sendGain: 0.9, source: 's2_r4_bd.wav' },
  { name: 'bright_hall', mainGain: 0.8, sendGain: 2.4, source: 'bright-hall.wav' },
  { name: 'cinema_diningroom', mainGain: 0.6, sendGain: 2.3, source: 'cinema-diningroom.wav' },
  { name: 'dining_living_true_stereo', mainGain: 0.6, sendGain: 1.8, source: 'dining-living-true-stereo.wav' },
  { name: 'living_bedroom_leveled', mainGain: 0.6, sendGain: 2.1, source: 'living-bedroom-leveled.wav' },
  { name: 'spreader50_65ms', mainGain: 1, sendGain: 2.5, source: 'spreader50-65ms.wav' },
  { name: 's3_r1_bd', mainGain: 1.8, sendGain: 0.8, source: 's3_r1_bd.wav' },
  { name: 'matrix_1', mainGain: 1.5, sendGain: 0.9, source: 'matrix-reverb1.wav' },
  { name: 'matrix_2', mainGain: 1.3, sendGain: 1, source: 'matrix-reverb2.wav' },
  { name: 'cardiod_35_10_spread', mainGain: 1.8, sendGain: 0.6, source: 'cardiod-35-10-spread.wav' },
  { name: 'tim_omni_35_10_magnetic', mainGain: 1, sendGain: 0.2, source: 'tim-omni-35-10-magnetic.wav' },
  { name: 'feedback_spring', mainGain: 1.8, sendGain: 0.8, source: 'feedback-spring.wav' },
] as const

export const soundR = 0.5

export interface RustAudioDeviceInfo {
  deviceId: string
  label: string
  isDefault: boolean
}

export interface RustAudioSnapshot {
  epoch?: number
  status: 'idle' | 'loading' | 'playing' | 'paused' | 'ended' | 'error'
  positionMs: number
  durationMs: number
  playbackRate: number
  userPlaybackRate?: number
  volume: number
  muted: boolean
  hasSource: boolean
  errorCode?: number | null
}

export interface GaplessTransitionPayload {
  fromEpoch: number
  toEpoch: number
  durationMs: number
}

export type AutoMixPhase = 'idle' | 'analyzing' | 'ready' | 'mixing'
export type AutoMixStrategy = 'gapless' | 'beatmatchBassSwap' | 'beatmatchFilterSweep' | 'smartEchoFade' | 'smartReverbFade' | 'smoothEnergyFade'
export type AutoMixStyle = 'auto' | 'dj' | 'smooth'

export interface AutoMixStatePayload {
  phase: AutoMixPhase
  strategy: AutoMixStrategy | null
  fromBpm: number | null
  toBpm: number | null
  mixDurationMs: number | null
}

export interface AutoMixTransitionPayload {
  fromEpoch: number
  toEpoch: number
  durationMs: number
  positionMs: number
  effectivePlaybackRate: number
}

export interface PreloadTrackMeta {
  sameAlbum: boolean
  durationHintMs?: number
  aVocalSpans?: Array<[number, number]>
  bVocalSpans?: Array<[number, number]>
}

type Noop = () => void
type LowFreqListener = (value: number) => void
type SpectrumListener = (bins: Uint8Array) => void
type GaplessTransitionListener = (payload: GaplessTransitionPayload) => void

let created = false
let tauriUnlistens: UnlistenFn[] = []

// Serialized audio control queue with generation superseding:
// prevents delayed stop/pause/seek from landing after a newer load.
let controlChain: Promise<void> = Promise.resolve()
let controlGen = 0
const enqueueControl = (task: () => Promise<void> | void) => {
  controlChain = controlChain
    .then(async() => {
      await task()
    })
    .catch(() => {})
}

let currentSrc = ''
let activeEpoch = 0
let lastHandoffEpoch = 0
let pendingManualLoad = false
let pendingManualLoadEvents: Array<{ epoch: number, payload: Record<string, any> }> = []
let playing = false
let paused = true
let hasLoaded = false
let seekGuardUntilPerfMs = 0
let seekSeq = 0
let muted = false
let volume = 1
let playbackRate = 1
let preservesPitch = true
let loopPlay = false
let durationSec = 0
let lastErrorCode: number | undefined

// 120Hz smooth clock interpolation driven by Rust `audio_progress` + `performance.now()`
let syncedPosSec = 0
let syncedAtPerfMs = 0
let clockAdvancing = false
// Slight rate trim (<1.0..>1.0 around 1) that eases tiny audio/IPC drift without ever rewinding the clock
let clockRateCorrection = 1
// First progress frame after a resume/seek adopts the audio position directly instead of interpolating
let clockProgressAnchored = false
// Guards against stale opposite playing/paused IPC events during rapid optimistic play/pause clicks
let playToggleSeq = 0
let inFlightPlayToggle = false
let desiredPlayState: 'playing' | 'paused' | null = null
let playToggleQueue: Promise<void> = Promise.resolve()

const resetPlayIntent = () => {
  desiredPlayState = null
  inFlightPlayToggle = false
  playToggleSeq++
}

const runPlayToggle = async(cmd: 'audio_play' | 'audio_pause', seq: number) => {
  if (seq !== playToggleSeq) return
  try {
    await invoke(cmd)
  } catch (err) {
    console.error(`[player] ${cmd} failed:`, err)
  } finally {
    if (seq === playToggleSeq) {
      // Verify native state once the latest command settles; no later event is guaranteed.
      await syncAudioClockFromSnapshot(true, seq)
      if (seq === playToggleSeq) {
        inFlightPlayToggle = false
      }
    }
  }
}

const enqueuePlayToggle = (cmd: 'audio_play' | 'audio_pause', seq: number) => {
  playToggleQueue = playToggleQueue.then(async() => {
    await runPlayToggle(cmd, seq)
  })
}

// Sound effects local mirror
const eqGains = new Array<number>(freqs.length).fill(0)
let eqFlushScheduled = false
let biquadMap: Map<`hz${Freqs}`, BiquadFilterNode> | null = null

let convolverMainGain = 1
let convolverSendGain = 0
let convolverActive = false

let pannerEnabled = false
let pannerSoundR = 0.5
let pannerSpeed = 5

const eqListeners: Record<string, Set<Noop>> = {
  playing: new Set(),
  pause: new Set(),
  ended: new Set(),
  error: new Set(),
  loadeddata: new Set(),
  loadstart: new Set(),
  canplay: new Set(),
  emptied: new Set(),
  timeupdate: new Set(),
  waiting: new Set(),
}

const lowFreqListeners = new Set<LowFreqListener>()
const spectrumListeners = new Set<SpectrumListener>()
const deviceChangeListeners = new Set<Noop>()
const gaplessTransitionListeners = new Set<GaplessTransitionListener>()
const autoMixStateListeners = new Set<(payload: AutoMixStatePayload) => void>()
const autoMixTransitionListeners = new Set<(payload: AutoMixTransitionPayload) => void>()

const lowFreqSubKeys = new Set<string>()
const fullBinsSubKeys = new Set<string>()
let subscribedLowFreq = false
let subscribedFullBins = false
let spectrumShimReleaseTimer: ReturnType<typeof setTimeout> | null = null
let latestLowFreq = 0
const latestSpectrumBins = new Uint8Array(128)
let analyserShim: AnalyserNode | null = null

const emitCallbacks = (name: keyof typeof eqListeners) => {
  for (const cb of [...eqListeners[name]]) {
    try {
      cb()
    } catch (err) {
      console.error(`[player:${name}] listener error:`, err)
    }
  }
}

const emitAutoMixState = (payload: AutoMixStatePayload) => {
  for (const cb of [...autoMixStateListeners]) {
    try {
      cb(payload)
    } catch {}
  }
}

const emitIdleAutoMixState = () => {
  emitAutoMixState({
    phase: 'idle',
    strategy: null,
    fromBpm: null,
    toBpm: null,
    mixDurationMs: null,
  })
}

const freezeClock = (posSec?: number) => {
  const cur = posSec ?? getCurrentTime()
  syncedPosSec = Math.max(0, Number.isFinite(cur) ? cur : 0)
  syncedAtPerfMs = performance.now()
  clockAdvancing = false
  clockRateCorrection = 1
  clockProgressAnchored = false
}

const resumeClock = (posSec?: number) => {
  if (posSec != null && Number.isFinite(posSec)) {
    syncedPosSec = Math.max(0, posSec)
  }
  syncedAtPerfMs = performance.now()
  clockAdvancing = true
  clockRateCorrection = 1
  clockProgressAnchored = false
}

const applyNativeHandoff = (payload: GaplessTransitionPayload, positionMs = 0, effectivePlaybackRate?: number): boolean => {
  if (!currentSrc || pendingManualLoad || payload.toEpoch <= lastHandoffEpoch) return false
  // A playing/paused event for the new epoch may arrive before its handoff metadata.
  if (payload.fromEpoch !== activeEpoch &&
    !(payload.toEpoch === activeEpoch && payload.fromEpoch === lastHandoffEpoch)) return false
  activeEpoch = payload.toEpoch
  lastHandoffEpoch = payload.toEpoch
  hasLoaded = true
  seekGuardUntilPerfMs = 0
  durationSec = payload.durationMs > 0 ? payload.durationMs / 1000 : 0
  if (typeof effectivePlaybackRate === 'number' && Number.isFinite(effectivePlaybackRate) && effectivePlaybackRate > 0) {
    playbackRate = effectivePlaybackRate
  }
  const posSec = Number.isFinite(positionMs) ? Math.max(0, positionMs / 1000) : 0
  if (!paused && desiredPlayState !== 'paused') {
    playing = true
    paused = false
    resumeClock(posSec)
  } else {
    playing = false
    paused = true
    freezeClock(posSec)
  }
  return true
}

const syncSpectrumSubscription = () => {
  const wantLow = lowFreqSubKeys.size > 0
  const wantFull = fullBinsSubKeys.size > 0
  if (wantLow === subscribedLowFreq && wantFull === subscribedFullBins) return
  subscribedLowFreq = wantLow
  subscribedFullBins = wantFull
  if (!wantLow) latestLowFreq = 0
  if (!wantFull) latestSpectrumBins.fill(0)
  if (!hasTauri()) return
  void invoke('audio_set_spectrum_mode', {
    lowFreq: wantLow,
    fullBins: wantFull,
  }).catch(() => {})
}

export const setAudioSpectrumSubscription = (
  key: string,
  options: { lowFreq?: boolean, fullBins?: boolean },
) => {
  if (options.lowFreq != null) {
    if (options.lowFreq) lowFreqSubKeys.add(key)
    else lowFreqSubKeys.delete(key)
  }
  if (options.fullBins != null) {
    if (options.fullBins) fullBinsSubKeys.add(key)
    else fullBinsSubKeys.delete(key)
  }
  syncSpectrumSubscription()
}

export const getLatestAudioLowFreq = () => latestLowFreq

export const onAudioLowFreq = (listener: LowFreqListener): Noop => {
  lowFreqListeners.add(listener)
  return () => {
    lowFreqListeners.delete(listener)
  }
}

export const onAudioSpectrum = (listener: SpectrumListener): Noop => {
  spectrumListeners.add(listener)
  return () => {
    spectrumListeners.delete(listener)
  }
}

export const onAudioDeviceChanged = (listener: Noop): Noop => {
  deviceChangeListeners.add(listener)
  return () => {
    deviceChangeListeners.delete(listener)
  }
}

export const onGaplessTransition = (cb: GaplessTransitionListener): Noop => {
  gaplessTransitionListeners.add(cb)
  return () => {
    gaplessTransitionListeners.delete(cb)
  }
}

export const onAutoMixState = (cb: (payload: AutoMixStatePayload) => void): Noop => {
  autoMixStateListeners.add(cb)
  return () => {
    autoMixStateListeners.delete(cb)
  }
}

export const onAutoMixTransition = (cb: (payload: AutoMixTransitionPayload) => void): Noop => {
  autoMixTransitionListeners.add(cb)
  return () => {
    autoMixTransitionListeners.delete(cb)
  }
}

const flushEqGains = () => {
  eqFlushScheduled = false
  if (!hasTauri()) return
  void invoke('audio_set_eq', { gains: [...eqGains] }).catch((err) => {
    console.error('[player] audio_set_eq failed:', err)
  })
}

const scheduleEqFlush = () => {
  if (eqFlushScheduled) return
  eqFlushScheduled = true
  queueMicrotask(flushEqGains)
}

export const setBiquadBands = (gains: number[]) => {
  let changed = false
  for (let i = 0; i < freqs.length; i++) {
    const next = Number.isFinite(gains[i]) ? gains[i] : 0
    if (eqGains[i] !== next) {
      eqGains[i] = next
      changed = true
    }
  }
  if (changed && hasTauri()) {
    eqFlushScheduled = false
    void invoke('audio_set_eq', { gains: [...eqGains] }).catch((err) => {
      console.error('[player] audio_set_eq failed:', err)
    })
  }
}

const initBiquadMap = () => {
  if (biquadMap) return
  biquadMap = new Map()
  freqs.forEach((freq, idx) => {
    const gainParam = {
      get value() {
        return eqGains[idx]
      },
      set value(v: number) {
        const next = Number.isFinite(v) ? v : 0
        if (eqGains[idx] !== next) {
          eqGains[idx] = next
          scheduleEqFlush()
        }
      },
    }
    const stub = {
      type: 'peaking',
      frequency: { value: freq },
      Q: { value: 1.4 },
      gain: gainParam,
      connect() {
        return stub
      },
      disconnect() {},
    } as unknown as BiquadFilterNode
    biquadMap!.set(`hz${freq}`, stub)
  })
}

const handleAudioEventPayload = (payload: Record<string, any> | null | undefined) => {
  if (!payload || typeof payload !== 'object') return
  if (pendingManualLoad) {
    // Events may beat the load reply; only its returned epoch can identify the new source.
    const event = Object.values(payload)[0] as { epoch?: number } | undefined
    if (typeof event?.epoch === 'number') pendingManualLoadEvents.push({ epoch: event.epoch, payload })
    return
  }

  if ('loadStart' in payload) {
    const d = payload.loadStart as { epoch?: number }
    if (typeof d?.epoch === 'number' && d.epoch < activeEpoch) return
    if (typeof d?.epoch === 'number') activeEpoch = d.epoch
    hasLoaded = false
    seekGuardUntilPerfMs = 0
    lastErrorCode = undefined
    emitCallbacks('loadstart')
    return
  }

  if ('loadedData' in payload) {
    const d = payload.loadedData as { epoch?: number, durationMs?: number, duration_ms?: number }
    if (typeof d?.epoch === 'number' && d.epoch < activeEpoch) return
    if (typeof d?.epoch === 'number') activeEpoch = d.epoch
    hasLoaded = true
    durationSec = Math.max(0, ((d?.durationMs ?? d?.duration_ms) ?? 0) / 1000)
    emitCallbacks('loadeddata')
    return
  }

  if ('canPlay' in payload) {
    const d = payload.canPlay as { epoch?: number, durationMs?: number, duration_ms?: number }
    if (typeof d?.epoch === 'number' && d.epoch < activeEpoch) return
    if (typeof d?.epoch === 'number') activeEpoch = d.epoch
    hasLoaded = true
    const durMs = (d?.durationMs ?? d?.duration_ms) ?? 0
    if (durMs > 0) {
      durationSec = durMs / 1000
    }
    emitCallbacks('canplay')
    return
  }

  if ('playing' in payload) {
    const d = payload.playing as { epoch?: number }
    if (typeof d?.epoch === 'number' && d.epoch < activeEpoch) return
    if (typeof d?.epoch === 'number') activeEpoch = d.epoch
    hasLoaded = true
    lastErrorCode = undefined
    if (inFlightPlayToggle && desiredPlayState === 'paused') return
    if (playing && !paused) return
    playing = true
    paused = false
    resumeClock()
    emitCallbacks('playing')
    return
  }

  if ('paused' in payload) {
    const d = payload.paused as { epoch?: number }
    if (typeof d?.epoch === 'number' && d.epoch < activeEpoch) return
    if (typeof d?.epoch === 'number') activeEpoch = d.epoch
    if (inFlightPlayToggle && desiredPlayState === 'playing') return
    if (!playing && paused) return
    playing = false
    paused = true
    clockRateCorrection = 1
    clockProgressAnchored = false
    freezeClock()
    emitCallbacks('pause')
    return
  }

  if ('waiting' in payload) {
    const d = payload.waiting as { epoch?: number }
    if (typeof d?.epoch === 'number' && d.epoch < activeEpoch) return
    playing = false
    clockRateCorrection = 1
    clockProgressAnchored = false
    freezeClock()
    emitCallbacks('waiting')
    return
  }

  if ('ended' in payload) {
    const d = payload.ended as { epoch?: number }
    if (typeof d?.epoch === 'number' && d.epoch < activeEpoch) return
    resetPlayIntent()
    playing = false
    paused = true
    seekGuardUntilPerfMs = 0
    clockRateCorrection = 1
    clockProgressAnchored = false
    freezeClock(durationSec > 0 ? durationSec : undefined)
    emitIdleAutoMixState()
    if (loopPlay && currentSrc) {
      setCurrentTime(0)
      setPlay()
      return
    }
    emitCallbacks('ended')
    return
  }

  if ('emptied' in payload) {
    const d = payload.emptied as { epoch?: number }
    if (typeof d?.epoch === 'number' && d.epoch < activeEpoch) return
    resetPlayIntent()
    playing = false
    paused = true
    hasLoaded = false
    seekGuardUntilPerfMs = 0
    currentSrc = ''
    durationSec = 0
    clockRateCorrection = 1
    clockProgressAnchored = false
    freezeClock(0)
    emitIdleAutoMixState()
    emitCallbacks('emptied')
    return
  }

  if ('error' in payload) {
    const d = payload.error as { epoch?: number, code?: number, message?: string }
    if (typeof d?.epoch === 'number' && d.epoch < activeEpoch) return
    resetPlayIntent()
    playing = false
    paused = true
    lastErrorCode = typeof d?.code === 'number' ? d.code : 4
    clockRateCorrection = 1
    clockProgressAnchored = false
    freezeClock()
    if (d?.message) {
      console.error('[rust-audio] playback error:', d.message)
    }
    emitIdleAutoMixState()
    emitCallbacks('error')
  }
}

const handleAudioProgressPayload = (payload: Record<string, any> | null | undefined) => {
  if (pendingManualLoad) return
  const prog = payload?.progress as
    | {
      epoch?: number
      positionMs?: number
      position_ms?: number
      durationMs?: number
      duration_ms?: number
      playbackRate?: number
      playback_rate?: number
      sentUnixMs?: number
      sent_unix_ms?: number
    }
    | undefined
  if (!prog) return
  const sentUnixMs = prog.sentUnixMs ?? prog.sent_unix_ms
  if (typeof sentUnixMs === 'number' && sentUnixMs > 0 && Date.now() - sentUnixMs > 1200) return
  if (typeof prog.epoch === 'number' && prog.epoch < activeEpoch) return

  const durMs = prog.durationMs ?? prog.duration_ms
  if (typeof durMs === 'number' && durMs > 0) {
    durationSec = durMs / 1000
  }
  const rate = prog.playbackRate ?? prog.playback_rate
  if (typeof rate === 'number' && rate > 0) {
    playbackRate = rate
  }
  const posMs = prog.positionMs ?? prog.position_ms ?? 0
  const posSec = Math.max(0, posMs / 1000)
  const clampedPos = durationSec > 0 ? Math.min(posSec, durationSec) : posSec
  const transitMs = typeof sentUnixMs === 'number' && sentUnixMs > 0
    ? Math.min(800, Math.max(0, Date.now() - sentUnixMs))
    : 0
  const rawCompensated = clampedPos + (clockAdvancing && playing ? (transitMs / 1000) * playbackRate : 0)
  const effectivePos = durationSec > 0 ? Math.min(rawCompensated, durationSec) : rawCompensated
  const now = performance.now()
  if (now < seekGuardUntilPerfMs && Math.abs(effectivePos - syncedPosSec) > 0.75) {
    emitCallbacks('timeupdate')
    return
  }
  seekGuardUntilPerfMs = 0

  if (clockAdvancing && playing && clockProgressAnchored) {
    const estNow = getCurrentTime()
    const drift = effectivePos - estNow
    if (Math.abs(drift) <= 0.35) {
      // Never rewind the smooth clock for normal progress jitter; trim the rate instead.
      syncedPosSec = estNow
      syncedAtPerfMs = now
      if (Math.abs(drift) <= 0.04) {
        clockRateCorrection = 1
      } else {
        clockRateCorrection = Math.max(0.94, Math.min(1.06, 1 + drift * 0.25))
      }
      emitCallbacks('timeupdate')
      return
    }
  }

  syncedPosSec = effectivePos
  syncedAtPerfMs = now
  clockRateCorrection = 1
  clockProgressAnchored = true
  emitCallbacks('timeupdate')
}

let snapshotSyncInFlight = false
let lastSnapshotSyncAt = Number.NEGATIVE_INFINITY

export const syncAudioClockFromSnapshot = async(force = false, reconcileToggleSeq?: number): Promise<void> => {
  if (!hasTauri() || !currentSrc || pendingManualLoad) return
  if (snapshotSyncInFlight && !force) return
  const now = performance.now()
  if (!force && now - lastSnapshotSyncAt < 500) return
  snapshotSyncInFlight = true
  lastSnapshotSyncAt = now
  const myGen = controlGen
  const myToggleSeq = playToggleSeq
  const myEpoch = activeEpoch
  const isCurrent = () => Boolean(currentSrc) && myGen === controlGen && myToggleSeq === playToggleSeq && myEpoch === activeEpoch
  try {
    let snapshot = await invoke<RustAudioSnapshot>('audio_get_snapshot')
    if (!snapshot || !isCurrent()) return
    if (reconcileToggleSeq === myToggleSeq && desiredPlayState != null &&
      (snapshot.status === 'playing' || snapshot.status === 'paused') && snapshot.status !== desiredPlayState) {
      await invoke(desiredPlayState === 'playing' ? 'audio_play' : 'audio_pause')
      if (!isCurrent()) return
      snapshot = await invoke<RustAudioSnapshot>('audio_get_snapshot')
      if (!snapshot || !isCurrent()) return
    }
    if (!pendingManualLoad && typeof snapshot.epoch === 'number' && snapshot.epoch > activeEpoch) {
      // Clock snapshots observe the audible epoch without syncing track metadata;
      // keep lastHandoffEpoch at the last applied track so an in-flight handoff still runs.
      activeEpoch = snapshot.epoch
    }
    durationSec = Math.max(0, snapshot.durationMs / 1000)
    playbackRate = snapshot.playbackRate > 0 ? snapshot.playbackRate : 1
    const rawPosSec = Math.max(0, snapshot.positionMs / 1000)
    const posSec = durationSec > 0 ? Math.min(rawPosSec, durationSec) : rawPosSec
    syncedPosSec = posSec
    syncedAtPerfMs = performance.now()
    clockRateCorrection = 1
    clockProgressAnchored = false
    if (inFlightPlayToggle && desiredPlayState != null &&
      (snapshot.status === 'playing' || snapshot.status === 'paused') && snapshot.status !== desiredPlayState) return
    if (snapshot.status === 'playing') {
      clockAdvancing = true
      if (!playing || paused) {
        playing = true
        paused = false
        emitCallbacks('playing')
      }
      emitCallbacks('timeupdate')
    } else if (snapshot.status === 'paused') {
      clockAdvancing = false
      if (playing || !paused) {
        playing = false
        paused = true
        emitCallbacks('pause')
      }
    }
  } catch {
  } finally {
    // eslint-disable-next-line require-atomic-updates
    snapshotSyncInFlight = false
  }
}

export const createAudio = () => {
  if (created) return
  created = true
  initBiquadMap()

  if (!hasTauri()) return
  void listen<Record<string, any>>('audio_event', (evt) => {
    handleAudioEventPayload(evt.payload)
  }).then((unlisten) => {
    tauriUnlistens.push(unlisten)
  })
  onWindowWake(() => {
    void syncAudioClockFromSnapshot()
  })
  onWindowFocus(() => {
    void syncAudioClockFromSnapshot()
  })
  void listen<GaplessTransitionPayload>('audio_gapless_transition', (evt) => {
    const payload = evt.payload
    if (!applyNativeHandoff(payload)) return
    for (const cb of [...gaplessTransitionListeners]) {
      try {
        cb(payload)
      } catch {}
    }
    emitCallbacks('timeupdate')
  }).then((unlisten) => {
    tauriUnlistens.push(unlisten)
  })
  void listen<Partial<AutoMixStatePayload> | null>('audio_automix_state', (evt) => {
    const payload = evt.payload
    emitAutoMixState({
      phase: payload?.phase ?? 'idle',
      strategy: payload?.strategy ?? null,
      fromBpm: payload?.fromBpm ?? null,
      toBpm: payload?.toBpm ?? null,
      mixDurationMs: payload?.mixDurationMs ?? null,
    })
  }).then((unlisten) => {
    tauriUnlistens.push(unlisten)
  })
  void listen<AutoMixTransitionPayload>('audio_automix_transition', (evt) => {
    const payload = evt.payload
    if (!applyNativeHandoff(payload, payload.positionMs, payload.effectivePlaybackRate)) return
    for (const cb of [...autoMixTransitionListeners]) {
      try {
        cb(payload)
      } catch {}
    }
    emitCallbacks('timeupdate')
  }).then((unlisten) => {
    tauriUnlistens.push(unlisten)
  })
  void listen<Record<string, any>>('audio_progress', (evt) => {
    handleAudioProgressPayload(evt.payload)
  }).then((unlisten) => {
    tauriUnlistens.push(unlisten)
  })
  void listen<number>('audio_low_freq', (evt) => {
    const val = typeof evt.payload === 'number' && Number.isFinite(evt.payload) ? evt.payload : 0
    latestLowFreq = val
    for (const cb of [...lowFreqListeners]) {
      try {
        cb(val)
      } catch {}
    }
  }).then((unlisten) => {
    tauriUnlistens.push(unlisten)
  })
  void listen<number[]>('audio_spectrum', (evt) => {
    const bins = evt.payload
    if (!Array.isArray(bins)) return
    const n = Math.min(bins.length, latestSpectrumBins.length)
    for (let i = 0; i < n; i++) {
      latestSpectrumBins[i] = bins[i] ?? 0
    }
    if (n < latestSpectrumBins.length) {
      latestSpectrumBins.fill(0, n)
    }
    for (const cb of [...spectrumListeners]) {
      try {
        cb(latestSpectrumBins)
      } catch {}
    }
  }).then((unlisten) => {
    tauriUnlistens.push(unlisten)
  })
  void listen('audio_device_changed', () => {
    window.app_event?.playerDeviceChanged()
    for (const cb of [...deviceChangeListeners]) {
      try {
        cb()
      } catch {}
    }
  }).then((unlisten) => {
    tauriUnlistens.push(unlisten)
  })
}

export const hydrateAudioSnapshot = (snapshot: RustAudioSnapshot | null | undefined) => {
  if (!snapshot) return
  resetPlayIntent()
  pendingManualLoad = false
  pendingManualLoadEvents = []
  if (typeof snapshot.epoch === 'number' && snapshot.epoch > 0) {
    activeEpoch = snapshot.epoch
    lastHandoffEpoch = snapshot.epoch
  }
  currentSrc = snapshot.hasSource ? '__rust_active__' : ''
  durationSec = Math.max(0, snapshot.durationMs / 1000)
  playbackRate = snapshot.playbackRate > 0 ? snapshot.playbackRate : 1
  volume = snapshot.volume
  muted = snapshot.muted
  lastErrorCode = snapshot.errorCode ?? undefined

  const posSec = Math.max(0, snapshot.positionMs / 1000)
  clockRateCorrection = 1
  clockProgressAnchored = false
  if (snapshot.status === 'playing') {
    playing = true
    paused = false
    resumeClock(posSec)
  } else {
    playing = false
    paused = true
    freezeClock(posSec)
  }
}

export const getAudioContext = (): AudioContext => {
  return null as unknown as AudioContext
}

export const setMaxOutputChannelCount = (enable: boolean) => {
  if (!hasTauri()) return
  void invoke('audio_set_max_channels', { enable: Boolean(enable) }).catch((err) => {
    console.error('[player] audio_set_max_channels failed:', err)
  })
}

export interface ExclusiveModeResult {
  exclusiveRequested: boolean
  exclusiveActive: boolean
  sampleRate: number
  fallbackReason: string | null
}

export const setWasapiExclusive = async(enabled: boolean): Promise<ExclusiveModeResult | null> => {
  if (!hasTauri()) return null
  return invoke<ExclusiveModeResult>('audio_set_exclusive_mode', { enabled })
}

export const setGaplessPlayback = async(enabled: boolean): Promise<void> => {
  if (!hasTauri()) return
  await invoke('audio_set_gapless', { enabled })
}

export const setAutoMix = async(enabled: boolean, style: AutoMixStyle, skipSameAlbum: boolean): Promise<void> => {
  if (!hasTauri()) return
  await invoke('audio_set_automix', { enabled, style, skipSameAlbum })
}

export const setReplayGain = async(
  mode: 'off' | 'track' | 'album',
  preAmpDb: number,
  preventClipping = true,
): Promise<void> => {
  if (!hasTauri()) return
  await invoke('audio_set_replay_gain', { mode, preAmpDb, preventClipping })
}

export const getAnalyser = (): AnalyserNode | null => {
  if (analyserShim) return analyserShim
  analyserShim = {
    fftSize: 256,
    frequencyBinCount: 128,
    getByteFrequencyData(array: Uint8Array) {
      setAudioSpectrumSubscription('__analyser_shim__', { fullBins: true })
      if (spectrumShimReleaseTimer) clearTimeout(spectrumShimReleaseTimer)
      spectrumShimReleaseTimer = setTimeout(() => {
        spectrumShimReleaseTimer = null
        setAudioSpectrumSubscription('__analyser_shim__', { fullBins: false })
      }, 2000)
      const n = Math.min(array.length, latestSpectrumBins.length)
      for (let i = 0; i < n; i++) array[i] = latestSpectrumBins[i]
    },
  } as unknown as AnalyserNode
  return analyserShim
}

export const getBiquadFilter = () => {
  initBiquadMap()
  return biquadMap!
}

export const setConvolver = (
  buffer: AudioBuffer | ArrayBuffer | Uint8Array | null,
  mainGain: number,
  sendGain: number,
) => {
  convolverMainGain = Number.isFinite(mainGain) ? mainGain : 1
  convolverSendGain = Number.isFinite(sendGain) ? sendGain : 0

  if (buffer == null) {
    convolverActive = false
    convolverMainGain = 1
    convolverSendGain = 0
    if (hasTauri()) {
      void invoke('audio_set_convolution', {
        wavBytes: null,
        mainGain: 1,
        sendGain: 0,
        clear: true,
      }).catch((err) => {
        console.error('[player] audio_set_convolution clear failed:', err)
      })
    }
    return
  }

  let bytes: number[] | null = null
  if (buffer instanceof ArrayBuffer) {
    bytes = Array.from(new Uint8Array(buffer))
  } else if (buffer instanceof Uint8Array) {
    bytes = Array.from(buffer)
  }

  convolverActive = true
  if (hasTauri()) {
    void invoke('audio_set_convolution', {
      wavBytes: bytes,
      mainGain: convolverMainGain,
      sendGain: convolverSendGain,
      clear: false,
    }).catch((err) => {
      console.error('[player] audio_set_convolution failed:', err)
    })
  }
}

export const setConvolverMainGain = (gain: number) => {
  if (!convolverActive || convolverMainGain === gain) return
  convolverMainGain = gain
  if (!hasTauri()) return
  void invoke('audio_set_convolution', {
    wavBytes: null,
    mainGain: convolverMainGain,
    sendGain: convolverSendGain,
    clear: false,
  }).catch(() => {})
}

export const setConvolverSendGain = (gain: number) => {
  if (!convolverActive || convolverSendGain === gain) return
  convolverSendGain = gain
  if (!hasTauri()) return
  void invoke('audio_set_convolution', {
    wavBytes: null,
    mainGain: convolverMainGain,
    sendGain: convolverSendGain,
    clear: false,
  }).catch(() => {})
}

export const setPannerSoundR = (r: number) => {
  pannerSoundR = r
  if (pannerEnabled && hasTauri()) {
    void invoke('audio_set_panner', {
      enabled: true,
      soundR: pannerSoundR,
      speed: pannerSpeed,
    }).catch(() => {})
  }
}

export const setPannerSpeed = (speed: number) => {
  pannerSpeed = speed
  if (pannerEnabled && hasTauri()) {
    void invoke('audio_set_panner', {
      enabled: true,
      soundR: pannerSoundR,
      speed: pannerSpeed,
    }).catch(() => {})
  }
}

export const stopPanner = () => {
  pannerEnabled = false
  if (hasTauri()) {
    void invoke('audio_set_panner', {
      enabled: false,
      soundR: pannerSoundR,
      speed: pannerSpeed,
    }).catch(() => {})
  }
}

export const startPanner = () => {
  pannerEnabled = true
  if (hasTauri()) {
    void invoke('audio_set_panner', {
      enabled: true,
      soundR: pannerSoundR,
      speed: pannerSpeed,
    }).catch(() => {})
  }
}

export const setPitchShifter = (val: number) => {
  if (!hasTauri()) return
  void invoke('audio_set_pitch_shifter', { val }).catch((err) => {
    console.error('[player] audio_set_pitch_shifter failed:', err)
  })
}

// Rust WASAPI output supports changing output devices dynamically without blocking DSP/visualizer
export const hasInitedAdvancedAudioFeatures = (): boolean => false

export const preloadNextAudio = async(src: string, meta?: PreloadTrackMeta): Promise<number | null> => {
  if (!hasTauri() || !src) return null
  try {
    return await invoke<number>('audio_preload_next', meta ? { src, meta } : { src })
  } catch (err) {
    console.error('[player] audio_preload_next failed:', err)
    return null
  }
}

export const updateNextVocalSpans = (nextEpoch: number, bVocalSpans: Array<[number, number]>): void => {
  if (!hasTauri() || !Number.isFinite(nextEpoch) || nextEpoch <= 0 || !bVocalSpans.length) return
  void invoke('audio_update_next_vocal_spans', { nextEpoch, bVocalSpans }).catch(() => {})
}

export const clearPreloadNextAudio = async(): Promise<number | null> => {
  if (!hasTauri()) return null
  return invoke<number>('audio_clear_next').catch(() => null)
}

export const setResource = (src: string) => {
  resetPlayIntent()
  currentSrc = src
  pendingManualLoad = Boolean(src)
  pendingManualLoadEvents = []
  durationSec = 0
  hasLoaded = false
  seekGuardUntilPerfMs = 0
  lastErrorCode = undefined
  freezeClock(0)
  emitIdleAutoMixState()
  if (!hasTauri()) return
  controlGen += 1
  const myGen = controlGen

  if (!src) {
    enqueueControl(async() => {
      if (myGen !== controlGen) return
      await invoke('audio_stop').catch(() => {})
    })
    return
  }

  activeEpoch += 1
  lastHandoffEpoch = activeEpoch
  enqueueControl(async() => {
    if (myGen !== controlGen) return
    try {
      const serverEpoch = await invoke<number>('audio_load', {
        src,
        proxy: null,
        headers: null,
        autoPlay: true,
      })
      if (myGen !== controlGen) return
      if (typeof serverEpoch === 'number') {
        pendingManualLoad = false
        activeEpoch = serverEpoch
        lastHandoffEpoch = serverEpoch
        const pendingEvents = pendingManualLoadEvents
        pendingManualLoadEvents = []
        for (const { epoch, payload } of pendingEvents) {
          if (epoch === serverEpoch && myGen === controlGen) handleAudioEventPayload(payload)
        }
      }
    } catch (err) {
      if (myGen !== controlGen) return
      pendingManualLoad = false
      pendingManualLoadEvents = []
      console.error('[player] audio_load failed:', err)
      resetPlayIntent()
      lastErrorCode = 4
      emitIdleAutoMixState()
      emitCallbacks('error')
    }
  })
}

export const setPlay = () => {
  desiredPlayState = 'playing'
  if (!currentSrc) return
  if (!hasTauri()) return
  const seq = ++playToggleSeq
  inFlightPlayToggle = true
  if (hasLoaded) {
    if (paused) {
      playing = true
      paused = false
      clockRateCorrection = 1
      clockProgressAnchored = false
      resumeClock()
      emitCallbacks('playing')
    }
    // Once loaded, play/pause uses a dedicated coalescing queue instead of the
    // general control queue so clicks never wait behind seeks/loads yet still
    // execute in strict order without racing concurrent Rust async commands.
    enqueuePlayToggle('audio_play', seq)
    return
  }
  const myGen = controlGen
  enqueueControl(async() => {
    if (myGen !== controlGen) return
    await runPlayToggle('audio_play', seq)
  })
}

export const setPause = () => {
  desiredPlayState = 'paused'
  if (playing || !paused) {
    playing = false
    paused = true
    clockRateCorrection = 1
    clockProgressAnchored = false
    freezeClock()
    emitCallbacks('pause')
  } else {
    freezeClock()
  }
  if (!hasTauri()) return
  const seq = ++playToggleSeq
  inFlightPlayToggle = true
  if (hasLoaded) {
    enqueuePlayToggle('audio_pause', seq)
    return
  }
  const myGen = controlGen
  enqueueControl(async() => {
    if (myGen !== controlGen) return
    await runPlayToggle('audio_pause', seq)
  })
}

export const setStop = () => {
  resetPlayIntent()
  currentSrc = ''
  pendingManualLoad = false
  pendingManualLoadEvents = []
  playing = false
  paused = true
  hasLoaded = false
  seekGuardUntilPerfMs = 0
  durationSec = 0
  lastErrorCode = undefined
  clockRateCorrection = 1
  clockProgressAnchored = false
  freezeClock(0)
  emitIdleAutoMixState()
  if (!hasTauri()) return
  controlGen += 1
  const myGen = controlGen
  activeEpoch += 1
  lastHandoffEpoch = activeEpoch
  enqueueControl(async() => {
    if (myGen !== controlGen) return
    await invoke('audio_stop').catch((err) => {
      console.error('[player] audio_stop failed:', err)
    })
  })
}

export const isEmpty = (): boolean => !currentSrc

export const isLoaded = (): boolean => Boolean(currentSrc && hasLoaded)

export const setLoopPlay = (isLoop: boolean) => {
  loopPlay = isLoop
}

export const getPlaybackRate = (): number => {
  return playbackRate
}

export const setPlaybackRate = (rate: number) => {
  const safe = Number.isFinite(rate) && rate > 0 ? rate : 1
  if (clockAdvancing) {
    syncedPosSec = getCurrentTime()
    syncedAtPerfMs = performance.now()
  }
  clockRateCorrection = 1
  clockProgressAnchored = false
  playbackRate = safe
  if (!hasTauri()) return
  void invoke('audio_set_playback_rate', { rate: safe }).catch(() => {})
}

export const setPreservesPitch = (val: boolean) => {
  preservesPitch = Boolean(val)
  if (!hasTauri()) return
  void invoke('audio_set_preserves_pitch', { preservesPitch }).catch(() => {})
}

export const getMute = (): boolean => {
  return muted
}

export const setMute = (isMute: boolean) => {
  muted = Boolean(isMute)
  if (!hasTauri()) return
  void invoke('audio_set_mute', { isMute: muted }).catch(() => {})
}

export const getCurrentTime = () => {
  if (!currentSrc) return syncedPosSec || 0
  if (!clockAdvancing) return syncedPosSec || 0
  const elapsedSec = Math.max(0, (performance.now() - syncedAtPerfMs) / 1000) * playbackRate * clockRateCorrection
  const est = syncedPosSec + elapsedSec
  return durationSec > 0 ? Math.min(est, durationSec) : est
}

export const setCurrentTime = (time: number) => {
  const t = Math.max(0, Number.isFinite(time) ? time : 0)
  const clamped = durationSec > 0 ? Math.min(t, durationSec) : t
  syncedPosSec = clamped
  syncedAtPerfMs = performance.now()
  clockRateCorrection = 1
  clockProgressAnchored = false
  if (!currentSrc || !hasTauri()) return
  seekGuardUntilPerfMs = performance.now() + 1500
  const myGen = controlGen
  const mySeekSeq = ++seekSeq
  enqueueControl(async() => {
    if (myGen !== controlGen || mySeekSeq !== seekSeq) return
    await invoke('audio_seek', { timeSec: clamped }).catch((err) => {
      if (myGen === controlGen && mySeekSeq === seekSeq) seekGuardUntilPerfMs = 0
      console.error('[player] audio_seek failed:', err)
    })
  })
}

export const listAudioDevices = async(): Promise<RustAudioDeviceInfo[]> => {
  if (!hasTauri()) return []
  try {
    return await invoke<RustAudioDeviceInfo[]>('audio_list_devices')
  } catch (err) {
    console.error('[player] audio_list_devices failed:', err)
    return []
  }
}

export const setMediaDeviceId = async(mediaDeviceId: string): Promise<void> => {
  if (!hasTauri()) return
  await invoke('audio_set_device', { deviceId: mediaDeviceId || 'default' })
}

export const setVolume = (vol: number) => {
  volume = Math.max(0, Math.min(1, Number.isFinite(vol) ? vol : 1))
  if (!hasTauri()) return
  void invoke('audio_set_volume', { volume }).catch(() => {})
}

export const getDuration = () => {
  return durationSec || 0
}

const addListener = (bucket: keyof typeof eqListeners, callback: Noop): Noop => {
  if (!created) createAudio()
  eqListeners[bucket].add(callback)
  return () => {
    eqListeners[bucket].delete(callback)
  }
}

export const onPlaying = (callback: Noop) => addListener('playing', callback)
export const onPause = (callback: Noop) => addListener('pause', callback)
export const onEnded = (callback: Noop) => addListener('ended', callback)
export const onError = (callback: Noop) => addListener('error', callback)
export const onLoadeddata = (callback: Noop) => addListener('loadeddata', callback)
export const onLoadstart = (callback: Noop) => addListener('loadstart', callback)
export const onCanplay = (callback: Noop) => addListener('canplay', callback)
export const onEmptied = (callback: Noop) => addListener('emptied', callback)
export const onTimeupdate = (callback: Noop) => addListener('timeupdate', callback)
export const onWaiting = (callback: Noop) => addListener('waiting', callback)

export const onVisibilityChange = (callback: Noop) => {
  document.addEventListener('visibilitychange', callback)
  return () => {
    document.removeEventListener('visibilitychange', callback)
  }
}

export const getErrorCode = () => {
  return lastErrorCode
}

export const isPlayingNow = () => playing && !paused
export const isPaused = (): boolean => paused || desiredPlayState === 'paused'
