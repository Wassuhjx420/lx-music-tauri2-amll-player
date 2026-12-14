const processStub = {
  env: {
    NODE_ENV: typeof process !== 'undefined' && process.env && process.env.NODE_ENV ? process.env.NODE_ENV : 'production',
  },
  platform: 'win32',
  versions: {
    app: '1.2.2',
  },
  nextTick(fn, ...args) {
    Promise.resolve().then(() => fn(...args))
  },
}

module.exports = processStub
