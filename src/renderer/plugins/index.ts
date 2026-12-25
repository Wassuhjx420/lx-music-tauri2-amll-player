// import './axios'
import { type App } from 'vue'
import dialog from './Dialog'
import './Tips'
import svgIcon from './SvgIcon'
import { scrollEdgeFadeDirective } from '@renderer/utils/compositions/useScrollEdgeFade'

export default (app: App) => {
  app.use(dialog)

  svgIcon(app)

  app.directive('scroll-edge-fade', scrollEdgeFadeDirective)
}
