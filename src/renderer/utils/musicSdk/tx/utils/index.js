
import { httpFetch } from '../../../request'
import { zzcSign } from './crypto'

export const signRequest = async(data) => {
  // Pass the exact stringified JSON body to Rust http_bridge so serde_json's
  // alphabetical key sorting (BTreeMap) cannot alter the signed payload bytes.
  const body = JSON.stringify(data)
  const sign = await zzcSign(body)
  return httpFetch(`https://u.y.qq.com/cgi-bin/musics.fcg?sign=${sign}`, {
    method: 'post',
    headers: {
      'User-Agent': 'QQMusic 14090508(android 12)',
      'Content-Type': 'application/json; charset=utf-8',
    },
    body,
  }).promise
}
