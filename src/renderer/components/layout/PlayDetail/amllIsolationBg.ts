/**
 * Low-overhead WebGL1 procedural lyric background adapted from
 * amll-dev/amll-player (`@applemusic-like-lyrics/core` IsolationRenderer).
 *
 * Optimizations over MeshGradientRenderer (0.5.2):
 * - Single fullscreen quad draw (0 FBOs, 0 MSAA, 0 depth/stencil, 0 mesh subdivision, 0 textures)
 * - Backing store capped to <= 420x280 CSS*0.35 (~98k px max regardless of DPI)
 * - Deterministic 4-color OkLab dominant palette extraction with bounded phase wrap
 * - Timer-gated rAF pacing (30 FPS during palette morph, 24 FPS steady, 0 wakeups when static)
 */

import { clearPaletteScratch, extractDominantOkLabPalette, srgbToOkLab, type ColorVec3 } from './amllPalette'
import { invokeHttpBin } from '@renderer/utils/httpBin'
import { onWindowDeepSleep } from '@renderer/core/windowLifecycle'

const TAU = Math.PI * 2
const DEG_TO_RAD = Math.PI / 180
const COLOR_COUNT = 4
const PALETTE_TRANSITION_MS = 420
const SCRIM_TRANSITION_MS = 200
const TRANSITION_INTERVAL_MS = 1000 / 30
const STEADY_INTERVAL_MS = 1000 / 24
const NOISE_CYCLE_RAD_PER_MS = TAU / 42000

const BACKING_SCALE = 0.35
const MIN_BACKING_WIDTH = 160
const MAX_BACKING_WIDTH = 420
const MIN_BACKING_HEIGHT = 100
const MAX_BACKING_HEIGHT = 280

const STATIC_BACKING_SCALE = 0.22
const MIN_STATIC_BACKING_WIDTH = 128
const MAX_STATIC_BACKING_WIDTH = 256
const MIN_STATIC_BACKING_HEIGHT = 80
const MAX_STATIC_BACKING_HEIGHT = 170

const DEFAULT_COLORS: readonly ColorVec3[] = [
  [0.07, 0.1, 0.14],
  [0.11, 0.15, 0.2],
  [0.05, 0.08, 0.12],
  [0.09, 0.12, 0.17],
]

const DEFAULT_OKLAB_COLORS = new Float32Array(DEFAULT_COLORS.flatMap(srgbToOkLab))

const VERT_SHADER = `
attribute vec2 a_position;
void main() {
  gl_Position = vec4(a_position, 0.0, 1.0);
}
`

function buildFragShader(useHighp: boolean): string {
  const precisionLine = useHighp ? 'precision highp float;' : 'precision mediump float;'
  return `
${precisionLine}

uniform vec2 u_resolution;
uniform vec2 u_phases;
uniform vec3 u_colors[4];
uniform vec3 u_random;
uniform vec4 u_flowParams;
uniform float u_angleJitter;
uniform float u_lyricScrim;
uniform float u_lowFreq;

const float PI = 3.141592653589793;

vec2 rotatePoint(vec2 point, float angle) {
  float s = sin(angle);
  float c = cos(angle);
  return vec2(point.x * c - point.y * s, point.x * s + point.y * c);
}

vec2 gradientHash(vec2 point) {
  return fract(sin(vec2(
    dot(point, vec2(127.1, 311.7)),
    dot(point, vec2(269.5, 183.3))
  )) * 43758.5453);
}

float gradientNoise(vec2 point) {
  vec2 cell = floor(point);
  vec2 offset = fract(point);
  vec2 eased = offset * offset * (3.0 - 2.0 * offset);
  float lower = mix(
    dot(-1.0 + 2.0 * gradientHash(cell), offset),
    dot(-1.0 + 2.0 * gradientHash(cell + vec2(1.0, 0.0)), offset - vec2(1.0, 0.0)),
    eased.x
  );
  float upper = mix(
    dot(-1.0 + 2.0 * gradientHash(cell + vec2(0.0, 1.0)), offset - vec2(0.0, 1.0)),
    dot(-1.0 + 2.0 * gradientHash(cell + vec2(1.0, 1.0)), offset - vec2(1.0, 1.0)),
    eased.x
  );
  return 0.5 + 0.5 * mix(lower, upper, eased.y);
}

float encodeSrgb(float channel) {
  return channel <= 0.0031308
    ? 12.92 * channel
    : 1.055 * pow(max(channel, 0.0), 1.0 / 2.4) - 0.055;
}

vec3 okLabToSrgb(vec3 color) {
  float lRoot = color.x + 0.3963377774 * color.y + 0.2158037573 * color.z;
  float mRoot = color.x - 0.1055613458 * color.y - 0.0638541728 * color.z;
  float sRoot = color.x - 0.0894841775 * color.y - 1.2914855480 * color.z;

  float l = lRoot * lRoot * lRoot;
  float m = mRoot * mRoot * mRoot;
  float s = sRoot * sRoot * sRoot;

  vec3 linearColor = vec3(
    4.0767416621 * l - 3.3077115913 * m + 0.2309699292 * s,
    -1.2684380046 * l + 2.6097574011 * m - 0.3413193965 * s,
    -0.0041960863 * l - 0.7034186147 * m + 1.7076147010 * s
  );

  return vec3(
    encodeSrgb(linearColor.r),
    encodeSrgb(linearColor.g),
    encodeSrgb(linearColor.b)
  );
}

float interleavedGradientNoise(vec2 position) {
  return fract(52.9829189 * fract(dot(position, vec2(0.06711056, 0.00583715))));
}

vec3 screenSpaceDither(vec2 screenPosition) {
  vec2 pos = screenPosition + u_random.xy * 53.0;
  vec3 noise = vec3(
    interleavedGradientNoise(pos),
    interleavedGradientNoise(pos + vec2(17.0, 59.0)),
    interleavedGradientNoise(pos + vec2(71.0, 23.0))
  );
  return (noise - 0.5) * (0.65 / 255.0);
}

void main() {
  vec2 uv = gl_FragCoord.xy / u_resolution;
  vec2 gradientPoint = uv - 0.5;

  // Bounded circular orbit inside gradientNoise prevents unbounded float drift.
  float noisePhase = u_phases.x;
  vec2 noiseCoord = vec2(
    1.6 + cos(noisePhase) * 1.35 + u_random.x * 0.25,
    gradientPoint.x * gradientPoint.y + sin(noisePhase) * 0.95 + u_random.y * 0.25
  );
  float degree = gradientNoise(noiseCoord);
  float noiseAngle = ((degree - 0.5) * 720.0 + 180.0) * PI / 180.0;
  gradientPoint = rotatePoint(gradientPoint, noiseAngle + u_angleJitter);

  float frequency = u_flowParams.x;
  float amplitude = u_flowParams.y;
  float wavePhase = u_phases.y;

  gradientPoint.x += sin(gradientPoint.y * frequency + wavePhase) / amplitude;
  gradientPoint.y += sin(gradientPoint.x * frequency * 1.5 + wavePhase) / (amplitude * 0.5);

  float rotatedX = rotatePoint(gradientPoint, u_flowParams.w).x;
  float horizontal = smoothstep(-0.32, 0.24, rotatedX);
  float vertical = 1.0 - smoothstep(-0.32, 0.52, gradientPoint.y);

  vec3 okLabColor = mix(
    mix(u_colors[0], u_colors[1], horizontal),
    mix(u_colors[2], u_colors[3], horizontal),
    vertical
  );

  // Subtle chroma boost & soft-knee highlight ceiling keep white lyrics crisp without crushing dark covers.
  float chromaBoost = mix(1.12, 1.16, u_lyricScrim);
  okLabColor.yz *= chromaBoost;

  float maxL = mix(0.80, 0.72, u_lyricScrim);
  float l = okLabColor.x;
  float lifted = max(l, 0.16) + 0.045 * (1.0 - smoothstep(0.16, 0.48, l));
  float knee = 0.52;
  if (lifted > knee) {
    float excess = lifted - knee;
    float span = max(maxL - knee, 0.01);
    lifted = knee + (span * excess) / (span + excess);
  }
  float flowGlow = 0.018 * sin(gradientPoint.x * 3.1 - wavePhase) * cos(gradientPoint.y * 2.7 + noisePhase);
  okLabColor.x = clamp(lifted + flowGlow + u_lowFreq * 0.032, 0.15, maxL);

  vec3 srgb = okLabToSrgb(okLabColor) + screenSpaceDither(gl_FragCoord.xy);
  gl_FragColor = vec4(clamp(srgb, 0.0, 1.0), 1.0);
}
`
}

function lerp(from: number, to: number, amount: number): number {
  return from + (to - from) * amount
}

function clampInt(value: number, min: number, max: number): number {
  return Math.min(max, Math.max(min, Math.round(value)))
}

const SOFTWARE_WEBGL_RENDERER_RE = /swiftshader|microsoft basic render|llvmpipe|software adapter/i

function acquireWebGLContext(canvas: HTMLCanvasElement): WebGLRenderingContext | null {
  const fastOpts: WebGLContextAttributes = {
    alpha: false,
    antialias: false,
    depth: false,
    stencil: false,
    preserveDrawingBuffer: false,
  }
  const gl = (
    canvas.getContext('webgl', fastOpts) ??
    (canvas.getContext('experimental-webgl', fastOpts) as WebGLRenderingContext | null) ??
    canvas.getContext('webgl') ??
    (canvas.getContext('webgl2', fastOpts) as WebGLRenderingContext | null)
  )
  if (!gl) return null

  // A software rasterizer (SwiftShader / Basic Render Driver / llvmpipe) cannot
  // run the procedural shader without burning the CPU: reject it so the caller
  // falls back to the lightweight CSS gradient.
  const debugExt = gl.getExtension('WEBGL_debug_renderer_info')
  const renderer = debugExt
    ? String(gl.getParameter(debugExt.UNMASKED_RENDERER_WEBGL) ?? '')
    : String(gl.getParameter(gl.RENDERER) ?? '')
  if (SOFTWARE_WEBGL_RENDERER_RE.test(renderer)) {
    gl.getExtension('WEBGL_lose_context')?.loseContext()
    throw new Error('Software WebGL renderer rejected')
  }

  return gl
}

export interface IsolationBgCallbacks {
  sampleLowFreq?: () => number
  onError?: (error: unknown) => void
}

export class AmllIsolationBackground {
  readonly canvas: HTMLCanvasElement

  private gl: WebGLRenderingContext | null = null
  private program: WebGLProgram | null = null
  private vertShader: WebGLShader | null = null
  private fragShader: WebGLShader | null = null
  private quadBuffer: WebGLBuffer | null = null
  private resizeObserver: ResizeObserver | null = null

  private uResolution: WebGLUniformLocation | null = null
  private uPhases: WebGLUniformLocation | null = null
  private uColors: WebGLUniformLocation | null = null
  private uRandom: WebGLUniformLocation | null = null
  private uFlowParams: WebGLUniformLocation | null = null
  private uAngleJitter: WebGLUniformLocation | null = null
  private uLyricScrim: WebGLUniformLocation | null = null
  private uLowFreq: WebGLUniformLocation | null = null

  private targetWidth = MIN_BACKING_WIDTH
  private targetHeight = MIN_BACKING_HEIGHT
  private currentWidth = 0
  private currentHeight = 0

  private disposed = false
  private contextLost = false
  private paused = true
  private staticMode = true
  private lowPowerStatic = false
  private hasLoadedAlbum = false
  private albumRequestId = 0

  private delayTimerId = 0
  private rafId = 0
  private lastTickTime = 0
  private lastFrameTime = Number.NaN

  private noisePhase = 0
  private wavePhase = 0
  private paletteTransitionElapsed = PALETTE_TRANSITION_MS
  private lyricScrim = 1
  private lyricScrimTarget = 1
  private smoothedVolume = 0

  private readonly fromColors = new Float32Array(DEFAULT_OKLAB_COLORS)
  private readonly toColors = new Float32Array(DEFAULT_OKLAB_COLORS)
  private readonly colorBuffer = new Float32Array(DEFAULT_OKLAB_COLORS)
  private readonly nextColors = new Float32Array(COLOR_COUNT * 3)
  private readonly randomValues = new Float32Array(3)
  private readonly flowParams = new Float32Array(4)
  private readonly paletteOrder = new Uint8Array(COLOR_COUNT)
  private angleJitter = 0

  constructor(private callbacks: IsolationBgCallbacks = {}) {
    this.canvas = document.createElement('canvas')
    this.canvas.setAttribute('aria-hidden', 'true')

    const gl = acquireWebGLContext(this.canvas)
    if (!gl) {
      throw new Error('WebGL context is unavailable')
    }
    this.gl = gl
    this.rollRandomParameters()
    this.initGLResources(gl)

    this.canvas.addEventListener('webglcontextlost', this.onContextLost)
    this.canvas.addEventListener('webglcontextrestored', this.onContextRestored)

    this.resizeObserver = new ResizeObserver(() => {
      this.updateTargetDimensions()
    })
    this.resizeObserver.observe(this.canvas)
    this.updateTargetDimensions()
  }

  private updateTargetDimensions(): void {
    const cssW = this.canvas.clientWidth || 1114
    const cssH = this.canvas.clientHeight || 718
    const scale = this.lowPowerStatic ? STATIC_BACKING_SCALE : BACKING_SCALE
    const minW = this.lowPowerStatic ? MIN_STATIC_BACKING_WIDTH : MIN_BACKING_WIDTH
    const maxW = this.lowPowerStatic ? MAX_STATIC_BACKING_WIDTH : MAX_BACKING_WIDTH
    const minH = this.lowPowerStatic ? MIN_STATIC_BACKING_HEIGHT : MIN_BACKING_HEIGHT
    const maxH = this.lowPowerStatic ? MAX_STATIC_BACKING_HEIGHT : MAX_BACKING_HEIGHT
    const nextW = clampInt(cssW * scale, minW, maxW)
    const nextH = clampInt(cssH * scale, minH, maxH)
    if (nextW === this.targetWidth && nextH === this.targetHeight) return
    this.targetWidth = nextW
    this.targetHeight = nextH
    if (this.lowPowerStatic && this.staticMode) {
      if (!this.paused) this.drawFrame()
      return
    }
    this.scheduleNextTick(true)
  }

  private initGLResources(gl: WebGLRenderingContext): void {
    const precisionFormat = gl.getShaderPrecisionFormat(gl.FRAGMENT_SHADER, gl.HIGH_FLOAT)
    const useHighp = Boolean(precisionFormat && precisionFormat.precision > 0)

    const vs = this.compileShader(gl, gl.VERTEX_SHADER, VERT_SHADER)
    let fs: WebGLShader | null = null
    let prog: WebGLProgram | null = null
    try {
      fs = this.compileShader(gl, gl.FRAGMENT_SHADER, buildFragShader(useHighp))
      prog = gl.createProgram()
      if (!prog) throw new Error('Failed to create WebGL program')
      gl.attachShader(prog, vs)
      gl.attachShader(prog, fs)
      gl.linkProgram(prog)
      if (!gl.getProgramParameter(prog, gl.LINK_STATUS)) {
        const log = gl.getProgramInfoLog(prog) ?? 'unknown'
        throw new Error(`Failed to link shader program: ${log}`)
      }
    } catch (err) {
      gl.deleteShader(vs)
      if (fs) gl.deleteShader(fs)
      if (prog) gl.deleteProgram(prog)
      throw err
    }

    const buf = gl.createBuffer()
    if (!buf) {
      gl.deleteProgram(prog)
      gl.deleteShader(vs)
      gl.deleteShader(fs)
      throw new Error('Failed to create quad buffer')
    }

    gl.bindBuffer(gl.ARRAY_BUFFER, buf)
    gl.bufferData(
      gl.ARRAY_BUFFER,
      new Float32Array([-1, -1, 1, -1, -1, 1, -1, 1, 1, -1, 1, 1]),
      gl.STATIC_DRAW,
    )

    const posAttr = gl.getAttribLocation(prog, 'a_position')
    if (posAttr < 0) {
      gl.deleteBuffer(buf)
      gl.deleteProgram(prog)
      gl.deleteShader(vs)
      gl.deleteShader(fs)
      throw new Error('Missing a_position attribute')
    }

    gl.useProgram(prog)
    gl.enableVertexAttribArray(posAttr)
    gl.vertexAttribPointer(posAttr, 2, gl.FLOAT, false, 0, 0)

    this.vertShader = vs
    this.fragShader = fs
    this.program = prog
    this.quadBuffer = buf

    this.uResolution = gl.getUniformLocation(prog, 'u_resolution')
    this.uPhases = gl.getUniformLocation(prog, 'u_phases')
    this.uColors = gl.getUniformLocation(prog, 'u_colors[0]')
    this.uRandom = gl.getUniformLocation(prog, 'u_random')
    this.uFlowParams = gl.getUniformLocation(prog, 'u_flowParams')
    this.uAngleJitter = gl.getUniformLocation(prog, 'u_angleJitter')
    this.uLyricScrim = gl.getUniformLocation(prog, 'u_lyricScrim')
    this.uLowFreq = gl.getUniformLocation(prog, 'u_lowFreq')
  }

  private compileShader(gl: WebGLRenderingContext, type: number, source: string): WebGLShader {
    const shader = gl.createShader(type)
    if (!shader) throw new Error('Failed to allocate WebGL shader')
    gl.shaderSource(shader, source)
    gl.compileShader(shader)
    if (!gl.getShaderParameter(shader, gl.COMPILE_STATUS)) {
      const log = gl.getShaderInfoLog(shader) ?? 'unknown'
      gl.deleteShader(shader)
      throw new Error(`Shader compilation failed: ${log}`)
    }
    return shader
  }

  private releaseGLResources(): void {
    const gl = this.gl
    if (!gl) return
    if (this.quadBuffer) gl.deleteBuffer(this.quadBuffer)
    if (this.program) gl.deleteProgram(this.program)
    if (this.vertShader) gl.deleteShader(this.vertShader)
    if (this.fragShader) gl.deleteShader(this.fragShader)
    this.quadBuffer = null
    this.program = null
    this.vertShader = null
    this.fragShader = null
  }

  private readonly onContextLost = (event: Event): void => {
    event.preventDefault()
    this.contextLost = true
    this.cancelScheduledTick()
  }

  private readonly onContextRestored = (): void => {
    if (this.disposed || !this.gl) return
    try {
      this.initGLResources(this.gl)
    } catch (err) {
      this.releaseGLResources()
      this.callbacks.onError?.(err)
      return
    }
    this.contextLost = false
    this.currentWidth = 0
    this.currentHeight = 0
    this.resetClock()
    this.scheduleNextTick(true)
  }

  private rollRandomParameters(): void {
    for (let i = 0; i < this.randomValues.length; i++) {
      this.randomValues[i] = Math.random() * TAU
    }
    const direction = Math.random() < 0.5 ? -1 : 1
    this.flowParams[0] = lerp(4.2, 5.4, Math.random())
    this.flowParams[1] = lerp(22, 28, Math.random())
    this.flowParams[2] = lerp(0.55, 0.78, Math.random()) * direction
    this.flowParams[3] = (-5 + (Math.random() - 0.5) * 12) * DEG_TO_RAD
    this.angleJitter = (Math.random() - 0.5) * 0.3

    for (let i = 0; i < COLOR_COUNT; i++) {
      this.paletteOrder[i] = i
    }
    for (let i = COLOR_COUNT - 1; i > 0; i--) {
      const j = Math.floor(Math.random() * (i + 1))
      const tmp = this.paletteOrder[i]
      this.paletteOrder[i] = this.paletteOrder[j]
      this.paletteOrder[j] = tmp
    }
  }

  setHasLyric(hasLyric: boolean): void {
    const next = hasLyric ? 1 : 0
    if (next === this.lyricScrimTarget) return
    this.lyricScrimTarget = next
    if (this.lowPowerStatic && this.staticMode) {
      this.lyricScrim = next
      if (!this.paused) this.drawFrame()
      return
    }
    this.scheduleNextTick(false)
  }

  setLowPowerStatic(enable: boolean): void {
    if (this.lowPowerStatic === enable) return
    this.lowPowerStatic = enable
    this.updateTargetDimensions()
    if (enable) {
      this.staticMode = true
      this.smoothedVolume = 0
      this.paletteTransitionElapsed = PALETTE_TRANSITION_MS
      this.fromColors.set(this.toColors)
      this.lyricScrim = this.lyricScrimTarget
      this.cancelScheduledTick()
      this.lastFrameTime = Number.NaN
      if (!this.paused) this.drawFrame()
    }
  }

  setStaticMode(enable: boolean): void {
    const effective = enable || this.lowPowerStatic
    if (this.staticMode === effective) return
    this.staticMode = effective
    this.resetClock()
    if (effective) {
      this.smoothedVolume = 0
      if (this.lowPowerStatic) {
        this.cancelScheduledTick()
        this.lastFrameTime = Number.NaN
        if (!this.paused) this.drawFrame()
        return
      }
      // Render one settled frame if needed, then stop waking the timer loop.
      this.scheduleNextTick(true)
    } else if (!this.paused) {
      this.scheduleNextTick(true)
    }
  }

  pause(): void {
    this.paused = true
    this.smoothedVolume = 0
    this.cancelScheduledTick()
  }

  resume(): void {
    if (this.disposed || this.contextLost) return
    const wasPaused = this.paused
    this.paused = false
    if (wasPaused) {
      this.resetClock()
      this.drawFrame()
      if (!this.staticMode || this.isInTransition()) {
        this.scheduleNextTick(false)
      }
    }
  }

  async setAlbum(image: HTMLImageElement, cacheKey?: string): Promise<void> {
    if (this.disposed) return
    const requestId = ++this.albumRequestId
    this.rollRandomParameters()

    let okLabPalette: Float32Array
    try {
      okLabPalette = await extractDominantOkLabPalette(image, COLOR_COUNT, cacheKey)
    } catch {
      if (this.disposed || requestId !== this.albumRequestId) return
      okLabPalette = DEFAULT_OKLAB_COLORS
    }
    if (this.disposed || requestId !== this.albumRequestId) return

    for (let i = 0; i < COLOR_COUNT; i++) {
      const srcIdx = this.paletteOrder[i] * 3
      const dstIdx = i * 3
      this.nextColors[dstIdx] = okLabPalette[srcIdx]
      this.nextColors[dstIdx + 1] = okLabPalette[srcIdx + 1]
      this.nextColors[dstIdx + 2] = okLabPalette[srcIdx + 2]
    }

    this.updateColorBuffer()
    if (!this.hasLoadedAlbum || this.lowPowerStatic) {
      this.hasLoadedAlbum = true
      this.fromColors.set(this.nextColors)
      this.toColors.set(this.nextColors)
      this.paletteTransitionElapsed = PALETTE_TRANSITION_MS
    } else {
      this.fromColors.set(this.colorBuffer)
      this.toColors.set(this.nextColors)
      this.paletteTransitionElapsed = 0
    }
    this.resetClock()
    if (!this.paused) {
      this.drawFrame()
      if (!this.staticMode || this.isInTransition()) {
        this.scheduleNextTick(false)
      }
    }
  }

  private updateColorBuffer(): void {
    if (this.paletteTransitionElapsed >= PALETTE_TRANSITION_MS) {
      this.colorBuffer.set(this.toColors)
      return
    }
    const progress = this.paletteTransitionElapsed / PALETTE_TRANSITION_MS
    const eased = progress * progress * (3 - 2 * progress)
    for (let i = 0; i < this.colorBuffer.length; i++) {
      this.colorBuffer[i] = lerp(this.fromColors[i], this.toColors[i], eased)
    }
  }

  private resetClock(): void {
    const now = performance.now()
    this.lastFrameTime = now
    this.lastTickTime = now
  }

  private cancelScheduledTick(): void {
    if (this.delayTimerId) {
      window.clearTimeout(this.delayTimerId)
      this.delayTimerId = 0
    }
    if (this.rafId) {
      window.cancelAnimationFrame(this.rafId)
      this.rafId = 0
    }
  }

  private isInTransition(): boolean {
    return (
      this.paletteTransitionElapsed < PALETTE_TRANSITION_MS ||
      Math.abs(this.lyricScrimTarget - this.lyricScrim) > 0.002
    )
  }

  private scheduleNextTick(immediate: boolean): void {
    if (this.disposed || this.paused || this.contextLost) return
    if (this.delayTimerId || this.rafId) {
      if (!immediate) return
      this.cancelScheduledTick()
    }

    if (immediate) {
      this.rafId = window.requestAnimationFrame(this.onFrame)
      return
    }

    const intervalMs = this.isInTransition() ? TRANSITION_INTERVAL_MS : STEADY_INTERVAL_MS
    const elapsed = performance.now() - this.lastTickTime
    const remainingMs = intervalMs - elapsed
    if (remainingMs <= 12) {
      this.rafId = window.requestAnimationFrame(this.onFrame)
      return
    }

    // Sleep with a lightweight timer so 120Hz displays do not wake JS at 120fps only to skip frames.
    this.delayTimerId = window.setTimeout(() => {
      this.delayTimerId = 0
      if (this.disposed || this.paused || this.contextLost) return
      this.rafId = window.requestAnimationFrame(this.onFrame)
    }, Math.max(4, Math.floor(remainingMs - 8)))
  }

  private readonly onFrame = (now: number): void => {
    this.rafId = 0
    if (this.disposed || this.paused || this.contextLost || !this.gl || !this.program) return

    if (Number.isNaN(this.lastFrameTime)) {
      this.lastFrameTime = now
    }
    const frameDelta = Math.min(Math.max(0, now - this.lastFrameTime), 250)
    this.lastFrameTime = now
    this.lastTickTime = now

    if (!this.staticMode) {
      const targetVol = this.callbacks.sampleLowFreq ? this.callbacks.sampleLowFreq() : 0
      const smoothing = targetVol >= this.smoothedVolume ? 0.28 : 0.1
      this.smoothedVolume += (targetVol - this.smoothedVolume) * smoothing

      this.noisePhase = (this.noisePhase + frameDelta * NOISE_CYCLE_RAD_PER_MS) % TAU
      const speedMul = 1 + 0.35 * this.smoothedVolume
      this.wavePhase = (((this.wavePhase + (frameDelta / 1000) * this.flowParams[2] * speedMul) % TAU) + TAU) % TAU
    } else {
      this.smoothedVolume = 0
    }

    if (this.paletteTransitionElapsed < PALETTE_TRANSITION_MS) {
      this.paletteTransitionElapsed = Math.min(
        PALETTE_TRANSITION_MS,
        this.paletteTransitionElapsed + Math.max(frameDelta, 16),
      )
    }
    if (Math.abs(this.lyricScrimTarget - this.lyricScrim) > 0.002) {
      const scrimStep = Math.min(1, Math.max(frameDelta, 16) / SCRIM_TRANSITION_MS)
      this.lyricScrim += (this.lyricScrimTarget - this.lyricScrim) * scrimStep
    } else {
      this.lyricScrim = this.lyricScrimTarget
    }

    this.drawFrame()

    if (this.staticMode && !this.isInTransition()) {
      this.lastFrameTime = Number.NaN
      return
    }
    this.scheduleNextTick(false)
  }

  private drawFrame(): void {
    const gl = this.gl
    const prog = this.program
    if (!gl || !prog) return

    if (this.targetWidth !== this.currentWidth || this.targetHeight !== this.currentHeight) {
      this.currentWidth = this.targetWidth
      this.currentHeight = this.targetHeight
      this.canvas.width = this.targetWidth
      this.canvas.height = this.targetHeight
      gl.viewport(0, 0, this.targetWidth, this.targetHeight)
    }
    if (this.currentWidth <= 0 || this.currentHeight <= 0) return

    this.updateColorBuffer()

    gl.useProgram(prog)
    if (this.uResolution) gl.uniform2f(this.uResolution, this.currentWidth, this.currentHeight)
    if (this.uPhases) gl.uniform2f(this.uPhases, this.noisePhase, this.wavePhase)
    if (this.uColors) gl.uniform3fv(this.uColors, this.colorBuffer)
    if (this.uRandom) gl.uniform3fv(this.uRandom, this.randomValues)
    if (this.uFlowParams) {
      gl.uniform4f(
        this.uFlowParams,
        this.flowParams[0],
        this.flowParams[1],
        this.flowParams[2],
        this.flowParams[3],
      )
    }
    if (this.uAngleJitter) gl.uniform1f(this.uAngleJitter, this.angleJitter)
    if (this.uLyricScrim) gl.uniform1f(this.uLyricScrim, this.lyricScrim)
    if (this.uLowFreq) gl.uniform1f(this.uLowFreq, this.smoothedVolume)

    gl.drawArrays(gl.TRIANGLES, 0, 6)
  }

  isHealthy(): boolean {
    return !this.disposed && !this.contextLost && this.gl != null && !this.gl.isContextLost()
  }

  setCallbacks(callbacks: IsolationBgCallbacks = {}): void {
    this.callbacks = callbacks
  }

  detach(): void {
    this.albumRequestId++
    this.pause()
    this.callbacks = {}
    this.canvas.remove()
  }

  dispose(): void {
    if (this.disposed) return
    this.disposed = true
    this.albumRequestId++
    this.cancelScheduledTick()
    this.resizeObserver?.disconnect()
    this.resizeObserver = null
    this.canvas.removeEventListener('webglcontextlost', this.onContextLost)
    this.canvas.removeEventListener('webglcontextrestored', this.onContextRestored)

    this.releaseGLResources()
    try {
      this.gl?.getExtension('WEBGL_lose_context')?.loseContext()
    } catch {}
    this.gl = null
    this.canvas.width = 0
    this.canvas.height = 0
    this.canvas.remove()
    clearPaletteScratch()
  }
}

export interface LoadedAmllCover {
  image: HTMLImageElement
  blobUrl: string | null
}

const nonCorsCoverHosts = new Set<string>(['y.gtimg.cn', 'qpic.cn'])
let coverHttpReqId = 1000000
const POOLED_BG_IDLE_DISPOSE_MS = 30_000
let pooledBackground: AmllIsolationBackground | null = null
let pooledUsers = 0
let pooledIdleTimer: ReturnType<typeof setTimeout> | null = null
let deepSleepPoolHookRegistered = false

const clearPooledIdleTimer = () => {
  if (pooledIdleTimer === null) return
  clearTimeout(pooledIdleTimer)
  pooledIdleTimer = null
}

const ensureDeepSleepPoolCleanup = () => {
  if (deepSleepPoolHookRegistered) return
  deepSleepPoolHookRegistered = true
  onWindowDeepSleep(() => {
    clearPooledIdleTimer()
    if (pooledUsers === 0 && pooledBackground) {
      pooledBackground.dispose()
      pooledBackground = null
    }
  })
}

export const acquirePooledBackground = (callbacks: IsolationBgCallbacks): AmllIsolationBackground => {
  ensureDeepSleepPoolCleanup()
  clearPooledIdleTimer()
  pooledUsers++
  if (pooledBackground?.isHealthy()) {
    pooledBackground.setCallbacks(callbacks)
    return pooledBackground
  }
  if (pooledBackground) {
    pooledBackground.dispose()
    pooledBackground = null
  }
  pooledBackground = new AmllIsolationBackground(callbacks)
  return pooledBackground
}

export const releasePooledBackground = (bg: AmllIsolationBackground | null, forceDispose: boolean): void => {
  if (!bg) return
  clearPooledIdleTimer()
  if (pooledUsers > 0) pooledUsers--
  if (pooledUsers === 0) bg.detach()
  if (forceDispose && pooledUsers === 0) {
    if (pooledBackground === bg) pooledBackground = null
    bg.dispose()
    return
  }
  if (!forceDispose && pooledUsers === 0 && pooledBackground) {
    pooledIdleTimer = setTimeout(() => {
      pooledIdleTimer = null
      if (pooledUsers === 0 && pooledBackground) {
        pooledBackground.dispose()
        pooledBackground = null
      }
    }, POOLED_BG_IDLE_DISPOSE_MS)
  }
}

const getHostname = (source: string): string => {
  try {
    return new URL(source).hostname.toLowerCase()
  } catch {
    return ''
  }
}

const loadImageElement = async(url: string, useCrossOrigin: boolean, signal?: AbortSignal): Promise<HTMLImageElement> => {
  if (signal?.aborted) throw new Error('AMLL cover load aborted')
  const image = new Image()
  if (useCrossOrigin) image.crossOrigin = 'anonymous'
  image.decoding = 'async'

  try {
    await new Promise<void>((resolve, reject) => {
      const cleanup = () => {
        image.removeEventListener('load', onLoad)
        image.removeEventListener('error', onError)
        signal?.removeEventListener('abort', onAbort)
      }
      const onLoad = () => {
        cleanup()
        resolve()
      }
      const onError = () => {
        cleanup()
        reject(new Error('AMLL cover image failed to load'))
      }
      const onAbort = () => {
        cleanup()
        image.src = ''
        image.removeAttribute('src')
        reject(new Error('AMLL cover load aborted'))
      }
      image.addEventListener('load', onLoad)
      image.addEventListener('error', onError)
      signal?.addEventListener('abort', onAbort, { once: true })
      image.src = url
    })
  } catch (err) {
    image.src = ''
    image.removeAttribute('src')
    throw err
  }

  if (!image.naturalWidth || !image.naturalHeight) {
    image.src = ''
    image.removeAttribute('src')
    throw new Error('AMLL cover image has no valid dimensions')
  }

  return image
}

const fetchCoverBlobUrl = async(source: string): Promise<string> => {
  const reqId = ++coverHttpReqId
  const res = await invokeHttpBin({
    reqId,
    url: source,
    method: 'GET',
    headers: {
      Accept: 'image/avif,image/webp,image/png,image/jpeg,image/*,*/*;q=0.8',
    },
    body: null,
    form: null,
    formData: null,
    timeout: 12000,
    proxy: null,
    binary: true,
  })
  if (res.statusCode < 200 || res.statusCode >= 300 || res.bodyBytes.byteLength === 0) {
    throw new Error(`AMLL cover http_request_bin failed (${res.statusCode})`)
  }
  const rawType = res.headers['content-type']
  const contentType = Array.isArray(rawType) ? rawType[0] : (rawType ?? '')
  const mime = contentType.split(';')[0].trim()
  const blob = new Blob([res.bodyBytes.slice()], {
    type: mime.startsWith('image/') ? mime : 'image/jpeg',
  })
  return URL.createObjectURL(blob)
}

export const loadAmllCover = async(source: string, signal?: AbortSignal): Promise<LoadedAmllCover> => {
  if (!/^https?:\/\//i.test(source)) {
    return {
      image: await loadImageElement(source, false, signal),
      blobUrl: null,
    }
  }

  const host = getHostname(source)
  if (!nonCorsCoverHosts.has(host)) {
    try {
      return {
        image: await loadImageElement(source, true, signal),
        blobUrl: null,
      }
    } catch {
      if (signal?.aborted) throw new Error('AMLL cover load aborted')
    }
  }

  const blobUrl = await fetchCoverBlobUrl(source)
  if (signal?.aborted) {
    URL.revokeObjectURL(blobUrl)
    throw new Error('AMLL cover load aborted')
  }
  try {
    const image = await loadImageElement(blobUrl, false, signal)
    if (host) nonCorsCoverHosts.add(host)
    return { image, blobUrl }
  } catch (error) {
    URL.revokeObjectURL(blobUrl)
    throw error
  }
}
