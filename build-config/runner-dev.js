const fs = require('fs')
const net = require('net')
const path = require('path')
const { spawn } = require('child_process')

const rootDir = path.resolve(__dirname, '..')
const devDataDir = path.resolve(process.env.LX_DATA_DIR || path.join(rootDir, 'dev-data'))
const webviewDir = path.join(devDataDir, '.webview2')
const port = Number.parseInt(process.env.LX_DEV_RENDERER_PORT || '9180', 10)

fs.mkdirSync(devDataDir, { recursive: true })
fs.mkdirSync(webviewDir, { recursive: true })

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

async function main() {
  const extraArgs = process.argv.slice(2)
  const devUrlOccupied = await isPortListening(port)

  console.log('[DevPreview] Starting standalone Tauri 2 preview window...')
  console.log(`[DevPreview] Data dir     : ${devDataDir}`)
  console.log(`[DevPreview] WebView2 dir : ${webviewDir}`)
  console.log(`[DevPreview] Renderer HMR : http://localhost:${port}`)
  console.log('[DevPreview] Tip          : Press Ctrl+F12 in window to toggle DevTools')

  if (devUrlOccupied && !extraArgs.includes('--no-dev-server-wait')) {
    console.error(`[DevPreview] Port ${port} is already in use. Close the existing dev server or set LX_DEV_RENDERER_PORT.`)
    process.exit(1)
  }

  const tauriCliEntry = require.resolve('@tauri-apps/cli/tauri.js', { paths: [rootDir] })
  const child = spawn(process.execPath, [tauriCliEntry, 'dev', ...extraArgs], {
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

  const forwardSignal = signal => {
    if (!child.killed) {
      child.kill(signal)
    }
  }

  process.on('SIGINT', () => forwardSignal('SIGINT'))
  process.on('SIGTERM', () => forwardSignal('SIGTERM'))

  child.on('exit', (code, signal) => {
    if (signal) {
      process.kill(process.pid, signal)
      return
    }
    process.exit(code ?? 0)
  })
}

main().catch(err => {
  console.error('[DevPreview] Failed to start:', err)
  process.exit(1)
})
