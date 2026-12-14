// 项目仅使用 AMLL 的 MeshGradientRenderer（原生 WebGL），从不实例化 PixiRenderer。
// 用轻量空壳替换 7 个 @pixi/* 包，避免 Webpack 将数百 KB 无用 PixiJS 代码及初始化副作用打进首屏包。
const noopClass = class {}
module.exports = {
  Application: noopClass,
  Texture: noopClass,
  Container: noopClass,
  BlurFilter: noopClass,
  BulgePinchFilter: noopClass,
  ColorMatrixFilter: noopClass,
  Sprite: noopClass,
}
