import CryptoJS from 'crypto-js'

const iv = Buffer.from('0102030405060708')
const presetKey = Buffer.from('0CoJUm6Qyw8W8jud')
const linuxapiKey = Buffer.from('rFgB&h#%2?^eDg:Q')
const base62 = 'abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789'
const publicKey = '-----BEGIN PUBLIC KEY-----\nMIGfMA0GCSqGSIb3DQEBAQUAA4GNADCBiQKBgQDgtQn2JZ34ZC28NWYpAUd98iZ37BUrX/aKzmFbt7clFSs6sXqHauqKWqdtLkF2KexO40H1YTX8z2lSgBBOAxLsvaklV8k4cBFK9snQXE9/DDaFt6Rr7iVZMldczhC0JNgTz+SHXT6CBHuX3e9SdB1Ua44oncaTWz7OBGLbCiK45wIDAQAB\n-----END PUBLIC KEY-----'
const eapiKey = 'e82ckenh8dichen8'

const RSA_N = 0xe0b509f6259df8642dbc35662901477df22677ec152b5ff68ace615bb7b725152b3ab17a876aea8a5aa76d2e417629ec4ee341f56135fccf695280104e0312ecbda92557c93870114af6c9d05c4f7f0c3685b7a46bee255932575cce10b424d813cfe4875d3e82047b97ddef52741d546b8e289dc6935b3ece0462db0a22b8e7n
const RSA_E = 0x10001n

const modPow = (base, exp, mod) => {
  let result = 1n
  base %= mod
  while (exp > 0n) {
    if (exp & 1n) result = (result * base) % mod
    exp >>= 1n
    base = (base * base) % mod
  }
  return result
}

const bytesToWordArray = (input) => {
  const buf = Buffer.isBuffer(input) ? input : Buffer.from(input)
  const words = []
  for (let i = 0; i < buf.length; i++) {
    words[i >>> 2] |= (buf[i] & 0xff) << (24 - (i % 4) * 8)
  }
  return CryptoJS.lib.WordArray.create(words, buf.length)
}

const wordArrayToBuffer = (wordArray) => {
  const { words, sigBytes } = wordArray
  const buf = Buffer.allocUnsafe(sigBytes)
  for (let i = 0; i < sigBytes; i++) {
    buf[i] = (words[i >>> 2] >>> (24 - (i % 4) * 8)) & 0xff
  }
  return buf
}

const aesEncrypt = (buffer, mode, key, ivVal) => {
  const isEcb = mode.toLowerCase().includes('ecb')
  const keyWa = bytesToWordArray(key)
  const cfg = {
    mode: isEcb ? CryptoJS.mode.ECB : CryptoJS.mode.CBC,
    padding: CryptoJS.pad.Pkcs7,
  }
  if (!isEcb) cfg.iv = bytesToWordArray(ivVal)
  const encrypted = CryptoJS.AES.encrypt(bytesToWordArray(buffer), keyWa, cfg)
  return wordArrayToBuffer(encrypted.ciphertext)
}

const aesDecrypt = function(cipherBuffer, mode, key, ivVal) {
  const isEcb = mode.toLowerCase().includes('ecb')
  const keyWa = bytesToWordArray(key)
  const cfg = {
    mode: isEcb ? CryptoJS.mode.ECB : CryptoJS.mode.CBC,
    padding: CryptoJS.pad.Pkcs7,
  }
  if (!isEcb) cfg.iv = bytesToWordArray(ivVal)
  const decrypted = CryptoJS.AES.decrypt({ ciphertext: bytesToWordArray(cipherBuffer) }, keyWa, cfg)
  return wordArrayToBuffer(decrypted)
}

const rsaEncrypt = (buffer) => {
  const padded = Buffer.concat([Buffer.alloc(128 - buffer.length), buffer])
  const m = BigInt('0x' + padded.toString('hex'))
  const c = modPow(m, RSA_E, RSA_N)
  return Buffer.from(c.toString(16).padStart(256, '0'), 'hex')
}

const randomBytes = (size) => {
  const arr = new Uint8Array(size)
  if (typeof crypto !== 'undefined' && crypto.getRandomValues) {
    crypto.getRandomValues(arr)
  } else {
    for (let i = 0; i < size; i++) arr[i] = Math.floor(Math.random() * 256)
  }
  return Buffer.from(arr)
}

export const weapi = object => {
  const text = JSON.stringify(object)
  const secretKey = randomBytes(16).map(n => (base62.charAt(n % 62).charCodeAt()))
  return {
    params: aesEncrypt(Buffer.from(aesEncrypt(Buffer.from(text), 'aes-128-cbc', presetKey, iv).toString('base64')), 'aes-128-cbc', secretKey, iv).toString('base64'),
    encSecKey: rsaEncrypt(secretKey.reverse(), publicKey).toString('hex'),
  }
}

export const linuxapi = object => {
  const text = JSON.stringify(object)
  return {
    eparams: aesEncrypt(Buffer.from(text), 'aes-128-ecb', linuxapiKey, '').toString('hex').toUpperCase(),
  }
}

export const eapi = (url, object) => {
  const text = typeof object === 'object' ? JSON.stringify(object) : object
  const message = `nobody${url}use${text}md5forencrypt`
  const digest = CryptoJS.MD5(message).toString(CryptoJS.enc.Hex)
  const data = `${url}-36cd479b6b5-${text}-36cd479b6b5-${digest}`
  return {
    params: aesEncrypt(Buffer.from(data), 'aes-128-ecb', eapiKey, '').toString('hex').toUpperCase(),
  }
}

export const eapiDecrypt = cipherBuffer => {
  return aesDecrypt(cipherBuffer, 'aes-128-ecb', eapiKey, '').toString()
}
