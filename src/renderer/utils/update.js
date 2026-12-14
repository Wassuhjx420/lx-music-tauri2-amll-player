import pkg from '../../../package.json'

// Upstream update check is disabled
export const getVersionInfo = async() => {
  return {
    version: pkg.version,
    desc: '',
    history: [],
  }
}

