;(function (globalScope) {
  'use strict'

  const host = globalScope.__lx_host
  if (!host) throw new Error('__lx_host bridge not registered')

  globalScope.window = globalScope
  globalScope.self = globalScope
  globalScope.global = globalScope

  const toUint8 = (input, encoding) => {
    if (input == null) return new Uint8Array(0)
    if (typeof input === 'string') {
      const enc = (encoding || 'utf8').toLowerCase()
      if (enc === 'hex') return host.decodeHex(input)
      if (enc === 'base64') return host.decodeBase64(input)
      if (enc === 'latin1' || enc === 'binary') {
        const out = new Uint8Array(input.length)
        for (let i = 0; i < input.length; i++) out[i] = input.charCodeAt(i) & 0xff
        return out
      }
      return host.encodeUtf8(input)
    }
    if (input instanceof Uint8Array) return input
    if (input instanceof ArrayBuffer) return new Uint8Array(input)
    if (ArrayBuffer.isView(input)) return new Uint8Array(input.buffer, input.byteOffset, input.byteLength)
    if (Array.isArray(input)) return new Uint8Array(input)
    if (input && typeof input === 'object' && input.type === 'Buffer' && Array.isArray(input.data)) {
      return new Uint8Array(input.data)
    }
    return new Uint8Array(0)
  }

  class Buffer extends Uint8Array {
    static from(value, encodingOrOffset, length) {
      if (typeof value === 'string') {
        return new Buffer(toUint8(value, encodingOrOffset))
      }
      if (value instanceof ArrayBuffer) {
        const off = encodingOrOffset || 0
        const len = length !== undefined ? length : value.byteLength - off
        return new Buffer(new Uint8Array(value, off, len))
      }
      if (ArrayBuffer.isView(value)) {
        return new Buffer(new Uint8Array(value.buffer, value.byteOffset, value.byteLength))
      }
      if (value && typeof value === 'object' && value.type === 'Buffer' && Array.isArray(value.data)) {
        return new Buffer(value.data)
      }
      return new Buffer(toUint8(value))
    }

    static alloc(size, fill = 0, encoding = 'utf8') {
      const n = Math.max(0, Number(size) || 0)
      const buf = new Buffer(n)
      if (typeof fill === 'number') {
        if (fill !== 0) buf.fill(fill & 0xff)
      } else if (typeof fill === 'string' && fill.length > 0) {
        const f = Buffer.from(fill, encoding)
        for (let i = 0; i < n; i++) buf[i] = f[i % f.length]
      } else if (fill instanceof Uint8Array && fill.length > 0) {
        for (let i = 0; i < n; i++) buf[i] = fill[i % fill.length]
      }
      return buf
    }

    static allocUnsafe(size) {
      return new Buffer(Math.max(0, Number(size) || 0))
    }

    static isBuffer(obj) {
      return Boolean(obj && (obj instanceof Buffer || obj._isBuffer === true))
    }

    static byteLength(str, encoding = 'utf8') {
      if (typeof str !== 'string') return str ? (str.byteLength || str.length || 0) : 0
      return toUint8(str, encoding).length
    }

    static concat(list, totalLength) {
      if (!Array.isArray(list)) return new Buffer(0)
      let total = 0
      const parts = list.map(item => {
        const u = toUint8(item)
        total += u.length
        return u
      })
      const len = typeof totalLength === 'number' ? totalLength : total
      const out = new Buffer(len)
      let offset = 0
      for (const p of parts) {
        if (offset >= len) break
        const slice = offset + p.length > len ? p.subarray(0, len - offset) : p
        out.set(slice, offset)
        offset += slice.length
      }
      return out
    }

    toString(encoding = 'utf8', start = 0, end = this.length) {
      const s = Math.max(0, Number(start) || 0)
      const e = Math.min(this.length, end === undefined ? this.length : Number(end))
      const view = s === 0 && e === this.length ? this : this.subarray(s, e)
      const enc = String(encoding || 'utf8').toLowerCase()
      if (enc === 'hex') return host.encodeHex(view)
      if (enc === 'base64') return host.encodeBase64(view)
      if (enc === 'latin1' || enc === 'binary') {
        let out = ''
        for (let i = 0; i < view.length; i++) out += String.fromCharCode(view[i])
        return out
      }
      return host.decodeUtf8(view)
    }

    slice(start, end) {
      return new Buffer(super.subarray(start, end))
    }

    subarray(start, end) {
      return new Buffer(super.subarray(start, end))
    }

    toJSON() {
      return { type: 'Buffer', data: Array.from(this) }
    }
  }
  Buffer.prototype._isBuffer = true
  globalScope.Buffer = Buffer

  globalScope.atob = function (b64) {
    const bytes = host.decodeBase64(String(b64))
    let out = ''
    for (let i = 0; i < bytes.length; i++) out += String.fromCharCode(bytes[i])
    return out
  }

  globalScope.btoa = function (str) {
    const s = String(str)
    const bytes = new Uint8Array(s.length)
    for (let i = 0; i < s.length; i++) {
      const c = s.charCodeAt(i)
      if (c > 255) throw new Error('The string to be encoded contains characters outside of the Latin1 range.')
      bytes[i] = c
    }
    return host.encodeBase64(bytes)
  }

  class TextEncoder {
    get encoding() { return 'utf-8' }
    encode(str = '') { return host.encodeUtf8(String(str)) }
    encodeInto(src, dst) {
      const bytes = host.encodeUtf8(String(src))
      const n = Math.min(bytes.length, dst.length)
      dst.set(bytes.subarray(0, n))
      return { read: src.length, written: n }
    }
  }

  class TextDecoder {
    constructor(label = 'utf-8') { this.encoding = String(label).toLowerCase() }
    decode(input) {
      if (!input) return ''
      return host.decodeUtf8(toUint8(input))
    }
  }
  globalScope.TextEncoder = TextEncoder
  globalScope.TextDecoder = TextDecoder

  const formatConsoleArgs = args => args.map(a => {
    if (typeof a === 'string') return a
    if (a instanceof Error) return a.stack || `${a.name}: ${a.message}`
    try { return JSON.stringify(a) } catch { return String(a) }
  }).join(' ')

  globalScope.console = {
    log: (...args) => host.log('info', formatConsoleArgs(args)),
    info: (...args) => host.log('info', formatConsoleArgs(args)),
    warn: (...args) => host.log('warn', formatConsoleArgs(args)),
    error: (...args) => host.log('error', formatConsoleArgs(args)),
    debug: (...args) => host.log('debug', formatConsoleArgs(args)),
  }

  let nextTimerId = 1
  const timers = new Map()
  const intervals = new Set()

  globalScope.setTimeout = function (fn, delay = 0, ...args) {
    if (typeof fn !== 'function') return 0
    const id = nextTimerId++
    timers.set(id, () => fn(...args))
    host.setTimeout(id, Math.max(0, Math.floor(Number(delay) || 0)))
    return id
  }

  globalScope.clearTimeout = function (id) {
    timers.delete(id)
    intervals.delete(id)
    if (typeof id === 'number') host.clearTimeout(id)
  }

  globalScope.setInterval = function (fn, delay = 0, ...args) {
    if (typeof fn !== 'function') return 0
    const id = nextTimerId++
    const ms = Math.max(10, Math.floor(Number(delay) || 10))
    intervals.add(id)
    const tick = () => {
      if (!intervals.has(id)) return
      try { fn(...args) } catch (err) { globalScope.console.error(err) }
      if (intervals.has(id)) {
        timers.set(id, tick)
        host.setTimeout(id, ms)
      }
    }
    timers.set(id, tick)
    host.setTimeout(id, ms)
    return id
  }

  globalScope.clearInterval = function (id) {
    globalScope.clearTimeout(id)
  }

  globalScope.__lx_fire_timer = function (id) {
    const cb = timers.get(id)
    if (!cb) return
    timers.delete(id)
    cb()
  }

  globalScope.process = {
    env: {},
    platform: 'win32',
    arch: 'x64',
    version: 'v20.0.0',
    nextTick(fn, ...args) {
      if (typeof fn === 'function') Promise.resolve().then(() => fn(...args))
    },
  }

  class URLSearchParams {
    constructor(init) {
      this._entries = []
      this._onChange = null
      if (!init) return
      if (typeof init === 'string') {
        const s = init.startsWith('?') ? init.slice(1) : init
        if (s) {
          for (const part of s.split('&')) {
            if (!part) continue
            const eq = part.indexOf('=')
            const k = decodeURIComponent((eq >= 0 ? part.slice(0, eq) : part).replace(/\+/g, ' '))
            const v = eq >= 0 ? decodeURIComponent(part.slice(eq + 1).replace(/\+/g, ' ')) : ''
            this._entries.push([k, v])
          }
        }
      } else if (Array.isArray(init)) {
        for (const pair of init) {
          if (Array.isArray(pair) && pair.length >= 2) {
            this._entries.push([String(pair[0]), String(pair[1])])
          }
        }
      } else if (init instanceof URLSearchParams) {
        for (const [k, v] of init._entries) this._entries.push([k, v])
      } else if (typeof init === 'object') {
        for (const k of Object.keys(init)) this._entries.push([k, String(init[k])])
      }
    }
    _notify() { if (this._onChange) this._onChange() }
    append(name, value) { this._entries.push([String(name), String(value)]); this._notify() }
    delete(name) { const n = String(name); this._entries = this._entries.filter(([k]) => k !== n); this._notify() }
    get(name) { const n = String(name); const f = this._entries.find(([k]) => k === n); return f ? f[1] : null }
    getAll(name) { const n = String(name); return this._entries.filter(([k]) => k === n).map(([, v]) => v) }
    has(name) { const n = String(name); return this._entries.some(([k]) => k === n) }
    set(name, value) {
      const n = String(name); const v = String(value)
      let replaced = false
      const next = []
      for (const entry of this._entries) {
        if (entry[0] === n) {
          if (!replaced) { next.push([n, v]); replaced = true }
        } else {
          next.push(entry)
        }
      }
      if (!replaced) next.push([n, v])
      this._entries = next
      this._notify()
    }
    sort() { this._entries.sort((a, b) => (a[0] < b[0] ? -1 : a[0] > b[0] ? 1 : 0)); this._notify() }
    forEach(cb, thisArg) { for (const [k, v] of this._entries) cb.call(thisArg, v, k, this) }
    keys() { return this._entries.map(([k]) => k)[Symbol.iterator]() }
    values() { return this._entries.map(([, v]) => v)[Symbol.iterator]() }
    entries() { return this._entries[Symbol.iterator]() }
    [Symbol.iterator]() { return this._entries[Symbol.iterator]() }
    toString() {
      return this._entries.map(([k, v]) => `${encodeURIComponent(k)}=${encodeURIComponent(v)}`).join('&')
    }
  }
  globalScope.URLSearchParams = URLSearchParams

  class URL {
    constructor(input, base) {
      let raw = String(input)
      if (base !== undefined) {
        const b = new URL(String(base))
        if (!/^[a-zA-Z][a-zA-Z0-9+.-]*:/.test(raw)) {
          if (raw.startsWith('//')) {
            raw = b.protocol + raw
          } else if (raw.startsWith('/')) {
            raw = b.origin + raw
          } else if (raw.startsWith('?')) {
            raw = b.origin + b.pathname + raw
          } else if (raw.startsWith('#')) {
            raw = b.origin + b.pathname + b.search + raw
          } else {
            const dir = b.pathname.slice(0, b.pathname.lastIndexOf('/') + 1)
            raw = b.origin + dir + raw
          }
        }
      }
      const m = raw.match(/^([a-zA-Z][a-zA-Z0-9+.-]*:)\/\/([^/?#]*)([^?#]*)(\?[^#]*)?(#.*)?$/)
      if (!m) throw new TypeError(`Invalid URL: ${raw}`)
      this.protocol = m[1].toLowerCase()
      const authority = m[2] || ''
      const atIdx = authority.lastIndexOf('@')
      let hostPart = authority
      if (atIdx >= 0) {
        const auth = authority.slice(0, atIdx)
        hostPart = authority.slice(atIdx + 1)
        const colonIdx = auth.indexOf(':')
        this.username = colonIdx >= 0 ? auth.slice(0, colonIdx) : auth
        this.password = colonIdx >= 0 ? auth.slice(colonIdx + 1) : ''
      } else {
        this.username = ''
        this.password = ''
      }
      const colonHost = hostPart.lastIndexOf(':')
      if (colonHost > 0 && !hostPart.endsWith(']')) {
        this.hostname = hostPart.slice(0, colonHost)
        this.port = hostPart.slice(colonHost + 1)
      } else {
        this.hostname = hostPart
        this.port = ''
      }
      this.host = this.port ? `${this.hostname}:${this.port}` : this.hostname
      this.origin = `${this.protocol}//${this.host}`
      this.pathname = m[3] || '/'
      this._search = m[4] || ''
      this.hash = m[5] || ''
      this.searchParams = new URLSearchParams(this._search)
      this.searchParams._onChange = () => {
        const qs = this.searchParams.toString()
        this._search = qs ? `?${qs}` : ''
      }
    }
    get search() { return this._search }
    set search(val) {
      const s = String(val || '')
      this._search = s ? (s.startsWith('?') ? s : `?${s}`) : ''
      this.searchParams = new URLSearchParams(this._search)
      this.searchParams._onChange = () => {
        const qs = this.searchParams.toString()
        this._search = qs ? `?${qs}` : ''
      }
    }
    get href() {
      const auth = this.username ? (this.password ? `${this.username}:${this.password}@` : `${this.username}@`) : ''
      return `${this.protocol}//${auth}${this.host}${this.pathname}${this._search}${this.hash}`
    }
    set href(val) {
      const u = new URL(val)
      this.protocol = u.protocol
      this.username = u.username
      this.password = u.password
      this.hostname = u.hostname
      this.port = u.port
      this.host = u.host
      this.origin = u.origin
      this.pathname = u.pathname
      this.hash = u.hash
      this.search = u._search
    }
    toString() { return this.href }
    toJSON() { return this.href }
  }
  globalScope.URL = URL

  let nextHttpReqId = 1
  const pendingHttp = new Map()
  const eventHandlers = new Map()

  globalScope.__lx_on_http_response = function (reqId, metaJson, bodyBytes) {
    const cb = pendingHttp.get(reqId)
    if (!cb) return
    pendingHttp.delete(reqId)

    let meta = {}
    try { meta = JSON.parse(metaJson || '{}') } catch {}

    if (meta.err) {
      cb(new Error(meta.err), null, null)
      return
    }

    const headers = meta.headers || {}
    const bodyText = meta.bodyText
    let parsedBody = bodyText
    if (typeof bodyText === 'string') {
      const trimmed = bodyText.trim()
      if ((trimmed.startsWith('{') && trimmed.endsWith('}')) || (trimmed.startsWith('[') && trimmed.endsWith(']'))) {
        try { parsedBody = JSON.parse(bodyText) } catch {}
      }
    } else if (bodyBytes) {
      parsedBody = new Buffer(bodyBytes)
    }

    const resp = {
      statusCode: meta.statusCode || 0,
      statusMessage: meta.statusMessage || '',
      headers,
      body: parsedBody,
      bytes: bodyBytes ? bodyBytes.length : (bodyText ? toUint8(bodyText).length : 0),
      raw: bodyBytes ? new Buffer(bodyBytes) : bodyText,
    }
    cb(null, resp, parsedBody)
  }

  globalScope.__lx_dispatch_request = function (txId, payloadJson) {
    const handler = eventHandlers.get('request')
    if (typeof handler !== 'function') {
      host.resolveRequest(txId, false, JSON.stringify({ message: 'User API request handler not registered' }))
      return
    }
    let payload = null
    try { payload = JSON.parse(payloadJson) } catch (e) {
      host.resolveRequest(txId, false, JSON.stringify({ message: String(e) }))
      return
    }
    Promise.resolve()
      .then(() => handler(payload))
      .then(result => {
        host.resolveRequest(txId, true, JSON.stringify(result === undefined ? null : result))
      })
      .catch(err => {
        const msg = err && err.message ? err.message : String(err || 'Request failed')
        host.resolveRequest(txId, false, JSON.stringify({ message: msg }))
      })
  }

  const lxRequest = (url, options, callback) => {
    let opts = options
    let cb = callback
    if (typeof options === 'function') {
      cb = options
      opts = {}
    }
    opts = opts || {}
    if (typeof cb !== 'function') cb = () => {}

    const reqId = `uapi_${nextHttpReqId++}`
    pendingHttp.set(reqId, cb)

    const cleanOpts = {
      method: opts.method || 'GET',
      timeout: typeof opts.timeout === 'number' ? opts.timeout : 20000,
      headers: opts.headers || {},
      form: opts.form,
      formData: opts.formData,
    }
    if (opts.body !== undefined) {
      if (opts.body instanceof Uint8Array || ArrayBuffer.isView(opts.body)) {
        cleanOpts.bodyBase64 = Buffer.from(opts.body).toString('base64')
      } else if (typeof opts.body === 'string') {
        cleanOpts.body = opts.body
      } else {
        cleanOpts.body = JSON.stringify(opts.body)
      }
    }

    host.httpRequest(reqId, String(url), JSON.stringify(cleanOpts))

    return () => {
      if (pendingHttp.has(reqId)) {
        pendingHttp.delete(reqId)
        host.httpCancel(reqId)
      }
    }
  }

  globalScope.fetch = function (input, init = {}) {
    const url = typeof input === 'string' ? input : (input && input.url ? input.url : String(input))
    return new Promise((resolve, reject) => {
      let rawHeaders = {}
      if (init.headers) {
        if (init.headers instanceof Map) {
          for (const [k, v] of init.headers.entries()) rawHeaders[k] = v
        } else if (typeof init.headers.forEach === 'function') {
          init.headers.forEach((v, k) => { rawHeaders[k] = v })
        } else {
          rawHeaders = { ...init.headers }
        }
      }
      const cancel = lxRequest(url, {
        method: init.method || 'GET',
        headers: rawHeaders,
        body: init.body,
        timeout: init.timeout,
      }, (err, resp) => {
        if (err) return reject(err)
        const rawBuf = resp.raw instanceof Uint8Array ? resp.raw : toUint8(resp.raw || '')
        const rawText = typeof resp.raw === 'string' ? resp.raw : host.decodeUtf8(rawBuf)
        const hdrs = resp.headers || {}
        resolve({
          ok: resp.statusCode >= 200 && resp.statusCode < 300,
          status: resp.statusCode,
          statusText: resp.statusMessage || '',
          url,
          headers: {
            get: name => hdrs[String(name).toLowerCase()] || null,
            has: name => String(name).toLowerCase() in hdrs,
            forEach: fn => { for (const k of Object.keys(hdrs)) fn(hdrs[k], k) },
          },
          text: async () => rawText,
          json: async () => (typeof resp.body === 'object' && resp.body !== null && !(resp.body instanceof Uint8Array)) ? resp.body : JSON.parse(rawText),
          arrayBuffer: async () => rawBuf.buffer.slice(rawBuf.byteOffset, rawBuf.byteOffset + rawBuf.byteLength),
        })
      })
      if (init.signal && typeof init.signal.addEventListener === 'function') {
        init.signal.addEventListener('abort', () => {
          cancel()
          reject(new Error('Aborted'))
        })
      }
    })
  }

  class AbortController {
    constructor() {
      const listeners = []
      this.signal = {
        aborted: false,
        addEventListener(evt, fn) { if (evt === 'abort') listeners.push(fn) },
        removeEventListener(evt, fn) {
          const i = listeners.indexOf(fn)
          if (i >= 0) listeners.splice(i, 1)
        },
      }
      this._listeners = listeners
    }
    abort() {
      this.signal.aborted = true
      for (const fn of this._listeners) { try { fn() } catch {} }
    }
  }
  globalScope.AbortController = AbortController

  globalScope.lx = {
    EVENT_NAMES: Object.freeze({
      request: 'request',
      inited: 'inited',
      updateAlert: 'updateAlert',
    }),
    version: '2.0.0',
    env: 'desktop',
    currentScriptInfo: globalScope.__lx_script_info || {
      name: '',
      description: '',
      version: '',
      author: '',
      homepage: '',
      rawScript: '',
    },
    request: lxRequest,
    send(eventName, data) {
      try {
        host.sendEvent(String(eventName), JSON.stringify(data === undefined ? null : data))
        return Promise.resolve()
      } catch (e) {
        return Promise.reject(e)
      }
    },
    on(eventName, handler) {
      if (typeof handler !== 'function') return Promise.reject(new Error('handler must be a function'))
      eventHandlers.set(String(eventName), handler)
      return Promise.resolve()
    },
    utils: {
      buffer: {
        from: (...args) => Buffer.from(...args),
        bufToString: (buf, format) => Buffer.from(buf).toString(format),
      },
      crypto: {
        aesEncrypt(buffer, mode, key, iv) {
          const out = host.aesEncrypt(toUint8(buffer), String(mode || 'aes-128-cbc'), toUint8(key), toUint8(iv || ''))
          return new Buffer(out)
        },
        rsaEncrypt(buffer, key) {
          const out = host.rsaEncrypt(toUint8(buffer), String(key || ''))
          return new Buffer(out)
        },
        randomBytes(size) {
          return new Buffer(host.randomBytes(Math.max(0, Number(size) || 0)))
        },
        md5(str) {
          return host.md5Bytes(toUint8(str))
        },
      },
      zlib: {
        inflate(buf) {
          return Promise.resolve().then(() => new Buffer(host.zlibInflate(toUint8(buf))))
        },
        deflate(buf) {
          return Promise.resolve().then(() => new Buffer(host.zlibDeflate(toUint8(buf))))
        },
      },
    },
  }
})(globalThis)
