import { log } from './utils'

const ignoreErrorMessage = [
  'Possible side-effect in debug-evaluate',
  'Unexpected end of input',
]

if (typeof window !== 'undefined') {
  window.addEventListener('error', event => {
    const msg = event?.error?.message ?? event?.message ?? ''
    if (ignoreErrorMessage.includes(msg) || /^ResizeObserver loop/i.test(msg)) return
    console.error('An uncaught error occurred!')
    console.error(event.error ?? event.message)
    log.error(event.error ?? event.message)
  })
  window.addEventListener('unhandledrejection', event => {
    console.error('Unhandled Rejection at: Promise ', event.promise)
    console.error(' reason: ', event.reason)
    log.error(event.reason)
  })
}
