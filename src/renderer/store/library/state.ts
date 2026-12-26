import { reactive, ref, shallowRef } from '@common/utils/vueTools'

/**
 * 已收藏的专辑（显式实体，来自 SQLite `library_albums`）。
 * 用 shallowRef 存放整个数组：状态更新一律替换数组引用，避免深层代理开销。
 */
export const savedAlbums = shallowRef<LX.Library.AlbumInfo[]>([])

/**
 * 已收藏的艺人（显式实体，来自 SQLite `library_artists`）。
 */
export const savedArtists = shallowRef<LX.Library.ArtistInfo[]>([])

/**
 * 艺人头像缓存，key 为 `makeArtistAvatarCacheKey(source, name)`。
 * 用 reactive 以便头像异步解析完成后 UI 能立即响应式更新。
 */
export const artistAvatarCache = reactive<Record<string, LX.Library.ArtistAvatarCacheEntry>>({})

export const libraryInitialized = ref(false)

/**
 * 显式实体（专辑/艺人）或收藏列表变化时递增，供派生选择器作为额外的响应式依赖。
 */
export const libraryRevision = ref(0)

export const makeLibraryAlbumId = (source: LX.Source, albumId: string) => `${source}__album__${albumId}`

export const makeLibraryArtistId = (source: LX.Source, singerIdOrName: string) => `${source}__singer__${singerIdOrName}`

export const makeArtistAvatarCacheKey = (source: LX.Source, name: string) => `${source}::${name.trim().toLowerCase()}`

export const makeUnifiedArtistAvatarCacheKey = (name: string) => `unified::${name.trim().toLowerCase()}`
