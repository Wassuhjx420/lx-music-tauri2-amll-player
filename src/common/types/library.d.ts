declare namespace LX {
  namespace Library {
    type LibraryTabId = 'songs' | 'albums' | 'playlists' | 'artists'

    interface AlbumInfo {
      id: string
      source: LX.Source
      albumId: string
      name: string
      artist: string
      artistId?: string | null
      picUrl?: string | null
      publishTime?: string | null
      songCount?: number | null
      addedAt: number
    }

    interface ArtistInfo {
      id: string
      source: LX.Source
      singerId?: string | null
      name: string
      avatarUrl?: string | null
      addedAt: number
    }

    interface ArtistAvatarCacheEntry {
      cacheKey: string
      singerId?: string | null
      avatarUrl: string
      updatedAt: number
    }

    interface MigrationReport {
      migrated: boolean
      albumsMigrated: number
      artistsMigrated: number
      defaultListMigrated: boolean
    }

    interface ResolvedLibraryAlbum extends AlbumInfo {
      isSaved: boolean
      tracks: LX.Music.MusicInfo[]
      leadTrack?: LX.Music.MusicInfo | null
      yearLabel: string | null
    }

    interface ResolvedLibraryArtist {
      id: string
      source: LX.Source
      singerId?: string | null
      name: string
      avatarUrl: string | null
      fallbackCoverUrl: string | null
      isSaved: boolean
      trackCount: number
      albumCount: number
      weight: number
      addedAt: number
      leadTrack?: LX.Music.MusicInfo | null
    }
  }
}
