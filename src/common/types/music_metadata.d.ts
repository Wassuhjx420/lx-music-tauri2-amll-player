declare global {
  namespace LX {
    namespace MusicMetadataModule {
      interface IPicture {
        format: string
        data: Uint8Array
        type?: string
        description?: string
      }
      interface IAudioMetadata {
        common: {
          title?: string
          artists?: string[]
          artist?: string
          album?: string
          picture?: IPicture[]
          comment?: Array<string | { text?: string }>
          lyrics?: Array<string | { text?: string }>
        }
        format: {
          duration?: number
        }
        native: Record<string, Array<{ id: string, value: unknown }>>
      }
    }
  }
}

export {}
