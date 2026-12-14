const isBrowser = typeof window !== 'undefined' && typeof navigator !== 'undefined'
const ua = isBrowser ? navigator.userAgent.toLowerCase() : ''

export const isLinux = isBrowser ? ua.includes('linux') && !ua.includes('android') : false
export const isWin = isBrowser ? ua.includes('windows') || (!ua.includes('mac') && !ua.includes('linux')) : true
export const isMac = isBrowser ? ua.includes('macintosh') || ua.includes('mac os x') : false
export const isProd = process.env.NODE_ENV == 'production'

export const getPlatform = (platform?: string) => {
  if (platform) {
    switch (platform) {
      case 'win32': return 'windows'
      case 'darwin': return 'mac'
      default: return 'linux'
    }
  }
  if (isMac) return 'mac'
  if (isLinux) return 'linux'
  return 'windows'
}

// https://stackoverflow.com/a/53387532
export function compareVer(currentVer: string, targetVer: string): -1 | 0 | 1 {
  const fix = (s: string) => `.${s.toLowerCase().charCodeAt(0) - 2147483647}.`

  const currentVerArr: Array<string | number> = ('' + currentVer).replace(/[^0-9.]/g, fix).split('.')
  const targetVerArr: Array<string | number> = ('' + targetVer).replace(/[^0-9.]/g, fix).split('.')
  let c = Math.max(currentVerArr.length, targetVerArr.length)
  for (let i = 0; i < c; i++) {
    currentVerArr[i] = ~~currentVerArr[i]
    targetVerArr[i] = ~~targetVerArr[i]
    if (currentVerArr[i] > targetVerArr[i]) return 1
    else if (currentVerArr[i] < targetVerArr[i]) return -1
  }
  return 0
}

export const log = {
  info: (...args: unknown[]) => { console.info(...args) },
  warn: (...args: unknown[]) => { console.warn(...args) },
  error: (...args: unknown[]) => { console.error(...args) },
  debug: (...args: unknown[]) => { console.debug(...args) },
  verbose: (...args: unknown[]) => { console.log(...args) },
  silly: (...args: unknown[]) => { console.log(...args) },
  log: (...args: unknown[]) => { console.log(...args) },
}

export * from './common'
