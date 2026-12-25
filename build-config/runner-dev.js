const fs = require('fs')
const http = require('http')
const net = require('net')
const os = require('os')
const path = require('path')
const { spawn, spawnSync } = require('child_process')

const rootDir = path.resolve(__dirname, '..')
const devDataDir = path.resolve(process.env.LX_DATA_DIR || path.join(rootDir, 'dev-data'))
const webviewDir = path.join(devDataDir, '.webview2')
const port = Number.parseInt(process.env.LX_DEV_RENDERER_PORT || '9180', 10)

fs.mkdirSync(devDataDir, { recursive: true })
fs.mkdirSync(webviewDir, { recursive: true })

let rendererChild = null
let rendererStartError = null
let rendererStopRequested = false
let tauriChild = null
let signalHandled = false

function isPortListening(targetPort) {
  return new Promise(resolve => {
    const socket = net.createConnection({ port: targetPort, host: '127.0.0.1' })
    const finish = listening => {
      socket.removeAllListeners()
      socket.destroy()
      resolve(listening)
    }
    socket.setTimeout(600)
    socket.once('connect', () => finish(true))
    socket.once('timeout', () => finish(false))
    socket.once('error', () => finish(false))
  })
}

function delay(ms) {
  return new Promise(resolve => {
    setTimeout(resolve, ms)
  })
}

function terminateProcessTree(child, signal = 'SIGTERM') {
  if (!child || !child.pid) return
  if (child.exitCode !== null || child.signalCode !== null) return

  if (process.platform === 'win32') {
    const result = spawnSync('taskkill', ['/pid', String(child.pid), '/T', '/F'], {
      stdio: 'ignore',
      windowsHide: true,
    })
    if (result.error) {
      try {
        child.kill()
      } catch {}
    }
    return
  }

  try {
    process.kill(-child.pid, signal)
  } catch {
    try {
      child.kill(signal)
    } catch {}
  }
}

function stopRendererServer() {
  if (rendererStopRequested || !rendererChild) return
  rendererStopRequested = true
  terminateProcessTree(rendererChild)
}

function startRendererServer() {
  const webpackCliEntry = require.resolve('webpack-cli/bin/cli.js', { paths: [rootDir] })
  const webpackConfigPath = path.join(rootDir, 'build-config/renderer/webpack.config.dev.js')
  const nodeOptions = `${process.env.NODE_OPTIONS || ''} --max-http-header-size=200000`.trim()
  const child = spawn(process.execPath, [webpackCliEntry, 'serve', '--config', webpackConfigPath], {
    cwd: rootDir,
    stdio: 'inherit',
    env: {
      ...process.env,
      NODE_ENV: 'development',
      NODE_OPTIONS: nodeOptions,
      LX_DATA_DIR: devDataDir,
      LX_DEV_RENDERER_PORT: String(port),
      LX_DEV_PREVIEW: '1',
      FORCE_COLOR: process.env.FORCE_COLOR || '1',
    },
    detached: process.platform !== 'win32',
  })
  child.on('error', err => {
    rendererStartError = err
  })
  return child
}

function probeRenderer(targetPort) {
  return new Promise((resolve, reject) => {
    let settled = false
    let req = null
    const child = rendererChild

    const settle = (err, result) => {
      if (settled) return
      settled = true
      child.removeListener('exit', onExit)
      child.removeListener('error', onChildError)
      if (err) {
        if (req) req.destroy()
        reject(err)
      } else {
        resolve(result)
      }
    }
    const onExit = (code, signal) => {
      settle(new Error(`Renderer dev server exited before initial compile completed (code=${code}, signal=${signal || 'none'})`))
    }
    const onChildError = err => {
      settle(new Error(`Renderer dev server failed to start: ${err.message}`))
    }

    child.once('exit', onExit)
    child.once('error', onChildError)

    req = http.get({
      host: '127.0.0.1',
      port: targetPort,
      path: '/',
      timeout: 180000,
      headers: { connection: 'close' },
    }, res => {
      res.resume()
      settle(null, { ready: res.statusCode === 200, statusCode: res.statusCode })
    })
    req.on('timeout', () => {
      if (settled) return
      req.destroy(new Error(`Timed out waiting for Webpack initial compile on port ${targetPort}`))
    })
    req.on('error', err => {
      settle(err)
    })
  })
}

async function waitForRendererReady(targetPort) {
  for (;;) {
    if (rendererStartError) throw rendererStartError
    if (rendererChild.exitCode !== null || rendererChild.signalCode !== null) {
      throw new Error(`Renderer dev server exited before initial compile completed (code=${rendererChild.exitCode}, signal=${rendererChild.signalCode || 'none'})`)
    }

    try {
      const result = await probeRenderer(targetPort)
      if (result.ready) return
      if (result.statusCode !== 404) {
        console.warn(`[DevPreview] Renderer responded with HTTP ${result.statusCode}, retrying...`)
      }
    } catch (err) {
      if (rendererStartError) throw rendererStartError
      if (rendererChild.exitCode !== null || rendererChild.signalCode !== null) {
        throw new Error(`Renderer dev server exited before initial compile completed (code=${rendererChild.exitCode}, signal=${rendererChild.signalCode || 'none'})`)
      }
      const code = err && err.code
      if (code && code !== 'ECONNREFUSED' && code !== 'ECONNRESET' && code !== 'ETIMEDOUT') {
        console.warn('[DevPreview] Renderer probe failed, retrying:', err.message)
      }
    }

    await delay(300)
  }
}

function handleSignal(signal) {
  if (signalHandled) return
  signalHandled = true
  stopRendererServer()
  if (tauriChild && tauriChild.exitCode === null && tauriChild.signalCode === null) {
    if (process.platform === 'win32') {
      terminateProcessTree(tauriChild, signal)
    } else {
      try {
        tauriChild.kill(signal)
      } catch {}
    }
  }
  const signalNumber = os.constants.signals[signal]
  process.exit(typeof signalNumber === 'number' ? 128 + signalNumber : 1)
}

process.on('SIGINT', () => handleSignal('SIGINT'))
process.on('SIGTERM', () => handleSignal('SIGTERM'))
process.on('SIGHUP', () => handleSignal('SIGHUP'))
if (process.platform === 'win32') {
  process.on('SIGBREAK', () => handleSignal('SIGBREAK'))
}
process.on('exit', () => {
  stopRendererServer()
})

async function main() {
  const extraArgs = process.argv.slice(2)
  const noDevServerWait = extraArgs.includes('--no-dev-server-wait')
  const devUrlOccupied = await isPortListening(port)

  console.log('[DevPreview] Starting standalone Tauri 2 preview window...')
  console.log(`[DevPreview] Data dir     : ${devDataDir}`)
  console.log(`[DevPreview] WebView2 dir : ${webviewDir}`)
  console.log(`[DevPreview] Renderer HMR : http://localhost:${port}`)
  console.log('[DevPreview] Tip          : Press Ctrl+F12 in window to toggle DevTools')

  if (devUrlOccupied && !noDevServerWait) {
    console.error(`[DevPreview] Port ${port} is already in use. Close the existing dev server or set LX_DEV_RENDERER_PORT.`)
    process.exit(1)
  }

  const tauriCliEntry = require.resolve('@tauri-apps/cli/tauri.js', { paths: [rootDir] })
  let tauriArgs

  if (!noDevServerWait && !devUrlOccupied) {
    rendererChild = startRendererServer()
    console.log('[DevPreview] Waiting for Webpack initial compile...')
    await waitForRendererReady(port)
    console.log(`[DevPreview] Renderer is ready at http://localhost:${port}`)
    const configOverride = JSON.stringify({
      build: {
        beforeDevCommand: '',
        devUrl: `http://localhost:${port}`,
      },
    })
    tauriArgs = [tauriCliEntry, 'dev', '--config', configOverride, ...extraArgs]
  } else {
    tauriArgs = [tauriCliEntry, 'dev', ...extraArgs]
  }

  tauriChild = spawn(process.execPath, tauriArgs, {
    cwd: rootDir,
    stdio: 'inherit',
    env: {
      ...process.env,
      LX_DATA_DIR: devDataDir,
      LX_DEV_RENDERER_PORT: String(port),
      LX_DEV_PREVIEW: '1',
      LX_ALLOW_MULTI_INSTANCE: '1',
      FORCE_COLOR: '1',
    },
  })

  tauriChild.on('error', err => {
    console.error('[DevPreview] Failed to start tauri dev:', err)
    stopRendererServer()
    process.exit(1)
  })

  tauriChild.on('exit', (code, signal) => {
    stopRendererServer()
    if (signal) {
      const signalNumber = os.constants.signals[signal]
      process.exit(typeof signalNumber === 'number' ? 128 + signalNumber : 1)
    }
    process.exit(code ?? 0)
  })
}

main().catch(err => {
  console.error('[DevPreview] Failed to start:', err)
  stopRendererServer()
  process.exit(1)
})
