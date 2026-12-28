import assert from 'node:assert/strict'
import { describe, it } from 'node:test'
import {
  isBoilerplatePureMusic,
  isPureMusicLine,
  removeLrcDisplayMetadata,
} from '../src/renderer/core/music/lyricMetadata.ts'

describe('lyricMetadata.isPureMusicLine', () => {
  it('recognizes pure-music boilerplate variants', () => {
    assert.equal(isPureMusicLine('纯音乐，请欣赏'), true)
    assert.equal(isPureMusicLine('此歌曲为没有填词的纯音乐'), true)
    assert.equal(isPureMusicLine('instrumental'), true)
    assert.equal(isPureMusicLine('暂无歌词'), true)
    assert.equal(isPureMusicLine('没有填词'), true)
  })

  it('does not treat real lyrics or empty input as pure-music boilerplate', () => {
    assert.equal(isPureMusicLine('这是一首很温柔的歌'), false)
    assert.equal(isPureMusicLine(''), false)
    assert.equal(isPureMusicLine(null), false)
  })
})

describe('lyricMetadata.isBoilerplatePureMusic', () => {
  it('detects sources made only of metadata headers and pure-music notice', () => {
    const source = [
      '[ti:夜曲]',
      '[ar:周杰伦]',
      '[00:00.00]纯音乐，请欣赏',
      '[00:04.00]//',
    ].join('\n')
    assert.equal(isBoilerplatePureMusic(source), true)
  })

  it('returns false when any real lyric line exists', () => {
    const source = [
      '[00:00.00]纯音乐，请欣赏',
      '[00:05.00]一群嗜血的蚂蚁',
    ].join('\n')
    assert.equal(isBoilerplatePureMusic(source), false)
  })

  it('handles empty input safely', () => {
    assert.equal(isBoilerplatePureMusic(''), false)
    assert.equal(isBoilerplatePureMusic(null), false)
  })
})

describe('lyricMetadata.removeLrcDisplayMetadata', () => {
  it('strips standalone metadata tags but keeps functional [offset:] tags', () => {
    const source = [
      '[ti:Song]',
      '[ar:Artist]',
      '[offset:500]',
      '[00:01.00]First lyric line',
      '[00:02.00]Second lyric line',
    ].join('\n')
    const result = removeLrcDisplayMetadata(source)
    assert.equal(result?.includes('[ti:Song]'), false)
    assert.equal(result?.includes('[ar:Artist]'), false)
    assert.equal(result?.includes('[offset:500]'), true)
    assert.equal(result?.includes('[00:01.00]First lyric line'), true)
  })

  it('strips contiguous initial production credits while keeping lyric content', () => {
    const source = [
      '[00:00.00]作词：甲',
      '[00:01.00]作曲：乙',
      '[00:02.00]编曲：丙',
      '[00:15.00]第一句歌词',
      '[00:20.00]第二句歌词',
    ].join('\n')
    const result = removeLrcDisplayMetadata(source)
    assert.equal(result?.includes('作词'), false)
    assert.equal(result?.includes('作曲'), false)
    assert.equal(result?.includes('编曲'), false)
    assert.equal(result?.includes('第一句歌词'), true)
    assert.equal(result?.includes('第二句歌词'), true)
  })

  it('strips compound credit labels such as 配唱制作人 and 母带工程师', () => {
    const source = [
      '[00:00.00]配唱制作人：甲',
      '[00:01.00]母带工程师：乙',
      '[00:10.00]正文',
    ].join('\n')
    const result = removeLrcDisplayMetadata(source) ?? ''
    assert.equal(result.includes('配唱制作人'), false)
    assert.equal(result.includes('母带工程师'), false)
    assert.equal(result.trim(), '[00:10.00]正文')
  })

  it('keeps dialogue lines and isolated generic colon lines intact', () => {
    const dialogue = '[00:01.00]我：你好[00:02.00]你：再见'
    assert.equal(removeLrcDisplayMetadata(dialogue), dialogue)

    const singleGeneric = '[00:01.00]备注：这是一句歌词\n[00:02.00]第二句'
    assert.equal(removeLrcDisplayMetadata(singleGeneric), singleGeneric)
  })

  it('preserves inline word-timing tags in lyric lines', () => {
    const source = [
      '[00:00.00]作词：甲',
      '[00:01.00][00:00.00]<0,300>Hello <300,400>world',
    ].join('\n')
    const result = removeLrcDisplayMetadata(source) ?? ''
    assert.equal(result.includes('作词'), false)
    assert.equal(result.trim(), '[00:01.00][00:00.00]<0,300>Hello <300,400>world')
  })

  it('collapses pure-music payloads to an empty string', () => {
    const source = '[ti:Pure]\n[00:00.00]纯音乐，请欣赏\n[00:05.00]纯音乐，请欣赏'
    assert.equal(removeLrcDisplayMetadata(source), '')
  })

  it('strips UTF-8 BOM and returns empty when no timed text remains', () => {
    assert.equal(removeLrcDisplayMetadata('\uFEFF[00:00.00]   \n[00:01.00]'), '')
  })

  it('returns the original string unchanged when no metadata is present', () => {
    const source = '[00:01.00]歌詞一\r\n[00:02.00]歌詞二'
    assert.equal(removeLrcDisplayMetadata(source), source)
  })

  it('forwards nullish inputs untouched', () => {
    assert.equal(removeLrcDisplayMetadata(null), null)
    assert.equal(removeLrcDisplayMetadata(undefined), undefined)
  })
})
