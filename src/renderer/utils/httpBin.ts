import { invoke } from '@tauri-apps/api/core'

export interface HttpBinMeta {
  statusCode: number
  statusMessage?: string
  headers?: Record<string, string | string[]>
}

export interface HttpBinResponse {
  statusCode: number
  statusMessage: string
  headers: Record<string, string | string[]>
  bodyBytes: Uint8Array
}

export interface HttpBinRequestArgs {
  reqId: number
  url: string
  method?: string
  headers?: Record<string, string>
  body?: unknown
  form?: unknown
  formData?: unknown
  timeout?: number
  proxy?: unknown
  binary?: boolean
}

const utf8Decoder = new TextDecoder('utf-8')

export function decodeUtf8Bytes(bytes: Uint8Array): string {
  return utf8Decoder.decode(bytes)
}

/**
 * Unpack `[u32 metaLen LE][meta JSON][raw body bytes]` without JSON int-array overhead.
 */
export function decodeHttpBinFrame(payload: ArrayBuffer | Uint8Array): HttpBinResponse {
  const bytes = payload instanceof ArrayBuffer
    ? new Uint8Array(payload)
    : new Uint8Array(payload.buffer, payload.byteOffset, payload.byteLength)

  if (bytes.byteLength < 4) {
    throw new Error('Malformed http_request_bin frame')
  }

  const metaLen = new DataView(bytes.buffer, bytes.byteOffset, 4).getUint32(0, true)
  const metaEnd = 4 + metaLen
  if (metaEnd > bytes.byteLength) {
    throw new Error('Truncated http_request_bin metadata')
  }

  const meta = JSON.parse(utf8Decoder.decode(bytes.subarray(4, metaEnd))) as HttpBinMeta
  return {
    statusCode: meta.statusCode,
    statusMessage: meta.statusMessage ?? '',
    headers: meta.headers ?? {},
    bodyBytes: bytes.subarray(metaEnd),
  }
}

export async function invokeHttpBin(args: HttpBinRequestArgs): Promise<HttpBinResponse> {
  const frame = await invoke<ArrayBuffer | Uint8Array>('http_request_bin', {
    ...args,
  })
  return decodeHttpBinFrame(frame)
}
