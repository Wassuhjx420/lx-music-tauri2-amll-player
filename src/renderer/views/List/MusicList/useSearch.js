export default ({ setSelectedIndex, handlePlayMusic, listRef }) => {
  const handleMusicSearchAction = ({ action, data: { index, isPlay } = {} }) => {
    switch (action) {
      case 'listClick':
        if (index < 0) return
        listRef.value.scrollToIndex(index, -150, true, () => {
          setSelectedIndex(index)
          setTimeout(() => {
            setSelectedIndex(-1)
            if (isPlay) handlePlayMusic(index)
          }, 600)
        })
        break
    }
  }

  return {
    handleMusicSearchAction,
  }
}
