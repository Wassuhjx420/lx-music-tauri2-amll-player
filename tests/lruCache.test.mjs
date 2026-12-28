import assert from 'node:assert/strict'
import { describe, it } from 'node:test'
import { LruCache } from '../src/renderer/utils/lruCache.ts'

describe('LruCache', () => {
  it('evicts the oldest entry when exceeding maxSize', () => {
    const cache = new LruCache(2)
    cache.set('a', 1).set('b', 2).set('c', 3)
    assert.equal(cache.size, 2)
    assert.equal(cache.has('a'), false)
    assert.equal(cache.get('b'), 2)
    assert.equal(cache.get('c'), 3)
  })

  it('refreshes recency on get and overwriting set', () => {
    const cache = new LruCache(2)
    cache.set('a', 1).set('b', 2)
    assert.equal(cache.get('a'), 1)
    cache.set('c', 3)
    assert.equal(cache.has('b'), false)
    assert.equal(cache.get('a'), 1)
    assert.equal(cache.get('c'), 3)

    cache.set('a', 10)
    cache.set('d', 4)
    assert.equal(cache.has('c'), false)
    assert.equal(cache.get('a'), 10)
  })

  it('supports trim to a smaller limit and delete/clear', () => {
    const cache = new LruCache(5)
    for (let i = 0; i < 5; i++) cache.set(`k${i}`, i)
    cache.trim(2)
    assert.deepEqual([...['k0', 'k1', 'k2', 'k3', 'k4'].filter(k => cache.has(k))], ['k3', 'k4'])

    assert.equal(cache.delete('k3'), true)
    assert.equal(cache.delete('missing'), false)
    cache.clear()
    assert.equal(cache.size, 0)
  })

  it('returns undefined for missing keys without mutating state', () => {
    const cache = new LruCache(2)
    cache.set('a', 1)
    assert.equal(cache.get('missing'), undefined)
    assert.equal(cache.size, 1)
  })
})
