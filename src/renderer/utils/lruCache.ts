export class LruCache<K, V> {
  private readonly map = new Map<K, V>()
  private readonly maxSize: number

  constructor(maxSize: number) {
    this.maxSize = maxSize
  }

  get size() {
    return this.map.size
  }

  has(key: K) {
    return this.map.has(key)
  }

  get(key: K): V | undefined {
    if (!this.map.has(key)) return undefined
    const value = this.map.get(key)!
    this.map.delete(key)
    this.map.set(key, value)
    return value
  }

  set(key: K, value: V) {
    if (this.map.has(key)) this.map.delete(key)
    this.map.set(key, value)
    this.trim(this.maxSize)
    return this
  }

  delete(key: K) {
    return this.map.delete(key)
  }

  clear() {
    this.map.clear()
  }

  trim(limit: number) {
    while (this.map.size > limit) {
      const oldestKey = this.map.keys().next().value
      if (oldestKey === undefined) break
      this.map.delete(oldestKey)
    }
  }
}
