import assert from 'node:assert/strict'
import { describe, it } from 'node:test'
import { readFileSync } from 'node:fs'
import { setImmediate as nextTurn } from 'node:timers/promises'
import { runInNewContext } from 'node:vm'
import ts from 'typescript'
import { extractLyricVocalSpans } from '../src/renderer/utils/lyricVocalSpans.ts'

const paragraph = (begin, end, text = 'Fixture phrase') => `<p begin="${begin}" end="${end}">${text}</p>`

const ttmlSpans = (ttml, start = 0, end = 4000, maxSpans) => extractLyricVocalSpans({ ttml }, start, end, maxSpans)

describe('extractLyricVocalSpans: TTML', () => {
  for (const [format, begin, end, expected] of [
    ['minutes', '01:02.125', '01:04.375', [62.125, 64.375]],
    ['hours', '01:02:03.500', '01:02:05.750', [3723.5, 3725.75]],
    ['seconds with unit', '10.250s', '12.500s', [10.25, 12.5]],
    ['bare seconds', '10.250', '12.500', [10.25, 12.5]],
    ['integer seconds', '10', '12', [10, 12]],
  ]) {
    it(`parses ${format}`, () => {
      assert.deepEqual(ttmlSpans(paragraph(begin, end)), [expected])
    })
  }

  it('accepts either attribute order, extra attributes, whitespace and single quotes', () => {
    const source = '<tt><body><p xml:id="a" end = \'12.5s\' ttm:agent="v1" begin = \'10.25s\'><span>Fixture</span></p></body></tt>'
    assert.deepEqual(ttmlSpans(source), [[10.25, 12.5]])
  })

  it('skips empty, tag-only, pure-music, comment and production-credit paragraphs', () => {
    const source = [
      paragraph('0', '1', ''),
      paragraph('2', '3', '<span> &nbsp;&#160;&#xA0; </span><!-- ignored -->'),
      paragraph('4', '5', '<span>纯音乐，请欣赏</span>'),
      paragraph('6', '7', '<span>instrumental</span>'),
      paragraph('8', '9', '//'),
      paragraph('10', '11', '<span>作词：</span>甲'),
      paragraph('12', '13', '作曲：乙'),
      paragraph('14', '15', '<span>Fixture phrase</span>'),
    ].join('')
    assert.deepEqual(ttmlSpans(source), [[14, 15]])
  })

  it('does not borrow following text for self-closing paragraphs or parse XML comments', () => {
    const source = '<p begin="1s" end="2s"/>' + `<!-- ${paragraph('3s', '4s')} -->` + paragraph('10s', '12s')
    assert.deepEqual(ttmlSpans(source), [[10, 12]])
  })

  it('excludes paragraph roles and deeply nested translation/romanization text', () => {
    const source = [
      '<p begin="1s" end="2s" ttm:role="x-trans">Translation only</p>',
      '<p ttm:role=\'x-roma\' end="4s" begin="3s">Romanization only</p>',
      paragraph('5', '6', '<span ttm:role="x-trans"><span>First</span><span>Second</span></span>'),
      paragraph('7', '8', '<span><span ttm:role="x-roma"><span>First</span><span>Second</span></span></span>'),
      paragraph('10', '12', '<span>Fixture</span><span ttm:role="x-trans"><span>Translated</span></span>'),
      paragraph('14', '16', '<span ttm:role="x-roma"/><span>Another phrase</span>'),
    ].join('')
    assert.deepEqual(ttmlSpans(source), [[10, 12], [14, 16]])
  })

  for (const role of ['x-translation', 'x-roman', 'x-trans', 'x-roma']) {
    for (const attribute of ['ttm:role', 'role']) {
      it(`excludes ${attribute}=${role} from paragraphs and nested spans`, () => {
        const attributes = `${attribute} = '${role.toUpperCase()}'`
        const source = [
          `<p begin="1s" end="2s" ${attributes}>Secondary paragraph</p>`,
          paragraph('4', '5', `<span><span ${attributes}><span>Secondary only</span></span></span>`),
          paragraph('7', '8', `<span ${attributes}><span>Secondary</span></span><span>Vocal</span>`),
          paragraph('10', '11', `<span ${attributes}/><span>Vocal</span>`),
        ].join('')
        assert.deepEqual(ttmlSpans(source), [[7, 8], [10, 11]])
      })
    }
  }

  it('ignores invalid, missing, reversed, non-finite and too-short timestamps', () => {
    const source = [
      '<p begin="1s">Missing end</p>',
      '<p end="3s">Missing begin</p>',
      paragraph('bad', '4s'),
      paragraph('-1s', '4s'),
      paragraph('00:61.000', '00:63.000'),
      paragraph('10s', '9s'),
      paragraph('12s', '12.199s'),
      paragraph('9'.repeat(400), '9'.repeat(401)),
      paragraph('15s', '16s'),
    ].join('')
    assert.deepEqual(ttmlSpans(source), [[15, 16]])
  })

  it('prefers non-empty TTML over LXLRC and LRC without inventing a fallback', () => {
    const source = { ttml: paragraph('1s', '2s'), lxlrc: '[00:10]<0,1000>Word phrase', lrc: '[00:20]Line phrase' }
    assert.deepEqual(extractLyricVocalSpans(source, 0, 35), [[1, 2]])
    assert.deepEqual(extractLyricVocalSpans({ ...source, ttml: '<malformed' }, 0, 35), [])
  })
})

describe('extractLyricVocalSpans: LRC and LXLRC', () => {
  for (const [offset, expected] of [
    ['500', [1.5, 3.5]],
    ['-1200', [3.2, 5.2]],
    [' +500.75 ', [1.499, 3.499]],
    [' -1200.75 ', [3.201, 5.201]],
  ]) {
    it(`applies LRC offset ${offset} with case-insensitive, whitespace-tolerant tags`, () => {
      const lrc = `[ OfFsEt : ${offset}]\n[00:02]Fixture phrase\n[00:04]`
      assert.deepEqual(extractLyricVocalSpans({ lrc }, 0, 35), [expected])
    })
  }

  it('uses the last valid offset across the entire source and ignores malformed/non-finite values', () => {
    const invalidTags = ['bad', 'Infinity', 'NaN', '1e3', '', '9'.repeat(400)].map(value => `[offset:${value}]`).join('')
    const lrc = `[offset:500]\n[00:02]Fixture phrase\n[00:04]\n[offset: -1200]${invalidTags}`
    assert.deepEqual(extractLyricVocalSpans({ lrc }, 0, 35), [[3.2, 5.2]])
    assert.deepEqual(extractLyricVocalSpans({ lrc: `${invalidTags}\n[00:02]Fixture phrase\n[00:04]` }, 0, 35), [[2, 4]])
  })

  it('bounds finite offsets to 60 seconds in either direction', () => {
    for (const [offset, expected] of [[60001, [1, 5]], [-60001, [121, 125]]]) {
      assert.deepEqual(extractLyricVocalSpans({ lrc: `[offset:${offset}]\n[01:01]Fixture phrase` }, 0, 200), [expected])
    }
  })

  it('clips offset LRC intervals at audio zero without extending or resurrecting early phrases', () => {
    assert.deepEqual(extractLyricVocalSpans({ lrc: '[offset:500]\n[00:00.2]Fixture phrase' }, 0, 35), [[0, 3.7]])
    const lrc = '[offset:500]\n[00:00.1]First\n[00:00.2]Second\n[00:00.3]\n[00:02]Last'
    assert.deepEqual(extractLyricVocalSpans({ lrc }, 0, 35), [[1.5, 5.5]])
  })

  it('applies positive and negative LXLRC offsets before relative word timing', () => {
    for (const [offset, expected] of [[500, [[1.5, 1.8], [10.5, 11.2]]], [-1200, [[3.2, 3.5], [12.2, 12.9]]]]) {
      const lxlrc = `[offset:${offset}]\n[00:02]<0,300>First<9000,700>Second`
      assert.deepEqual(extractLyricVocalSpans({ lxlrc }, 0, 35), expected)
    }
  })

  it('clips offset LXLRC words individually while preserving later relative offsets', () => {
    const lxlrc = '[offset:500]\n[00:00.2]<0,100>Gone<100,600>Clipped<2000,700>Later'
    assert.deepEqual(extractLyricVocalSpans({ lxlrc }, 0, 35), [[0, 0.4], [1.7, 2.4]])
  })

  it('keeps TTML timing independent of LRC and LXLRC offset tags', () => {
    const source = { ttml: paragraph('2', '4'), lxlrc: '[offset:500]\n[00:10]<0,1000>Word', lrc: '[offset:-1200]\n[00:20]Phrase' }
    assert.deepEqual(extractLyricVocalSpans(source, 0, 35), [[2, 4]])
  })

  it('parses dot/colon fractions, limits inferred phrases to 5.5s and the last to 4s', () => {
    const lrc = '[00:01.25]First fixture\n[00:03:75]Second fixture\n[00:20.00]Last fixture'
    assert.deepEqual(extractLyricVocalSpans({ lrc }, 0, 35), [[1.25, 9.25], [20, 24]])
    assert.deepEqual(extractLyricVocalSpans({ lrc: '[00:01]First\n[00:10]Last' }, 0, 35), [[1, 6.5], [10, 14]])
  })

  it('uses empty timed lines as phrase endings and sorts repeated/multiple timestamps', () => {
    const terminated = '[00:01]First\n[00:03]\n[00:10]Second\n[00:12]'
    assert.deepEqual(extractLyricVocalSpans({ lrc: terminated }, 0, 35), [[1, 3], [10, 12]])
    const repeated = '[00:10][00:01]Repeated fixture\n[00:20]Last\n[00:01]Duplicate start'
    assert.deepEqual(extractLyricVocalSpans({ lrc: repeated }, 0, 35), [[1, 6.5], [10, 15.5], [20, 24]])
  })

  it('strips headers, BOM, 作词/作曲 credits, pure-music and blank lines', () => {
    const lrc = [
      '\uFEFF[ti:Fixture]', '[ar:Test artist]', '[offset:0]',
      '[00:00.00]作词：甲', '[00:01.00]作曲：乙',
      '[00:03.00]纯音乐，请欣赏', '[00:05.00]//', '[00:07.00]   ',
      '[00:10.00]Fixture phrase',
    ].join('\r\n')
    assert.deepEqual(extractLyricVocalSpans({ lrc }, 0, 35), [[10, 14]])
    assert.deepEqual(extractLyricVocalSpans({ lrc: '[00:00]纯音乐，请欣赏' }, 0, 35), [])
  })

  it('preserves real dialogue instead of treating every colon as a credit', () => {
    assert.deepEqual(extractLyricVocalSpans({ lrc: '[00:01]我：你好\n[00:10]你：再见' }, 0, 35), [[1, 6.5], [10, 14]])
  })

  it('uses word offsets relative to the line start and keeps long internal pauses', () => {
    const lxlrc = '[00:02.000]<0,300>First <9000,700>fixture\n[00:10.000]<0,400>Second <400,600>fixture'
    assert.deepEqual(extractLyricVocalSpans({ lxlrc }, 0, 35), [[2, 2.3], [10, 11.7]])
    assert.deepEqual(extractLyricVocalSpans({ lxlrc: '[00:02.000]<0,300>A<9000,700>B' }, 0, 35), [[2, 2.3], [11, 11.7]])
  })

  it('supports non-zero first offsets, negative offsets and overlapping word timestamps', () => {
    const lxlrc = '[00:02.000]<1500,300>First<1600,600>overlap<900,300>earlier\n[00:10.000]<-500,300>Clamped'
    assert.deepEqual(extractLyricVocalSpans({ lxlrc }, 0, 35), [[2.9, 4.2], [10, 10.3]])
  })

  it('merges short Chinese syllables before applying the 0.2s minimum', () => {
    const lxlrc = '[00:02.000]<0,150>你<150,150>好<900,100>世<1000,100>界<2500,150>短'
    assert.deepEqual(extractLyricVocalSpans({ lxlrc }, 0, 35), [[2, 3.1]])
  })

  it('ignores punctuation, invisible text and metadata tokens within a word-timed line', () => {
    const lxlrc = '[00:02.000]<0,300>你<300,300>好<4000,1000> <6000,1000>…<8000,1000>[ar:Artist]<10000,1000>\u200b<12000,1000>作词：甲'
    assert.deepEqual(extractLyricVocalSpans({ lxlrc }, 0, 35), [[2, 2.6]])
  })

  it('removes word-timed credits, empty word tags and pure-music text', () => {
    const lxlrc = [
      '[00:00.00]<0,300>作词：甲', '[00:01.00]<0,500>作曲：乙',
      '[00:03.00]<0,1000>纯音乐，请欣赏', '[00:05.00]<0,1000>   ',
      '[00:10.00]<0,300>Fixture <300,700>phrase',
    ].join('\n')
    assert.deepEqual(extractLyricVocalSpans({ lxlrc }, 0, 35), [[10, 11]])
  })

  it('handles mixed line/word timing, optional third word fields and non-positive durations', () => {
    const lxlrc = [
      '[00:01.00]<0,-300>First <0,500,0>fixture',
      '[00:04.00]<0,0>Zero duration',
      '[00:10.00]Line-timed fixture',
    ].join('\n')
    assert.deepEqual(extractLyricVocalSpans({ lxlrc }, 0, 35), [[1, 1.5], [10, 14]])
  })

  it('prefers LXLRC and falls through whitespace-only sources to LRC', () => {
    const source = { ttml: ' \n ', lxlrc: '[00:02]<0,1000>Word fixture', lrc: '[00:20]Line fixture' }
    assert.deepEqual(extractLyricVocalSpans(source, 0, 35), [[2, 3]])
    assert.deepEqual(extractLyricVocalSpans({ ...source, lxlrc: '  ' }, 0, 35), [[20, 24]])
  })
})

describe('extractLyricVocalSpans: normalization and safety', () => {
  it('merges overlap, nesting and gaps up to exactly 0.6s, but not larger gaps', () => {
    const ttml = paragraph('4.101', '5') + paragraph('2.6', '3.5') + paragraph('1', '2') + paragraph('1.5', '1.8')
    assert.deepEqual(ttmlSpans(ttml), [[1, 3.5], [4.101, 5]])
    const lxlrc = '[00:01.000]<0,1000>A\n[00:02.600]<0,900>B\n[00:04.101]<0,899>C'
    assert.deepEqual(extractLyricVocalSpans({ lxlrc }, 0, 35), [[1, 3.5], [4.101, 5]])
  })

  it('clips intersecting phrases to the window and drops outside/boundary-only spans', () => {
    const source = paragraph('0', '2') + paragraph('1', '3') + paragraph('4', '9') + paragraph('10', '12') + paragraph('11', '15') + paragraph('20', '22')
    assert.deepEqual(ttmlSpans(source, 2, 11), [[2, 3], [4, 9], [10, 11]])
    assert.deepEqual(extractLyricVocalSpans({ lxlrc: '[00:01]<0,2000>A\n[00:10]<0,2000>B' }, 2, 11), [[2, 3], [10, 11]])
  })

  it('drops clipped spans shorter than 0.2s and retains exactly 0.2s', () => {
    assert.deepEqual(ttmlSpans(paragraph('1', '2.1') + paragraph('3', '3.2') + paragraph('8.9', '10'), 2, 9), [[3, 3.2]])
  })

  it('rounds output to three decimals without mutating the source', () => {
    const source = { ttml: paragraph('3.00051', '4.00051') + paragraph('1.00049', '2.00049') }
    const original = { ...source }
    assert.deepEqual(extractLyricVocalSpans(source, 0, 35), [[1, 2], [3.001, 4.001]])
    assert.deepEqual(source, original)
  })

  it('caps the sorted merged result to 32 by default or a smaller integer limit', () => {
    const ttml = Array.from({ length: 40 }, (_, index) => paragraph(`${index * 2}`, `${index * 2 + 1}`)).reverse().join('')
    assert.equal(ttmlSpans(ttml).length, 32)
    assert.deepEqual(ttmlSpans(ttml, 0, 100, 2.9), [[0, 1], [2, 3]])
    const closePhrases = Array.from({ length: 40 }, (_, index) => paragraph(`${index * 0.4}`, `${index * 0.4 + 0.2}`)).join('')
    assert.deepEqual(ttmlSpans(closePhrases, 0, 35, 1), [[0, 15.8]])
  })

  it('is safe for nullish, empty, malformed and non-string payloads', () => {
    for (const source of [null, undefined, {}, { lrc: null }, { ttml: '<p broken' }, { lrc: 'untimed text\n[bad]text\n[00:99]bad' }, { ttml: 12, lxlrc: {}, lrc: [] }]) {
      assert.deepEqual(extractLyricVocalSpans(source, 0, 35), [])
    }
    assert.deepEqual(extractLyricVocalSpans({ ttml: 12, lrc: '[00:01]Fixture' }, 0, 35), [[1, 5]])
  })

  it('rejects invalid windows and limits, and clamps negative window starts to zero', () => {
    const source = { lrc: '[00:00]Fixture' }
    for (const [start, end] of [[NaN, 35], [0, Infinity], [-Infinity, 35], [20, 10], [10, 10], [-10, -1]]) {
      assert.deepEqual(extractLyricVocalSpans(source, start, end), [])
    }
    for (const limit of [0, -1, 0.5, NaN, Infinity]) assert.deepEqual(extractLyricVocalSpans(source, 0, 35, limit), [])
    assert.deepEqual(extractLyricVocalSpans(source, -5, 3), [[0, 3]])
  })
})

// Exercise the real preload orchestration with isolated Vue/Tauri/IPC services.
// The lyric extractor itself above is imported directly through Node's TS loader.
const preloadCode = ts.transpileModule(
  readFileSync(new URL('../src/renderer/core/useApp/usePlayer/usePreloadNextMusic.ts', import.meta.url), 'utf8'),
  { compilerOptions: { module: ts.ModuleKind.CommonJS, target: ts.ScriptTarget.ES2022 } },
).outputText

const deferred = () => {
  let resolve
  const promise = new Promise((finish) => { resolve = finish })
  return { promise, resolve }
}

const createPreloadHarness = ({ autoMixEnabled = true, autoMixStyle = 'auto', downloaded = false, currentTime = 195, duration = 200, phase = 'idle' } = {}) => {
  const currentTrack = { id: 'track-a', source: 'local', interval: '03:00', meta: { albumName: 'Album A' } }
  const nextTrack = { id: 'track-b', source: 'local', interval: '03:00', meta: { albumName: 'Album B' } }
  const target = downloaded ? { id: 'download-b', progress: 100, metadata: { musicInfo: nextTrack } } : nextTrack
  const info = { musicInfo: target, isTempPlay: false }
  const events = new Map()
  const timers = new Map()
  const watchers = []
  const calls = { cache: [], lyrics: [], urls: [], preloads: [], updates: [], clears: [], timerDelays: [], clearedTimers: [] }
  const harness = {
    calls,
    events,
    timers,
    info,
    nextTrack,
    currentTime,
    phase: { phase },
    progress: { maxPlayTime: duration, nowPlayTime: currentTime },
    gaplessTransitioning: false,
    nextEpoch: 2,
    audibleEpoch: 1,
    preload: async() => harness.nextEpoch,
    clear: async() => harness.audibleEpoch,
    flushWatchers: () => {
      for (const watcher of watchers) {
        const value = watcher.read()
        const changed = Array.isArray(value) ? value.some((item, index) => item !== watcher.previous[index]) : value !== watcher.previous
        if (!changed) continue
        const previous = watcher.previous
        watcher.previous = value
        watcher.callback(value, previous)
      }
    },
    currentLyrics: { id: 'track-a', ttml: paragraph('149', '155') + paragraph('205', '207'), lxlrc: null, lrc: null },
    cached: async() => null,
    lyrics: async() => null,
    url: async() => 'https://example.invalid/fixture.mp3',
    checkUrl: async() => true,
  }
  const settings = {
    'player.autoMixEnabled': autoMixEnabled,
    'player.autoMixStyle': autoMixStyle,
    'player.gaplessPlayback': true,
    'player.togglePlayMethod': 'listLoop',
  }
  const modules = {
    '@common/utils/vueTools': {
      onBeforeUnmount: () => {},
      watch: (source, callback) => {
        const read = () => Array.isArray(source) ? source.map(get => get()) : source()
        watchers.push({ read, callback, previous: read() })
      },
    },
    '@common/utils/common': { parsePlayTimeInterval: () => 180 },
    '@renderer/plugins/player': {
      onTimeupdate: (callback) => { harness.update = callback; return () => {} },
      getCurrentTime: () => harness.currentTime,
      preloadNextAudio: async(url, meta) => { calls.preloads.push({ url, meta: JSON.parse(JSON.stringify(meta)) }); return harness.preload(url, meta) },
      updateNextVocalSpans: (nextEpoch, bVocalSpans) => { calls.updates.push(JSON.parse(JSON.stringify({ nextEpoch, bVocalSpans }))) },
      clearPreloadNextAudio: async() => { calls.clears.push(true); return harness.clear() },
    },
    '@renderer/store/player/playProgress': { playProgress: harness.progress },
    '@renderer/store/player/state': {
      autoMixState: harness.phase,
      isPlay: { value: true },
      musicInfo: harness.currentLyrics,
      playMusicInfo: { musicInfo: currentTrack, isTempPlay: false },
      playerList: [currentTrack, target],
      playerListRevision: { value: 0 },
      tempPlayList: [],
      playInfo: { playIndex: 0 },
    },
    '@renderer/core/windowLifecycle': { onWindowDeepSleep: () => () => {} },
    '@renderer/core/player': { getNextPlayMusicInfo: async() => info, resetRandomNextMusicInfo: () => {} },
    '@renderer/core/player/action': { isGaplessTransitioning: () => harness.gaplessTransitioning },
    '@renderer/core/music': {
      getMusicUrl: async(options) => { calls.urls.push(options); return harness.url(options) },
      getLyricInfo: async(options) => { calls.lyrics.push(options); return harness.lyrics(options) },
    },
    '@renderer/core/music/utils': { getCachedLyricInfo: async(track) => { calls.cache.push(track); return harness.cached(track) } },
    '@renderer/store/setting': { appSetting: settings },
    '@renderer/utils/audioProxy': { isRemoteAudioUrl: () => true, prefetchAudioProxyUrl: async(url) => harness.checkUrl(url) },
    '@renderer/utils/lyricVocalSpans': { extractLyricVocalSpans },
    '@common/utils/nodejs': { checkPath: async() => true },
  }
  let timerId = 0
  const api = {}
  runInNewContext(preloadCode, {
    exports: api,
    console: { log: () => {}, warn: () => {} },
    window: { __TAURI_INTERNALS__: {}, app_event: { on: (name, callback) => events.set(name, callback) } },
    setTimeout: (callback, delay) => { calls.timerDelays.push(delay); timers.set(++timerId, callback); return timerId },
    clearTimeout: (id) => { calls.clearedTimers.push(id); timers.delete(id) },
    require: (id) => {
      assert.ok(Object.hasOwn(modules, id), `Unexpected preload import: ${id}`)
      return modules[id]
    },
  }, { filename: 'lyricVocalSpans.preload.test.cjs' })
  harness.api = api
  harness.state = modules['@renderer/store/player/state']
  harness.settings = settings
  api.default()
  return harness
}

describe('AutoMix lyric preload fusion', () => {
  it('passes current tail and cached next-track head spans without calling providers', async() => {
    const harness = createPreloadHarness()
    const url = deferred()
    harness.url = () => url.promise
    harness.cached = async() => ({ lyric: '', ttml: paragraph('0', '2') + paragraph('49', '55') })
    harness.update()
    await nextTurn()
    url.resolve('https://example.invalid/fixture.mp3')
    await nextTurn()
    assert.equal(harness.calls.preloads.length, 1)
    assert.deepEqual(harness.calls.preloads[0].meta, {
      sameAlbum: false, durationHintMs: 180000, aVocalSpans: [[150, 155]], bVocalSpans: [[0, 2], [49, 50]],
    })
    assert.equal(harness.calls.cache[0], harness.nextTrack)
    assert.equal(harness.calls.lyrics.length, 0)
    assert.equal(harness.timers.size, 0)
    assert.deepEqual(harness.calls.updates, [])
  })

  it('triggers earlier 55s preload for auto/dj styles and keeps 35s for smooth', async() => {
    const autoHarness = createPreloadHarness({ autoMixStyle: 'auto', currentTime: 150 })
    autoHarness.update()
    await nextTurn()
    assert.equal(autoHarness.calls.preloads.length, 1)

    const smoothHarness = createPreloadHarness({ autoMixStyle: 'smooth', currentTime: 150 })
    smoothHarness.update()
    await nextTurn()
    assert.equal(smoothHarness.calls.preloads.length, 0)
  })

  it('maps cached lxlyric to LXLRC and current lrc to the tail extractor', async() => {
    const harness = createPreloadHarness()
    const url = deferred()
    harness.url = () => url.promise
    harness.currentLyrics.ttml = null
    harness.currentLyrics.lrc = '[02:29]<0,6000>Current fixture'
    harness.cached = async() => ({ lyric: '[00:20]Inferior line', lxlyric: '[00:02]<0,1000>Word fixture' })
    harness.update()
    await nextTurn()
    url.resolve('https://example.invalid/fixture.mp3')
    await nextTurn()
    assert.deepEqual(harness.calls.preloads[0].meta.aVocalSpans, [[150, 155]])
    assert.deepEqual(harness.calls.preloads[0].meta.bVocalSpans, [[2, 3]])
  })

  it('uses ready provider lyrics after a cache miss and clears the 1200ms timer', async() => {
    const harness = createPreloadHarness({ downloaded: true })
    const url = deferred()
    harness.url = () => url.promise
    harness.lyrics = async() => ({ lyric: '[00:02]Provider fixture' })
    harness.update()
    await nextTurn()
    assert.equal(harness.calls.cache[0], harness.nextTrack)
    assert.equal(harness.calls.lyrics[0].musicInfo, harness.info.musicInfo)
    assert.deepEqual(harness.calls.timerDelays, [1200])
    assert.equal(harness.timers.size, 0)
    assert.equal(harness.calls.clearedTimers.length, 1)
    url.resolve('https://example.invalid/fixture.mp3')
    await nextTurn()
    assert.deepEqual(harness.calls.preloads[0].meta.bVocalSpans, [[2, 6]])
    assert.deepEqual(harness.calls.updates, [])
  })

  it('updates the staged epoch once when provider lyrics arrive after preload returns', async() => {
    const harness = createPreloadHarness()
    const lyric = deferred()
    harness.lyrics = () => lyric.promise
    harness.update()
    await nextTurn()
    assert.equal(harness.calls.preloads.length, 1)
    assert.equal(Object.hasOwn(harness.calls.preloads[0].meta, 'bVocalSpans'), false)
    assert.deepEqual(harness.calls.updates, [])
    lyric.resolve({ lyric: '[offset:500]\n[00:02]Late fixture' })
    await nextTurn()
    harness.update()
    await nextTurn()
    assert.equal(harness.calls.preloads.length, 1)
    assert.deepEqual(harness.calls.updates, [{ nextEpoch: 2, bVocalSpans: [[1.5, 5.5]] }])
    assert.equal(harness.timers.size, 0)
  })

  it('updates only after the epoch returns when lyrics arrive during the preload IPC', async() => {
    const harness = createPreloadHarness()
    const lyric = deferred()
    const preload = deferred()
    harness.lyrics = () => lyric.promise
    harness.preload = () => preload.promise
    harness.update()
    await nextTurn()
    lyric.resolve({ lyric: '[00:02]Late fixture' })
    await nextTurn()
    assert.equal(Object.hasOwn(harness.calls.preloads[0].meta, 'bVocalSpans'), false)
    assert.deepEqual(harness.calls.updates, [])
    preload.resolve(19)
    await nextTurn()
    assert.deepEqual(harness.calls.updates, [{ nextEpoch: 19, bVocalSpans: [[2, 6]] }])
    assert.equal(harness.calls.preloads.length, 1)
  })

  for (const [reason, invalidate] of [
    ['seek cancellation', harness => harness.events.get('setProgress')(100)],
    ['track replacement', harness => { harness.state.playMusicInfo.musicInfo = { ...harness.nextTrack, id: 'track-c' } }],
    ['musicToggled cancellation', harness => harness.events.get('musicToggled')()],
    ['mixing', harness => { harness.phase.phase = 'mixing' }],
    ['disabled staging', harness => { harness.settings['player.gaplessPlayback'] = false; harness.settings['player.autoMixEnabled'] = false }],
  ]) {
    for (const preloadReady of [false, true]) {
      it(`ignores late lyrics after ${reason} with preloadReady=${preloadReady}`, async() => {
        const harness = createPreloadHarness()
        const lyric = deferred()
        const preload = deferred()
        harness.lyrics = () => lyric.promise
        harness.preload = () => preload.promise
        harness.update()
        await nextTurn()
        assert.equal(harness.calls.preloads.length, 1)
        if (preloadReady) {
          preload.resolve(2)
          await nextTurn()
        }
        invalidate(harness)
        lyric.resolve({ lyric: '[00:02]Stale fixture' })
        await nextTurn()
        preload.resolve(2)
        await nextTurn()
        assert.deepEqual(harness.calls.updates, [])
        assert.equal(harness.calls.preloads.length, 1)
        assert.equal(harness.timers.size, 0)
      })
    }
  }

  it('does not update without a staged epoch or non-empty late vocal spans', async() => {
    for (const [nextEpoch, text] of [[null, 'Fixture'], [2, '纯音乐，请欣赏']]) {
      const harness = createPreloadHarness()
      const lyric = deferred()
      harness.nextEpoch = nextEpoch
      harness.lyrics = () => lyric.promise
      harness.update()
      await nextTurn()
      lyric.resolve({ lyric: `[00:02]${text}` })
      await nextTurn()
      assert.equal(harness.calls.preloads.length, 1)
      assert.deepEqual(harness.calls.updates, [])
    }
  })

  it('never waits for a timed-out provider or updates its late lyrics', async() => {
    const harness = createPreloadHarness()
    const lyric = deferred()
    harness.lyrics = () => lyric.promise
    harness.update()
    await nextTurn()
    assert.equal(harness.calls.preloads.length, 1)
    assert.equal(Object.hasOwn(harness.calls.preloads[0].meta, 'bVocalSpans'), false)
    assert.deepEqual(harness.calls.updates, [])
    assert.deepEqual(harness.calls.timerDelays, [1200])
    assert.equal(harness.timers.size, 1)
    for (const callback of harness.timers.values()) callback()
    await nextTurn()
    assert.equal(harness.timers.size, 0)
    lyric.resolve({ lyric: '[00:02]Late fixture' })
    await nextTurn()
    assert.equal(harness.calls.preloads.length, 1)
    assert.equal(Object.hasOwn(harness.calls.preloads[0].meta, 'bVocalSpans'), false)
    assert.deepEqual(harness.calls.updates, [])
  })

  it('does not even wait for a slow SQLite cache read', async() => {
    const harness = createPreloadHarness()
    const cache = deferred()
    harness.cached = () => cache.promise
    harness.update()
    await nextTurn()
    assert.equal(harness.calls.preloads.length, 1)
    assert.equal(harness.calls.lyrics.length, 0)
    cache.resolve({ lyric: '[00:02]Late cached fixture' })
    await nextTurn()
    assert.equal(harness.calls.preloads.length, 1)
    assert.deepEqual(harness.calls.updates, [{ nextEpoch: 2, bVocalSpans: [[2, 6]] }])
  })

  it('tolerates cache/provider rejection without blocking audio or leaking timers', async() => {
    const harness = createPreloadHarness()
    harness.cached = async() => { throw new Error('cache unavailable') }
    harness.lyrics = async() => { throw new Error('provider unavailable') }
    harness.update()
    await nextTurn()
    assert.equal(harness.calls.preloads.length, 1)
    assert.equal(Object.hasOwn(harness.calls.preloads[0].meta, 'bVocalSpans'), false)
    assert.equal(harness.timers.size, 0)
  })

  it('does not look up lyrics or attach span keys when AutoMix is disabled', async() => {
    const harness = createPreloadHarness({ autoMixEnabled: false })
    harness.update()
    await nextTurn()
    assert.equal(harness.calls.cache.length, 0)
    assert.equal(harness.calls.lyrics.length, 0)
    assert.deepEqual(harness.calls.preloads[0].meta, { sameAlbum: false, durationHintMs: 180000 })
  })

  it('omits empty spans when lyrics contain no vocal content', async() => {
    const harness = createPreloadHarness()
    harness.currentLyrics.ttml = null
    harness.cached = async() => ({ lyric: '[00:00]纯音乐，请欣赏' })
    harness.update()
    await nextTurn()
    assert.deepEqual(harness.calls.preloads[0].meta, { sameAlbum: false, durationHintMs: 180000 })
  })

  it('rechecks generation after cache lookup before starting a provider', async() => {
    const harness = createPreloadHarness()
    const cache = deferred()
    const url = deferred()
    harness.cached = () => cache.promise
    harness.url = () => url.promise
    harness.update()
    await nextTurn()
    harness.events.get('setProgress')(100)
    cache.resolve(null)
    url.resolve('https://example.invalid/fixture.mp3')
    await nextTurn()
    assert.equal(harness.calls.lyrics.length, 0)
    assert.equal(harness.calls.preloads.length, 0)
  })

  it('ignores provider results after a seek invalidates the preload generation', async() => {
    const harness = createPreloadHarness()
    const lyric = deferred()
    const url = deferred()
    harness.lyrics = () => lyric.promise
    harness.url = () => url.promise
    harness.update()
    await nextTurn()
    harness.events.get('setProgress')(100)
    lyric.resolve({ lyric: '[00:02]Stale fixture' })
    url.resolve('https://example.invalid/fixture.mp3')
    await nextTurn()
    assert.equal(harness.calls.preloads.length, 0)
    assert.equal(harness.timers.size, 0)
  })

  it('rechecks generation after URL validation before refreshing or staging audio', async() => {
    const harness = createPreloadHarness({ autoMixEnabled: false })
    const check = deferred()
    harness.checkUrl = () => check.promise
    harness.update()
    await nextTurn()
    harness.events.get('setProgress')(100)
    check.resolve(false)
    await nextTurn()
    assert.equal(harness.calls.urls.length, 1)
    assert.equal(harness.calls.preloads.length, 0)
  })
})

describe('native handoff target retention', () => {
  for (const [audibleEpoch, retained] of [[1, false], [2, true], [3, false], [null, true]]) {
    it(`reconciles a cancelled target against audible epoch ${audibleEpoch}`, async() => {
      const harness = createPreloadHarness({ autoMixEnabled: false })
      harness.update()
      await nextTurn()
      const clear = deferred()
      harness.clear = () => clear.promise
      harness.events.get('setProgress')(100)
      clear.resolve(audibleEpoch)
      await nextTurn()
      assert.equal(harness.api.consumeStagedGaplessTarget(2), retained ? harness.info : null)
      assert.equal(harness.api.consumeStagedGaplessTarget(2), null)
    })
  }

  it('lets a transition consume its target while cancellation is still pending', async() => {
    const harness = createPreloadHarness()
    harness.update()
    await nextTurn()
    const clear = deferred()
    harness.clear = () => clear.promise
    const clearing = harness.api.clearStagedGaplessTarget()
    assert.equal(harness.api.consumeStagedGaplessTarget(2), harness.info)
    clear.resolve(2)
    await clearing
    assert.equal(harness.api.consumeStagedGaplessTarget(2), null)
  })

  it('keeps both the committed target and a newer preload created during cancellation', async() => {
    const harness = createPreloadHarness()
    harness.update()
    await nextTurn()
    const clear = deferred()
    harness.clear = () => clear.promise
    harness.events.get('setProgress')(100)
    harness.nextEpoch = 3
    harness.update()
    await nextTurn()
    clear.resolve(2)
    await nextTurn()
    assert.equal(harness.api.consumeStagedGaplessTarget(2), harness.info)
    assert.equal(harness.api.consumeStagedGaplessTarget(3), harness.info)
  })

  it('keeps staged targets when handoff music/queue updates reset only preload bookkeeping', async() => {
    const harness = createPreloadHarness()
    harness.update()
    await nextTurn()
    harness.gaplessTransitioning = true
    harness.events.get('musicToggled')()
    harness.state.playInfo.playIndex++
    harness.flushWatchers()
    assert.equal(harness.calls.clears.length, 0)
    assert.equal(harness.api.consumeStagedGaplessTarget(2), harness.info)
  })

  it('bounds retained targets to the newest eight and consumes older epochs with a hit', async() => {
    const harness = createPreloadHarness()
    harness.gaplessTransitioning = true
    for (let epoch = 2; epoch <= 11; epoch++) {
      harness.nextEpoch = epoch
      harness.events.get('musicToggled')()
      harness.update()
      await nextTurn()
    }
    assert.equal(harness.api.consumeStagedGaplessTarget(3), null)
    assert.equal(harness.api.consumeStagedGaplessTarget(4), harness.info)
    assert.equal(harness.api.consumeStagedGaplessTarget(8), harness.info)
    assert.equal(harness.api.consumeStagedGaplessTarget(7), null)
    assert.equal(harness.api.consumeStagedGaplessTarget(11), harness.info)
  })

  it('retains a committed target when a superseded preload IPC returns after reset', async() => {
    const harness = createPreloadHarness()
    const preload = deferred()
    harness.preload = () => preload.promise
    harness.audibleEpoch = 2
    harness.update()
    await nextTurn()
    harness.events.get('setProgress')(100)
    preload.resolve(2)
    await nextTurn()
    assert.equal(harness.calls.clears.length, 2)
    assert.equal(harness.api.consumeStagedGaplessTarget(2), harness.info)
  })

  it('does not let an older cancellation response discard a newer audible handoff', async() => {
    const harness = createPreloadHarness()
    harness.gaplessTransitioning = true
    harness.update()
    await nextTurn()
    harness.nextEpoch = 3
    harness.events.get('musicToggled')()
    harness.update()
    await nextTurn()
    const older = deferred()
    const newer = deferred()
    harness.clear = () => older.promise
    const clearingOlder = harness.api.clearStagedGaplessTarget()
    harness.clear = () => newer.promise
    const clearingNewer = harness.api.clearStagedGaplessTarget()
    newer.resolve(3)
    await clearingNewer
    older.resolve(2)
    await clearingOlder
    assert.equal(harness.api.consumeStagedGaplessTarget(3), harness.info)
  })
})

describe('AutoMix overlap preload guard', () => {
  for (const duration of [45, 50, 55]) {
    it(`defers the next preload for a ${duration}s track until mixing becomes idle`, async() => {
      const harness = createPreloadHarness({ duration, currentTime: 1, phase: 'mixing' })
      harness.update()
      await nextTurn()
      assert.equal(harness.calls.preloads.length, 0)
      harness.phase.phase = 'idle'
      harness.flushWatchers()
      await nextTurn()
      assert.equal(harness.calls.preloads.length, 1)
      harness.update()
      await nextTurn()
      assert.equal(harness.calls.preloads.length, 1)
    })
  }

  it('rechecks mixing after URL validation and retries as soon as the overlap ends', async() => {
    const harness = createPreloadHarness()
    const check = deferred()
    harness.checkUrl = () => check.promise
    harness.update()
    await nextTurn()
    harness.phase.phase = 'mixing'
    harness.flushWatchers()
    check.resolve(true)
    await nextTurn()
    assert.equal(harness.calls.preloads.length, 0)
    harness.phase.phase = 'idle'
    harness.flushWatchers()
    await nextTurn()
    assert.equal(harness.calls.preloads.length, 1)
  })

  it('keeps the style lookahead window when mixing ends early', async() => {
    const harness = createPreloadHarness({ duration: 50, currentTime: 1, phase: 'mixing', autoMixStyle: 'smooth' })
    harness.phase.phase = 'idle'
    harness.flushWatchers()
    await nextTurn()
    assert.equal(harness.calls.preloads.length, 0)
    harness.currentTime = 16
    harness.update()
    await nextTurn()
    assert.equal(harness.calls.preloads.length, 1)
  })
})

const compileRendererModule = (path) => ts.transpileModule(
  readFileSync(new URL(path, import.meta.url), 'utf8'),
  { compilerOptions: { module: ts.ModuleKind.CommonJS, target: ts.ScriptTarget.ES2022 } },
).outputText

const playerCode = compileRendererModule('../src/renderer/plugins/player/index.ts')

const createPlayerHarness = () => {
  const events = new Map()
  const handlers = new Map()
  const calls = []
  const api = {}
  const harness = {
    api, calls, handlers, now: 0,
    snapshot: { epoch: 1, status: 'playing', positionMs: 30000, durationMs: 200000, playbackRate: 1, volume: 1, muted: false, hasSource: true },
    emit: (name, payload) => {
      assert.ok(events.has(name), `Missing native listener: ${name}`)
      events.get(name)({ payload })
    },
  }
  const modules = {
    '@tauri-apps/api/core': {
      invoke: async(command, args) => {
        calls.push({ command, args })
        if (handlers.has(command)) return handlers.get(command)(args)
        if (command === 'audio_get_snapshot') return { ...harness.snapshot }
        if (command === 'audio_clear_next') return 2
        if (command === 'audio_load') return 3
        if (command === 'audio_pause') harness.snapshot.status = 'paused'
        if (command === 'audio_play') harness.snapshot.status = 'playing'
      },
    },
    '@tauri-apps/api/event': { listen: async(name, callback) => { events.set(name, callback); return () => events.delete(name) } },
    '@renderer/core/windowLifecycle': { onWindowFocus: () => {}, onWindowWake: () => {} },
  }
  harness.window = { __TAURI_INTERNALS__: {} }
  runInNewContext(playerCode, {
    exports: api,
    window: harness.window,
    console,
    performance: { now: () => harness.now },
    setTimeout, clearTimeout,
    require: (id) => {
      assert.ok(Object.hasOwn(modules, id), `Unexpected player import: ${id}`)
      return modules[id]
    },
  }, { filename: 'lyricVocalSpans.player.test.cjs' })
  api.createAudio()
  api.hydrateAudioSnapshot(harness.snapshot)
  harness.emit('audio_event', { canPlay: { epoch: 1, durationMs: 200000 } })
  return harness
}

describe('native next vocal span updates', () => {
  it('sends the locked camelCase IPC contract without waiting for a reply', async() => {
    const harness = createPlayerHarness()
    const update = deferred()
    harness.handlers.set('audio_update_next_vocal_spans', () => update.promise)
    const bVocalSpans = [[1.5, 2.5], [4, 6]]
    assert.equal(harness.api.updateNextVocalSpans(19, bVocalSpans), undefined)
    const calls = harness.calls.filter(call => call.command === 'audio_update_next_vocal_spans')
    assert.deepEqual(JSON.parse(JSON.stringify(calls)), [{
      command: 'audio_update_next_vocal_spans', args: { nextEpoch: 19, bVocalSpans },
    }])
    update.resolve()
    await nextTurn()
  })

  it('skips invalid epochs, empty spans and unavailable Tauri', () => {
    const harness = createPlayerHarness()
    for (const epoch of [0, -1, NaN, Infinity, -Infinity]) harness.api.updateNextVocalSpans(epoch, [[1, 2]])
    harness.api.updateNextVocalSpans(2, [])
    delete harness.window.__TAURI_INTERNALS__
    harness.api.updateNextVocalSpans(2, [[1, 2]])
    assert.deepEqual(harness.calls.filter(call => call.command === 'audio_update_next_vocal_spans'), [])
  })

  it('silently consumes update IPC failures', async() => {
    const harness = createPlayerHarness()
    harness.handlers.set('audio_update_next_vocal_spans', () => { throw new Error('IPC unavailable') })
    assert.equal(harness.api.updateNextVocalSpans(2, [[1, 2]]), undefined)
    await nextTurn()
    assert.equal(harness.calls.filter(call => call.command === 'audio_update_next_vocal_spans').length, 1)
  })
})

describe('native handoff epoch ownership', () => {
  for (const [event, subscribe] of [
    ['audio_gapless_transition', 'onGaplessTransition'],
    ['audio_automix_transition', 'onAutoMixTransition'],
  ]) {
    const transition = { fromEpoch: 1, toEpoch: 5, durationMs: 50000, positionMs: 4000, effectivePlaybackRate: 1.08 }

    for (const stop of ['setStop', 'setResource']) {
      it(`${event} rejects a non-consecutive handoff after ${stop} clears the source`, async() => {
        const harness = createPlayerHarness()
        let handoffs = 0
        harness.api[subscribe](() => handoffs++)
        harness.api[stop]('')
        harness.emit(event, transition)
        await nextTurn()
        assert.equal(handoffs, 0)
        assert.equal(harness.api.isEmpty(), true)
        assert.equal(harness.api.isLoaded(), false)
        assert.equal(harness.api.getDuration(), 0)
      })
    }

    it(`${event} rejects stale handoffs and events before and after a manual load returns epoch 6`, async() => {
      const harness = createPlayerHarness()
      const load = deferred()
      harness.handlers.set('audio_load', () => load.promise)
      harness.emit('audio_event', { paused: { epoch: 1 } })
      let handoffs = 0
      let playingEvents = 0
      let errors = 0
      harness.api[subscribe](() => handoffs++)
      harness.api.onPlaying(() => playingEvents++)
      harness.api.onError(() => errors++)
      harness.api.setResource('file:///new-fixture.mp3')
      for (const epoch of [1, 5]) {
        for (const name of ['loadStart', 'loadedData', 'canPlay', 'playing', 'paused', 'ended', 'emptied', 'error']) {
          harness.emit('audio_event', { [name]: { epoch, durationMs: 90000 } })
        }
      }
      harness.emit('audio_progress', { progress: { epoch: 5, positionMs: 40000, durationMs: 90000 } })
      harness.emit(event, transition)
      harness.snapshot.epoch = 5
      await harness.api.syncAudioClockFromSnapshot(true)
      assert.equal(handoffs, 0)
      assert.equal(playingEvents, 0)
      assert.equal(errors, 0)
      assert.equal(harness.api.isEmpty(), false)
      assert.equal(harness.api.isLoaded(), false)
      assert.equal(harness.api.getCurrentTime(), 0)
      assert.equal(harness.api.getDuration(), 0)
      assert.equal(harness.calls.filter(call => call.command === 'audio_get_snapshot').length, 0)
      load.resolve(6)
      await nextTurn()
      harness.emit(event, transition)
      harness.emit(event, { ...transition, toEpoch: 6 })
      assert.equal(handoffs, 0)
      assert.equal(playingEvents, 0)
      assert.equal(errors, 0)
      assert.equal(harness.api.isEmpty(), false)
      harness.emit(event, { ...transition, fromEpoch: 6, toEpoch: 9 })
      assert.equal(handoffs, 1)
    })

    it(`${event} accepts epoch 1 -> 5 and uses epoch 5 for the next handoff`, () => {
      const harness = createPlayerHarness()
      let handoffs = 0
      harness.api[subscribe](() => handoffs++)
      harness.emit(event, transition)
      assert.equal(handoffs, 1)
      assert.equal(harness.api.getDuration(), 50)
      harness.emit('audio_event', { canPlay: { epoch: 1, durationMs: 90000 } })
      harness.emit(event, transition)
      harness.emit(event, { ...transition, fromEpoch: 1, toEpoch: 9 })
      assert.equal(handoffs, 1)
      assert.equal(harness.api.getDuration(), 50)
      harness.emit(event, { ...transition, fromEpoch: 5, toEpoch: 9 })
      assert.equal(handoffs, 2)
    })

    it(`${event} accepts epoch 1 -> 5 after Paused(5) while rejecting unrelated origins`, () => {
      const harness = createPlayerHarness()
      let handoffs = 0
      harness.api[subscribe](() => handoffs++)
      harness.emit('audio_event', { paused: { epoch: 5 } })
      harness.emit(event, { ...transition, fromEpoch: 4 })
      assert.equal(handoffs, 0)
      harness.emit(event, transition)
      assert.equal(handoffs, 1)
      assert.equal(harness.api.isPaused(), true)
      assert.equal(harness.api.isPlayingNow(), false)
      const position = harness.api.getCurrentTime()
      harness.now += 1000
      assert.equal(harness.api.getCurrentTime(), position)
      harness.emit(event, { ...transition, fromEpoch: 5, toEpoch: 9 })
      assert.equal(handoffs, 2)
      assert.equal(harness.api.isPaused(), true)
    })

    it(`${event} hydrates epoch 5 on wake and accepts only its successor`, () => {
      const harness = createPlayerHarness()
      let handoffs = 0
      harness.api[subscribe](() => handoffs++)
      harness.api.hydrateAudioSnapshot({ ...harness.snapshot, epoch: 5 })
      harness.emit(event, transition)
      assert.equal(handoffs, 0)
      harness.emit(event, { ...transition, fromEpoch: 5, toEpoch: 9 })
      assert.equal(handoffs, 1)
      harness.emit(event, transition)
      assert.equal(handoffs, 1)
    })

    it(`${event} still delivers an in-flight handoff after a clock snapshot observes its epoch`, async() => {
      const harness = createPlayerHarness()
      let handoffs = 0
      harness.api[subscribe](() => handoffs++)
      harness.snapshot.epoch = 5
      await harness.api.syncAudioClockFromSnapshot(true)
      harness.emit(event, transition)
      harness.emit(event, transition)
      assert.equal(handoffs, 1)
      harness.emit(event, { ...transition, fromEpoch: 5, toEpoch: 9 })
      assert.equal(handoffs, 2)
    })

    it(`${event} replays only the new source events that precede the load reply`, async() => {
      const harness = createPlayerHarness()
      const load = deferred()
      harness.handlers.set('audio_load', () => load.promise)
      harness.emit('audio_event', { paused: { epoch: 1 } })
      let handoffs = 0
      let playingEvents = 0
      harness.api[subscribe](() => handoffs++)
      harness.api.onPlaying(() => playingEvents++)
      harness.api.setResource('file:///new-fixture.mp3')
      harness.emit('audio_event', { loadStart: { epoch: 6 } })
      harness.emit('audio_event', { canPlay: { epoch: 6, durationMs: 70000 } })
      harness.emit('audio_event', { playing: { epoch: 6 } })
      harness.emit('audio_event', { paused: { epoch: 6 } })
      assert.equal(playingEvents, 0)
      load.resolve(6)
      await nextTurn()
      assert.equal(playingEvents, 1)
      assert.equal(harness.api.isLoaded(), true)
      assert.equal(harness.api.getDuration(), 70)
      assert.equal(harness.api.isPaused(), true)
      harness.emit(event, { ...transition, fromEpoch: 6, toEpoch: 9 })
      assert.equal(handoffs, 1)
      assert.equal(harness.api.isPaused(), true)
    })

    it(`${event} keeps a newer manual load protected when an older load resolves`, async() => {
      const harness = createPlayerHarness()
      const older = deferred()
      const newer = deferred()
      harness.handlers.set('audio_load', ({ src }) => src.endsWith('older.mp3') ? older.promise : newer.promise)
      let handoffs = 0
      harness.api[subscribe](() => handoffs++)
      harness.api.setResource('file:///older.mp3')
      await nextTurn()
      harness.api.setResource('file:///newer.mp3')
      older.resolve(6)
      await nextTurn()
      harness.emit(event, { ...transition, fromEpoch: 6, toEpoch: 9 })
      assert.equal(handoffs, 0)
      newer.resolve(10)
      await nextTurn()
      harness.emit(event, { ...transition, fromEpoch: 10, toEpoch: 12 })
      assert.equal(handoffs, 1)
    })
  }
})

describe('native handoff playback intent', () => {
  for (const [event, subscribe, start] of [
    ['audio_gapless_transition', 'onGaplessTransition', 0],
    ['audio_automix_transition', 'onAutoMixTransition', 4],
  ]) {
    const transition = { fromEpoch: 1, toEpoch: 2, durationMs: 50000, positionMs: 4000, effectivePlaybackRate: 1.08 }

    it(`${event} keeps an in-flight pause and its clock frozen`, async() => {
      const harness = createPlayerHarness()
      const pause = deferred()
      harness.handlers.set('audio_pause', () => pause.promise)
      let playingEvents = 0
      let pauseEvents = 0
      let handoffs = 0
      harness.api.onPlaying(() => playingEvents++)
      harness.api.onPause(() => pauseEvents++)
      harness.api[subscribe](() => handoffs++)
      harness.api.setPause()
      await nextTurn()
      harness.emit(event, transition)
      harness.emit('audio_event', { playing: { epoch: 2 } })
      harness.emit('audio_event', { paused: { epoch: 2 } })
      assert.equal(handoffs, 1)
      assert.equal(playingEvents, 0)
      assert.equal(pauseEvents, 1)
      assert.equal(harness.api.isPlayingNow(), false)
      assert.equal(harness.api.isPaused(), true)
      assert.equal(harness.api.getDuration(), 50)
      assert.equal(harness.api.getCurrentTime(), start)
      harness.now += 1000
      assert.equal(harness.api.getCurrentTime(), start)
      Object.assign(harness.snapshot, { status: 'paused', positionMs: start * 1000, durationMs: 50000 })
      pause.resolve()
      await nextTurn()
      assert.equal(harness.api.isPlayingNow(), false)
      assert.equal(harness.calls.filter(call => call.command === 'audio_play').length, 0)
    })

    it(`${event} accepts metadata after the only Paused event already advanced the epoch`, () => {
      const harness = createPlayerHarness()
      let handoffs = 0
      let pauseEvents = 0
      harness.api[subscribe](() => handoffs++)
      harness.api.onPause(() => pauseEvents++)
      harness.emit('audio_event', { paused: { epoch: 2 } })
      harness.emit(event, transition)
      harness.emit(event, transition)
      assert.equal(handoffs, 1)
      assert.equal(pauseEvents, 1)
      assert.equal(harness.api.isPlayingNow(), false)
      harness.now += 1000
      assert.equal(harness.api.getCurrentTime(), start)
      assert.equal(harness.api.getDuration(), 50)
    })

    it(`${event} keeps the clock advancing during uninterrupted playback`, () => {
      const harness = createPlayerHarness()
      harness.emit(event, transition)
      assert.equal(harness.api.isPlayingNow(), true)
      harness.now += 1000
      assert.equal(harness.api.getCurrentTime(), start + (start ? 1.08 : 1))
    })
  }

  it('reconciles native state once if the final pause command produces no Paused event', async() => {
    const harness = createPlayerHarness()
    let pauses = 0
    harness.handlers.set('audio_pause', () => {
      if (++pauses === 2) harness.snapshot.status = 'paused'
    })
    harness.api.setPause()
    await nextTurn()
    assert.equal(pauses, 2)
    assert.equal(harness.calls.filter(call => call.command === 'audio_get_snapshot').length, 2)
    assert.equal(harness.api.isPaused(), true)
    harness.now += 1000
    assert.equal(harness.api.getCurrentTime(), 30)
  })

  it('bounds reconciliation to one correction even if native state keeps disagreeing', async() => {
    const harness = createPlayerHarness()
    harness.handlers.set('audio_pause', () => {})
    harness.api.setPause()
    await nextTurn()
    assert.equal(harness.calls.filter(call => call.command === 'audio_pause').length, 2)
    assert.equal(harness.api.isPlayingNow(), false)
  })

  it('keeps the latest play intent across an earlier pause and handoff', async() => {
    const harness = createPlayerHarness()
    const pause = deferred()
    harness.handlers.set('audio_pause', () => pause.promise)
    harness.api.setPause()
    await nextTurn()
    harness.api.setPlay()
    harness.emit('audio_event', { paused: { epoch: 2 } })
    harness.emit('audio_automix_transition', { fromEpoch: 1, toEpoch: 2, durationMs: 50000, positionMs: 4000, effectivePlaybackRate: 1 })
    assert.equal(harness.api.isPlayingNow(), true)
    pause.resolve()
    await nextTurn()
    assert.equal(harness.api.isPlayingNow(), true)
    assert.equal(harness.calls.filter(call => call.command === 'audio_play').length, 1)
  })

  it('does not apply a snapshot belonging to a superseded toggle or resource', async() => {
    const harness = createPlayerHarness()
    const snapshot = deferred()
    harness.handlers.set('audio_get_snapshot', () => snapshot.promise)
    harness.api.setPause()
    await nextTurn()
    harness.api.setResource('file:///new-fixture.mp3')
    snapshot.resolve({ ...harness.snapshot, status: 'playing', positionMs: 60000 })
    await nextTurn()
    assert.equal(harness.api.getCurrentTime(), 0)
    assert.equal(harness.api.isPlayingNow(), false)
  })

  it('ignores a pending handoff belonging to the resource that was stopped', async() => {
    const harness = createPlayerHarness()
    let handoffs = 0
    harness.api.onGaplessTransition(() => handoffs++)
    harness.api.setStop()
    harness.emit('audio_gapless_transition', { fromEpoch: 1, toEpoch: 2, durationMs: 50000 })
    await nextTurn()
    assert.equal(handoffs, 0)
    assert.equal(harness.api.isPlayingNow(), false)
    assert.equal(harness.api.isLoaded(), false)
  })

  for (const terminal of ['ended', 'emptied', 'error']) {
    it(`releases the previous pause intent after ${terminal}`, async() => {
      const harness = createPlayerHarness()
      harness.api.setPause()
      await nextTurn()
      harness.emit('audio_event', { [terminal]: { epoch: 1 } })
      harness.emit('audio_event', { playing: { epoch: 2 } })
      harness.emit('audio_automix_transition', { fromEpoch: 2, toEpoch: 3, durationMs: 50000, positionMs: 4000, effectivePlaybackRate: 1 })
      assert.equal(harness.api.isPlayingNow(), true)
      assert.equal(harness.api.isPaused(), false)
    })
  }

  it('releases the previous pause intent when setting a new resource', async() => {
    const harness = createPlayerHarness()
    harness.api.setPause()
    await nextTurn()
    harness.api.setResource('file:///next-fixture.mp3')
    await nextTurn()
    harness.emit('audio_event', { playing: { epoch: 3 } })
    harness.emit('audio_automix_transition', { fromEpoch: 3, toEpoch: 4, durationMs: 50000, positionMs: 4000, effectivePlaybackRate: 1 })
    assert.equal(harness.api.isPlayingNow(), true)
  })

  it('hydrates clock interpolation with effective playbackRate while retaining the user rate separately', () => {
    const harness = createPlayerHarness()
    harness.api.hydrateAudioSnapshot({ ...harness.snapshot, playbackRate: 1.08, userPlaybackRate: 1.25 })
    harness.now += 1000
    assert.equal(harness.api.getCurrentTime(), 31.08)
    assert.equal(harness.api.getPlaybackRate(), 1.08)
  })

  it('returns the audible epoch from clear_next and null when IPC is unavailable', async() => {
    const harness = createPlayerHarness()
    assert.equal(await harness.api.clearPreloadNextAudio(), 2)
    harness.handlers.set('audio_clear_next', () => { throw new Error('IPC unavailable') })
    assert.equal(await harness.api.clearPreloadNextAudio(), null)
    delete harness.window.__TAURI_INTERNALS__
    assert.equal(await harness.api.clearPreloadNextAudio(), null)
  })
})

const actionCode = compileRendererModule('../src/renderer/core/player/action.ts')

const createActionHarness = ({ paused = false, userPlaybackRate = 1.25, effectiveRate = 1.08 } = {}) => {
  const track = (id) => ({ id, name: id, singer: 'Fixture', source: 'local', interval: '00:50', meta: { albumName: 'Fixture album', filePath: `${id}.mp3` } })
  const current = track('track-a')
  const next = track('track-b')
  const state = {
    isPlay: { value: !paused },
    lastTrackSwitchDir: { value: 'prev' },
    playedList: [],
    playInfo: { playerListId: 'library', playerPlayIndex: 0, playIndex: 0 },
    playMusicInfo: { listId: 'library', musicInfo: current, isTempPlay: false },
    tempPlayList: [],
    playerList: [current, next],
    playerListRevision: { value: 0 },
    musicInfo: { id: current.id, pic: null, lrc: null },
  }
  const calls = { play: [], events: [], progress: [], covers: [], lyrics: [], commands: [], snapshots: [] }
  const settings = { 'player.playbackRate': 1, 'player.volume': 1, 'player.isMute': false, 'player.togglePlayMethod': 'listLoop' }
  const harness = {
    state, calls, settings, paused,
    target: { musicInfo: next, listId: 'library', isTempPlay: false },
    fullState: {
      active: true, currentTrack: next, currentListId: 'library', listId: 'library',
      playerPlayIndex: 1, playIndex: 1, isTempPlay: false, tempPlayList: [], picUrl: '',
      snapshot: { status: 'playing', positionMs: 4000, durationMs: 50000, playbackRate: effectiveRate, userPlaybackRate, volume: 1, muted: false, hasSource: true },
    },
  }
  const modules = {
    '@tauri-apps/api/core': { invoke: async(command, args) => { calls.commands.push({ command, args }); return command === 'player_get_full_state' ? harness.fullState : undefined } },
    '@renderer/plugins/player': {
      hydrateAudioSnapshot: (snapshot) => calls.snapshots.push(snapshot),
      isEmpty: () => false, isPaused: () => harness.paused,
      setPause: () => {}, setPlay: () => {}, setResource: () => {}, setStop: () => {},
    },
    '@renderer/store/player/state': state,
    '@renderer/store': { qualityList: { value: [] } },
    '@renderer/store/player/action': {
      getList: () => state.playerList,
      setPlayerList: (tracks) => state.playerList.splice(0, state.playerList.length, ...tracks),
      setPlayMusicInfo: (listId, musicInfo, isTempPlay) => {
        Object.assign(state.playMusicInfo, { listId, musicInfo, isTempPlay })
        state.musicInfo.id = musicInfo.id
        if (harness.onMusicToggled) harness.onMusicToggled()
      },
      setMusicInfo: (info) => Object.assign(state.musicInfo, info),
      setPlay: (value) => { calls.play.push(value); state.isPlay.value = value },
      setAllStatus: () => {}, setLyricLoading: () => {},
      removeTempPlayList: (index) => state.tempPlayList.splice(index, 1),
      setPlayListId: (listId) => { state.playInfo.playerListId = listId },
    },
    '@renderer/store/player/playProgress': { setProgress: (time, duration) => calls.progress.push([time, duration]) },
    '@renderer/store/setting': { appSetting: settings },
    '../music/index': {
      getPicPath: async(options) => { calls.covers.push(options); return 'cover-b' },
      getLyricInfo: async(options) => {
        calls.lyrics.push(options)
        return { lyric: '[00:04]Vocal fixture', tlyric: null, lxlyric: null, rlyric: null, ttml: null, isOverride: false }
      },
    },
    '@renderer/utils/audioProxy': {},
    '../music/online': {},
    '../music/lyricProvider': { warmUpLyricConnections: () => {} },
    '@renderer/core/windowLifecycle': { onWindowWake: () => {}, recordForegroundActivity: () => {} },
    './utils': {},
    '@renderer/utils/message': { requestMsg: {} },
    '@renderer/utils/index': {},
    '@common/utils/common': { parsePlayTimeInterval: () => 50 },
    '@renderer/store/list/action': { getListMusics: async() => state.playerList },
    '@renderer/store/library/pendingUnlike': {},
    '@renderer/store/list/state': { loveList: { id: 'love' } },
    '@renderer/core/dislikeList': {},
  }
  const api = {}
  let timerId = 0
  runInNewContext(actionCode, {
    exports: api, console,
    setTimeout: () => ++timerId, clearTimeout: () => {},
    window: {
      __TAURI_INTERNALS__: {},
      lx: { isPlayedStop: false },
      app_event: Object.fromEntries(['play', 'picUpdated', 'lyricUpdated'].map(name => [name, () => calls.events.push(name)])),
    },
    require: (id) => {
      assert.ok(Object.hasOwn(modules, id), `Unexpected action import: ${id}`)
      return modules[id]
    },
  }, { filename: 'lyricVocalSpans.action.test.cjs' })
  harness.api = api
  api.setQueueSyncEnabled(true)
  return harness
}

describe('handoff UI state and wake hydration', () => {
  for (const paused of [true, false]) {
    it(`updates handoff metadata, lyrics, queue and progress with paused=${paused}`, async() => {
      const harness = createActionHarness({ paused })
      harness.api.applyGaplessTransition(harness.target, 50, 4)
      await nextTurn()
      assert.equal(harness.state.playMusicInfo.musicInfo.id, 'track-b')
      assert.equal(harness.state.musicInfo.pic, 'cover-b')
      assert.equal(harness.state.musicInfo.lrc, '[00:04]Vocal fixture')
      assert.deepEqual(harness.calls.progress, [[4, 50]])
      assert.deepEqual(harness.calls.play, [!paused])
      assert.equal(harness.calls.events.filter(name => name === 'play').length, paused ? 0 : 1)
      assert.equal(harness.calls.commands.find(call => call.command === 'player_sync_queue').args.payload.currentTrack.id, 'track-b')
      assert.equal(harness.api.isGaplessTransitioning(), false)
    })
  }

  it('preserves a pause issued synchronously by a musicToggled listener', () => {
    const harness = createActionHarness()
    harness.onMusicToggled = () => {
      assert.equal(harness.api.isGaplessTransitioning(), true)
      assert.equal(harness.api.getSeamlessTransitionStartTime(), 4)
      harness.paused = true
    }
    harness.api.applyGaplessTransition(harness.target, 50, 4)
    assert.deepEqual(harness.calls.play, [false])
    assert.equal(harness.calls.events.includes('play'), false)
  })

  for (const [userPlaybackRate, expected] of [[1.25, 1.25], [undefined, 1.08], [0, 1.08], [-1, 1.08], [NaN, 1.08], [Infinity, 1.08]]) {
    it(`restores user rate ${userPlaybackRate} with effective-rate fallback ${expected}`, async() => {
      const harness = createActionHarness()
      harness.fullState.snapshot.userPlaybackRate = userPlaybackRate
      assert.equal(await harness.api.hydrateWakeState(), true)
      assert.equal(harness.settings['player.playbackRate'], expected)
      assert.equal(harness.calls.snapshots[0].playbackRate, 1.08)
      assert.deepEqual(harness.calls.progress, [[4, 50]])
    })
  }

  it('keeps the stored setting if both snapshot rates are invalid', async() => {
    const harness = createActionHarness({ userPlaybackRate: NaN, effectiveRate: Infinity })
    assert.equal(await harness.api.hydrateWakeState(), true)
    assert.equal(harness.settings['player.playbackRate'], 1)
  })
})
