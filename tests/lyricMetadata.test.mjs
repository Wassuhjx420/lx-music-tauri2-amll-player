import assert from 'node:assert/strict'
import { describe, it } from 'node:test'
import { readFileSync } from 'node:fs'
import { getEventListeners } from 'node:events'
import { runInNewContext } from 'node:vm'
import ts from 'typescript'
import { LruCache } from '../src/renderer/utils/lruCache.ts'
import {
  isBoilerplatePureMusic,
  isPureMusicLine,
  removeLrcDisplayMetadata,
} from '../src/renderer/core/music/lyricMetadata.ts'

describe('lyricMetadata.isPureMusicLine', () => {
  it('recognizes pure-music boilerplate variants', () => {
    assert.equal(isPureMusicLine('纯音乐，请欣赏'), true)
    assert.equal(isPureMusicLine('此歌曲为没有填词的纯音乐'), true)
    assert.equal(isPureMusicLine('instrumental'), true)
    assert.equal(isPureMusicLine('暂无歌词'), true)
    assert.equal(isPureMusicLine('没有填词'), true)
  })

  it('does not treat real lyrics or empty input as pure-music boilerplate', () => {
    assert.equal(isPureMusicLine('这是一首很温柔的歌'), false)
    assert.equal(isPureMusicLine(''), false)
    assert.equal(isPureMusicLine(null), false)
  })
})

describe('lyricMetadata.isBoilerplatePureMusic', () => {
  it('detects sources made only of metadata headers and pure-music notice', () => {
    const source = [
      '[ti:夜曲]',
      '[ar:周杰伦]',
      '[00:00.00]纯音乐，请欣赏',
      '[00:04.00]//',
    ].join('\n')
    assert.equal(isBoilerplatePureMusic(source), true)
  })

  it('returns false when any real lyric line exists', () => {
    const source = [
      '[00:00.00]纯音乐，请欣赏',
      '[00:05.00]一群嗜血的蚂蚁',
    ].join('\n')
    assert.equal(isBoilerplatePureMusic(source), false)
  })

  it('handles empty input safely', () => {
    assert.equal(isBoilerplatePureMusic(''), false)
    assert.equal(isBoilerplatePureMusic(null), false)
  })
})

describe('lyricMetadata.removeLrcDisplayMetadata', () => {
  it('strips standalone metadata tags but keeps functional [offset:] tags', () => {
    const source = [
      '[ti:Song]',
      '[ar:Artist]',
      '[offset:500]',
      '[00:01.00]First lyric line',
      '[00:02.00]Second lyric line',
    ].join('\n')
    const result = removeLrcDisplayMetadata(source)
    assert.equal(result?.includes('[ti:Song]'), false)
    assert.equal(result?.includes('[ar:Artist]'), false)
    assert.equal(result?.includes('[offset:500]'), true)
    assert.equal(result?.includes('[00:01.00]First lyric line'), true)
  })

  it('strips contiguous initial production credits while keeping lyric content', () => {
    const source = [
      '[00:00.00]作词：甲',
      '[00:01.00]作曲：乙',
      '[00:02.00]编曲：丙',
      '[00:15.00]第一句歌词',
      '[00:20.00]第二句歌词',
    ].join('\n')
    const result = removeLrcDisplayMetadata(source)
    assert.equal(result?.includes('作词'), false)
    assert.equal(result?.includes('作曲'), false)
    assert.equal(result?.includes('编曲'), false)
    assert.equal(result?.includes('第一句歌词'), true)
    assert.equal(result?.includes('第二句歌词'), true)
  })

  it('strips compound credit labels such as 配唱制作人 and 母带工程师', () => {
    const source = [
      '[00:00.00]配唱制作人：甲',
      '[00:01.00]母带工程师：乙',
      '[00:10.00]正文',
    ].join('\n')
    const result = removeLrcDisplayMetadata(source) ?? ''
    assert.equal(result.includes('配唱制作人'), false)
    assert.equal(result.includes('母带工程师'), false)
    assert.equal(result.trim(), '[00:10.00]正文')
  })

  it('keeps dialogue lines and isolated generic colon lines intact', () => {
    const dialogue = '[00:01.00]我：你好[00:02.00]你：再见'
    assert.equal(removeLrcDisplayMetadata(dialogue), dialogue)

    const singleGeneric = '[00:01.00]备注：这是一句歌词\n[00:02.00]第二句'
    assert.equal(removeLrcDisplayMetadata(singleGeneric), singleGeneric)
  })

  it('preserves inline word-timing tags in lyric lines', () => {
    const source = [
      '[00:00.00]作词：甲',
      '[00:01.00][00:00.00]<0,300>Hello <300,400>world',
    ].join('\n')
    const result = removeLrcDisplayMetadata(source) ?? ''
    assert.equal(result.includes('作词'), false)
    assert.equal(result.trim(), '[00:01.00][00:00.00]<0,300>Hello <300,400>world')
  })

  it('collapses pure-music payloads to an empty string', () => {
    const source = '[ti:Pure]\n[00:00.00]纯音乐，请欣赏\n[00:05.00]纯音乐，请欣赏'
    assert.equal(removeLrcDisplayMetadata(source), '')
  })

  it('strips UTF-8 BOM and returns empty when no timed text remains', () => {
    assert.equal(removeLrcDisplayMetadata('\uFEFF[00:00.00]   \n[00:01.00]'), '')
  })

  it('returns the original string unchanged when no metadata is present', () => {
    const source = '[00:01.00]歌詞一\r\n[00:02.00]歌詞二'
    assert.equal(removeLrcDisplayMetadata(source), source)
  })

  it('forwards nullish inputs untouched', () => {
    assert.equal(removeLrcDisplayMetadata(null), null)
    assert.equal(removeLrcDisplayMetadata(undefined), undefined)
  })
})

// Exercise the real resolver with isolated SDK/lifecycle dependencies, without
// importing the renderer's Vue/Tauri runtime or making any network requests.
const resolverCode = ts.transpileModule(
  readFileSync(new URL('../src/renderer/core/metadataResolver.ts', import.meta.url), 'utf8'),
  { compilerOptions: { module: ts.ModuleKind.CommonJS, target: ts.ScriptTarget.ES2022 } },
).outputText

const metadataCases = [
  {
    name: 'artist',
    endpoint: 'singer',
    invoke: (api, options) => api.resolveArtistAcrossSources('Artist', options),
    match: { id: 'artist-match', name: 'Artist' },
  },
  {
    name: 'album',
    endpoint: 'album',
    invoke: (api, options) => api.resolveAlbumAcrossSources({ albumName: 'Album', singer: 'Artist', ...options }),
    match: { id: 'album-match', name: 'Album', author: 'Artist' },
  },
  {
    name: 'track',
    endpoint: 'musicSearch',
    invoke: (api, options) => api.resolveTrackCandidatesForSource({
      id: 'local-track', source: 'local', name: 'Track', singer: 'Artist', meta: {},
    }, 'wy', options),
    match: { id: 'track-match', source: 'wy', name: 'Track', singer: 'Artist', meta: {} },
  },
]

const createMetadataHarness = (testCase) => {
  let now = 0
  const calls = []
  const hooks = {}
  const harness = {
    calls,
    hooks,
    search: async() => ({ list: [] }),
    advance: (ms) => { now += ms },
  }
  const sdk = Object.fromEntries(['wy', 'tx', 'kg', 'kw', 'mg'].map(source => [source, {
    [testCase.endpoint]: {
      search: async(query) => {
        calls.push({ source, query })
        return harness.search(source, query)
      },
    },
  }]))
  const modules = {
    '@renderer/core/windowLifecycle': {
      onForegroundMemoryTrim: (callback) => { hooks.trim = callback },
      onWindowDeepSleep: (callback) => { hooks.sleep = callback },
    },
    '@renderer/utils': { toNewMusicInfo: value => value },
    '@renderer/utils/lruCache': { LruCache },
    '@renderer/utils/musicSdk': { default: sdk },
    // Plain ASCII fixtures only: matching normalization itself is not under test.
    '@renderer/core/music/lyricProvider': {
      normalizeAlbumForCompare: value => (value ?? '').toLowerCase().replace(/\W/g, ''),
      sanitizeSearchQuery: value => value.trim(),
      splitArtists: value => (value ?? '').toLowerCase().split(/\s*[&,/]\s*/).filter(Boolean),
    },
  }
  const api = {}
  runInNewContext(resolverCode, {
    exports: api,
    Date: { now: () => now },
    require: (id) => {
      assert.ok(Object.hasOwn(modules, id), `Unexpected resolver import: ${id}`)
      return modules[id]
    },
  }, { filename: 'metadataResolver.test.cjs' })
  harness.api = api
  harness.sdk = sdk
  harness.resolve = options => testCase.invoke(api, options)
  harness.assertMissing = (value) => {
    if (testCase.name === 'track') assert.equal(value.length, 0)
    else assert.equal(value, null)
  }
  harness.assertMatch = (value) => {
    const target = testCase.name === 'track' ? value[0] : value
    assert.equal(target?.id, testCase.match.id)
  }
  return harness
}

const deferred = () => {
  let finish
  const promise = new Promise((resolve) => { finish = resolve })
  return { promise, resolve: finish }
}

for (const testCase of metadataCases) {
  describe(`metadataResolver.${testCase.name}`, () => {
    it('never caches a negative result after a partial outage', async() => {
      const harness = createMetadataHarness(testCase)
      harness.search = async(source, query) => {
        if (source === 'wy' && (testCase.name !== 'track' || query.includes('artist'))) {
          throw new Error('transient outage')
        }
        return { list: [] }
      }
      harness.assertMissing(await harness.resolve())
      const attempts = harness.calls.length
      assert.ok(attempts > 1)
      harness.search = async() => ({ list: [testCase.match] })
      harness.assertMatch(await harness.resolve())
      assert.ok(harness.calls.length > attempts)
    })

    it('expires negative entries at exactly three minutes', async() => {
      const harness = createMetadataHarness(testCase)
      harness.assertMissing(await harness.resolve())
      const attempts = harness.calls.length
      harness.search = async() => ({ list: [testCase.match] })
      harness.advance(3 * 60 * 1000 - 1)
      harness.assertMissing(await harness.resolve())
      assert.equal(harness.calls.length, attempts)
      harness.advance(1)
      harness.assertMatch(await harness.resolve())
      assert.ok(harness.calls.length > attempts)
    })

    it('retains positive entries without a TTL and exports a working clear function', async() => {
      const harness = createMetadataHarness(testCase)
      harness.search = async() => ({ list: [testCase.match] })
      harness.assertMatch(await harness.resolve())
      const attempts = harness.calls.length
      harness.advance(24 * 60 * 60 * 1000)
      harness.search = async() => ({ list: [] })
      harness.assertMatch(await harness.resolve())
      assert.equal(harness.calls.length, attempts)
      harness.api.clearMetadataResolverCaches()
      harness.assertMissing(await harness.resolve())
      assert.ok(harness.calls.length > attempts)
    })

    it('shares same-key searches, isolates caller aborts, and removes every listener', async() => {
      const harness = createMetadataHarness(testCase)
      const gate = deferred()
      const started = deferred()
      harness.search = async() => {
        started.resolve()
        await gate.promise
        return { list: [testCase.match] }
      }
      const controller = new AbortController()
      const survivor = new AbortController()
      const first = harness.resolve({ signal: controller.signal })
      const second = harness.resolve({ signal: survivor.signal })
      const third = harness.resolve()
      await started.promise
      assert.equal(harness.calls.length, 1)
      assert.equal(getEventListeners(controller.signal, 'abort').length, 1)
      assert.equal(getEventListeners(survivor.signal, 'abort').length, 1)
      controller.abort()
      harness.assertMissing(await first)
      assert.equal(getEventListeners(controller.signal, 'abort').length, 0)
      gate.resolve()
      harness.assertMatch(await second)
      harness.assertMatch(await third)
      assert.equal(getEventListeners(survivor.signal, 'abort').length, 0)
      const attempts = harness.calls.length
      harness.assertMatch(await harness.resolve())
      assert.equal(harness.calls.length, attempts)
    })

    it('returns immediately for an already-aborted signal, even on a cache hit', async() => {
      const harness = createMetadataHarness(testCase)
      const controller = new AbortController()
      controller.abort()
      harness.assertMissing(await harness.resolve({ signal: controller.signal }))
      assert.equal(harness.calls.length, 0)
      harness.search = async() => ({ list: [testCase.match] })
      harness.assertMatch(await harness.resolve())
      const attempts = harness.calls.length
      harness.assertMissing(await harness.resolve({ signal: controller.signal }))
      assert.equal(harness.calls.length, attempts)
      assert.equal(getEventListeners(controller.signal, 'abort').length, 0)
    })

    it('bypasses both cache and single-flight when skipCache is true', async() => {
      const harness = createMetadataHarness(testCase)
      const gate = deferred()
      const bothStarted = deferred()
      harness.search = async() => {
        if (harness.calls.length === 2) bothStarted.resolve()
        await gate.promise
        return { list: [testCase.match] }
      }
      const shared = harness.resolve()
      const bypass = harness.resolve({ skipCache: true })
      await bothStarted.promise
      assert.equal(harness.calls.length, 2)
      gate.resolve()
      harness.assertMatch(await shared)
      harness.assertMatch(await bypass)
      const attempts = harness.calls.length
      harness.assertMatch(await harness.resolve({ skipCache: true }))
      assert.ok(harness.calls.length > attempts)
    })

    it('cleans up rejected flights and abort listeners before retrying', async() => {
      const harness = createMetadataHarness(testCase)
      const endpoint = harness.sdk.wy[testCase.endpoint]
      Object.defineProperty(harness.sdk.wy, testCase.endpoint, {
        configurable: true,
        get: () => { throw new Error('unexpected SDK failure') },
      })
      const controller = new AbortController()
      await assert.rejects(harness.resolve({ signal: controller.signal }), /unexpected SDK failure/)
      assert.equal(getEventListeners(controller.signal, 'abort').length, 0)
      Object.defineProperty(harness.sdk.wy, testCase.endpoint, { value: endpoint, configurable: true })
      harness.search = async() => ({ list: [testCase.match] })
      harness.assertMatch(await harness.resolve())
    })

    it('cleans up completed failed flights so the next call can retry', async() => {
      const harness = createMetadataHarness(testCase)
      harness.search = async() => { throw new Error('offline') }
      const controller = new AbortController()
      harness.assertMissing(await harness.resolve({ signal: controller.signal }))
      assert.equal(getEventListeners(controller.signal, 'abort').length, 0)
      const attempts = harness.calls.length
      harness.search = async() => ({ list: [testCase.match] })
      harness.assertMatch(await harness.resolve())
      assert.ok(harness.calls.length > attempts)
    })
  })
}

it('metadataResolver.album does not cache a miss after a failed subquery', async() => {
  const testCase = metadataCases.find(item => item.name === 'album')
  const harness = createMetadataHarness(testCase)
  harness.search = async(source, query) => {
    if (source === 'wy' && query.includes('artist')) throw new Error('partial outage')
    return { list: [] }
  }
  harness.assertMissing(await harness.resolve())
  const attempts = harness.calls.length
  harness.search = async() => ({ list: [testCase.match] })
  harness.assertMatch(await harness.resolve())
  assert.ok(harness.calls.length > attempts)
})

it('metadataResolver.track shares a complete candidate list across different limits', async() => {
  const testCase = metadataCases.find(item => item.name === 'track')
  const harness = createMetadataHarness(testCase)
  harness.search = async(source, query) => ({
    list: [{ ...testCase.match, id: query.includes('artist') ? 'first' : 'second' }],
  })
  const [single, multiple] = await Promise.all([
    harness.resolve({ limit: 1 }),
    harness.resolve({ limit: 3 }),
  ])
  assert.equal(single.length, 1)
  assert.equal(multiple.length, 2)
  assert.equal(harness.calls.length, 2)
})

it('metadataResolver.resolveTrackForSource forwards AbortSignal', async() => {
  const harness = createMetadataHarness(metadataCases.find(item => item.name === 'track'))
  const controller = new AbortController()
  controller.abort()
  assert.equal(await harness.api.resolveTrackForSource({
    id: 'native', source: 'wy', name: 'Track', singer: 'Artist', meta: {},
  }, 'wy', { signal: controller.signal }), null)
  assert.equal(harness.calls.length, 0)
})
