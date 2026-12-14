const path = require('path')
const webpack = require('webpack')
const { merge } = require('webpack-merge')

const baseConfig = require('./webpack.config.base')

const gitInfo = {
  commit_id: '',
  commit_date: '',
}

const rendererPort = Number.parseInt(process.env.LX_DEV_RENDERER_PORT || '9180')

module.exports = merge(baseConfig, {
  mode: 'development',
  devtool: 'cheap-module-source-map',
  cache: {
    type: 'filesystem',
    name: process.env.LX_DEV_RENDERER_CACHE_NAME || 'renderer-dev',
    buildDependencies: {
      config: [
        __filename,
        path.join(__dirname, './webpack.config.base.js'),
      ],
    },
  },
  devServer: {
    port: rendererPort,
    hot: true,
    historyApiFallback: true,
    static: [
      {
        directory: path.join(__dirname, '../../src/common/theme/images'),
        publicPath: '/theme_images',
      },
      {
        directory: path.join(__dirname, '../../src/static'),
        publicPath: '/static',
      },
    ],
    client: {
      logging: 'warn',
      overlay: {
        errors: true,
        warnings: false,
        runtimeErrors: error => !/^ResizeObserver loop/i.test(error && error.message ? error.message : ''),
      },
    },
  },
  plugins: [
    new webpack.DefinePlugin({
      'process.env': {
        NODE_ENV: '"development"',
      },
      __VUE_OPTIONS_API__: 'true',
      __VUE_PROD_DEVTOOLS__: 'false',
      __VUE_PROD_HYDRATION_MISMATCH_DETAILS__: 'false',
      COMMIT_ID: `"${gitInfo.commit_id}"`,
      COMMIT_DATE: `"${gitInfo.commit_date}"`,
      staticPath: `"/static"`,
    }),
  ],
  performance: {
    hints: false,
  },
})
