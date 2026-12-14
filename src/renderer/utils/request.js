import { invoke } from '@tauri-apps/api/core'
import { decodeHttpBinFrame, decodeUtf8Bytes } from './httpBin'
import { debugRequest } from './env'
import { requestMsg } from './message'
import { bHh } from './musicSdk/options'
import { proxy } from '@renderer/store'

let nextReqId = 1

const getProxyConfig = () => {
  if (proxy.enable && proxy.host) {
    return {
      host: proxy.host,
      port: String(proxy.port ?? ''),
    }
  }
  if (proxy.envProxy?.host) {
    return {
      host: proxy.envProxy.host,
      port: String(proxy.envProxy.port ?? ''),
    }
  }
  return null
}

const defaultHeaders = {
  'User-Agent': 'Mozilla/5.0 (Windows NT 10.0; WOW64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/69.0.3497.100 Safari/537.36',
}

const parseInvokeError = (rawErr) => {
  const msg = typeof rawErr === 'string' ? rawErr : (rawErr?.message ?? String(rawErr))
  const err = new Error(msg)
  if (msg.startsWith('ETIMEDOUT:')) {
    err.code = 'ETIMEDOUT'
  } else if (msg.startsWith('ENOTFOUND:')) {
    err.code = 'ENOTFOUND'
  } else if (msg.startsWith('CANCELED:')) {
    err.message = requestMsg.cancelRequest
  } else if (msg.startsWith('UNACHIEVABLE:')) {
    err.message = 'socket hang up'
  }
  return err
}

const request = (url, options, callback) => {
  const reqId = nextReqId++
  let body = null
  let form = null
  let formData = null
  if (options.body !== undefined) {
    body = options.body
  } else if (options.data !== undefined) {
    body = options.data
  } else if (options.form !== undefined) {
    form = options.form
  } else if (options.formData !== undefined) {
    formData = options.formData
  }

  let aborted = false
  const handle = {
    abort: () => {
      if (aborted) return
      aborted = true
      invoke('http_cancel', { reqId }).catch(() => {})
    },
  }

  invoke('http_request_bin', {
    reqId,
    url,
    method: (options.method || 'get').toUpperCase(),
    headers: options.headers || {},
    body,
    form,
    formData,
    timeout: typeof options.timeout === 'number' ? options.timeout : 15000,
    proxy: options.proxy ?? null,
    binary: options.binary === true,
  }).then(frame => {
    if (aborted) return
    const res = decodeHttpBinFrame(frame)
    const { bodyBytes } = res
    const raw = Buffer.from(bodyBytes.buffer, bodyBytes.byteOffset, bodyBytes.byteLength)
    let parsedBody = decodeUtf8Bytes(bodyBytes)
    const trimmedHead = parsedBody.slice(0, 32).trimStart()
    if (trimmedHead && !trimmedHead.startsWith('<')) {
      try {
        parsedBody = JSON.parse(parsedBody)
      } catch (_) {}
    }
    const resp = {
      statusCode: res.statusCode,
      statusMessage: res.statusMessage,
      headers: res.headers,
      raw,
      body: parsedBody,
    }
    callback(null, resp, resp.body)
  }).catch(err => {
    if (aborted) return
    callback(parseInvokeError(err), null, null)
  })

  return handle
}

/**
 * promise 形式的请求方法
 * @param {*} url
 * @param {*} options
 */
const buildHttpPromose = (url, options) => {
  let obj = {
    isCancelled: false,
    cancelHttp: () => {
      if (!obj.requestObj) return obj.isCancelled = true
      cancelHttp(obj.requestObj)
      obj.requestObj = null
      obj.promise = obj.cancelHttp = null
      obj.cancelFn(new Error(requestMsg.cancelRequest))
      obj.cancelFn = null
    },
  }
  obj.promise = new Promise((resolve, reject) => {
    obj.cancelFn = reject
    if (debugRequest) console.log(`\n---send request------${url}------------`)
    fetchData(url, options.method, options, (err, resp, body) => {
      if (debugRequest) console.log(`\n---response------${url}------------`)
      if (debugRequest) console.log(body)
      obj.requestObj = null
      obj.cancelFn = null
      if (err) return reject(err)
      resolve(resp)
    }).then(ro => {
      obj.requestObj = ro
      if (obj.isCancelled) obj.cancelHttp()
    }).catch(err => {
      obj.requestObj = null
      obj.cancelFn = null
      reject(err)
    })
  })
  return obj
}

/**
 * 请求超时自动重试
 * @param {*} url
 * @param {*} options
 */
export const httpFetch = (url, options = { method: 'get' }) => {
  const requestObj = buildHttpPromose(url, options)
  requestObj.promise = requestObj.promise.catch(err => {
    if (err.message === 'socket hang up') {
      return Promise.reject(new Error(requestMsg.unachievable))
    }
    switch (err.code) {
      case 'ETIMEDOUT':
      case 'ESOCKETTIMEDOUT':
        return Promise.reject(new Error(requestMsg.timeout))
      case 'ENOTFOUND':
        return Promise.reject(new Error(requestMsg.notConnectNetwork))
      default:
        return Promise.reject(err)
    }
  })
  return requestObj
}

/**
 * 取消请求
 * @param {*} requestObj
 */
export const cancelHttp = requestObj => {
  if (!requestObj) return
  if (typeof requestObj.then === 'function') {
    requestObj.then(ro => ro?.abort?.()).catch(() => {})
    return
  }
  if (!requestObj.abort) return
  requestObj.abort()
}

export const http = (url, options, cb) => {
  if (typeof options === 'function') {
    cb = options
    options = {}
  }
  if (options.method == null) options.method = 'get'

  if (debugRequest) console.log(`\n---send request------${url}------------`)
  return fetchData(url, options.method, options, (err, resp, body) => {
    if (debugRequest) console.log(`\n---response------${url}------------`)
    if (debugRequest) console.log(body)
    if (err) {
      if (debugRequest) console.log(JSON.stringify(err))
    }
    cb(err, resp, body)
  })
}

export const httpGet = (url, options, callback) => {
  if (typeof options === 'function') {
    callback = options
    options = {}
  }

  if (debugRequest) console.log(`\n---send request-------${url}------------`)
  return fetchData(url, 'get', options, function(err, resp, body) {
    if (debugRequest) console.log(`\n---response------${url}------------`)
    if (debugRequest) console.log(body)
    if (err) {
      if (debugRequest) console.log(JSON.stringify(err))
    }
    callback(err, resp, body)
  })
}

export const httpPost = (url, data, options, callback) => {
  if (typeof options === 'function') {
    callback = options
    options = {}
  }
  options.data = data

  if (debugRequest) console.log(`\n---send request-------${url}------------`)
  return fetchData(url, 'post', options, function(err, resp, body) {
    if (debugRequest) console.log(`\n---response------${url}------------`)
    if (debugRequest) console.log(body)
    if (err) {
      if (debugRequest) console.log(JSON.stringify(err))
    }
    callback(err, resp, body)
  })
}

export const http_jsonp = (url, options, callback) => {
  if (typeof options === 'function') {
    callback = options
    options = {}
  }

  let jsonpCallback = 'jsonpCallback'
  if (url.indexOf('?') < 0) url += '?'
  url += `&${options.jsonpCallback}=${jsonpCallback}`

  options.format = 'script'

  if (debugRequest) console.log(`\n---send request-------${url}------------`)
  return fetchData(url, 'get', options, function(err, resp, body) {
    if (debugRequest) console.log(`\n---response------${url}------------`)
    if (debugRequest) console.log(body)
    if (err) {
      if (debugRequest) console.log(JSON.stringify(err))
    } else if (typeof body === 'string') {
      body = JSON.parse(body.replace(new RegExp(`^${jsonpCallback}\\(({.*})\\)$`), '$1'))
    }

    callback(err, resp, body)
  })
}

const handleDeflateRaw = async data => {
  const bytes = await invoke('deflate_raw', {
    data: Array.from(Buffer.isBuffer(data) ? data : Buffer.from(data)),
  })
  return Buffer.from(bytes)
}

const regx = /(?:\d\w)+/g

const fetchData = async(url, method, {
  headers = {},
  format = 'json',
  timeout = 15000,
  ...options
}, callback) => {
  headers = Object.assign({}, headers)
  if (headers[bHh]) {
    const path = url.replace(/^https?:\/\/[\w.:]+\//, '/')
    let s = Buffer.from(bHh, 'hex').toString()
    s = s.replace(s.substr(-1), '')
    s = Buffer.from(s, 'base64').toString()
    let v = process.versions.app.split('-')[0].split('.').map(n => n.length < 3 ? n.padStart(3, '0') : n).join('')
    let v2 = process.versions.app.split('-')[1] || ''
    headers[s] = !s || `${(await handleDeflateRaw(Buffer.from(JSON.stringify(`${path}${v}`.match(regx), null, 1).concat(v)).toString('base64'))).toString('hex')}&${parseInt(v)}${v2}`
    delete headers[bHh]
  }
  return request(url, {
    ...options,
    method,
    headers: Object.assign({}, defaultHeaders, headers),
    timeout,
    proxy: getProxyConfig(),
    json: format === 'json',
  }, (err, resp, body) => {
    if (err) return callback(err, null)
    callback(null, resp, body)
  })
}

export const checkUrl = (url, options = {}) => {
  return new Promise((resolve, reject) => {
    fetchData(url, 'head', options, (err, resp) => {
      if (err) return reject(err)
      if (resp.statusCode === 200) {
        resolve()
      } else {
        reject(new Error(resp.statusCode))
      }
    })
  })
}
