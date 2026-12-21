<template>
  <component
    :is="lucideIcon"
    v-if="lucideIcon"
    class="svg-icon svg-icon--lucide"
    :stroke-width="1.85"
    aria-hidden="true"
  />
  <svg v-else class="svg-icon" aria-hidden="true">
    <use :xlink:href="id" />
  </svg>
</template>

<script>
import {
  ChevronRight,
  Headphones,
  HelpCircle,
  Info,
  Layers,
  Minimize2,
  Music,
  Play,
  Plus,
  Share2,
  SlidersHorizontal,
  Smartphone,
  Square,
  Volume1,
  Volume2,
  VolumeX,
} from '@lucide/vue'

const LUCIDE_ICON_MAP = {
  'angle-right-solid': ChevronRight,
  'checkbox-blank': Square,
  'fullscreen-exit': Minimize2,
  headphones: Headphones,
  'help-circle-outline': HelpCircle,
  'information-slab-circle-outline': Info,
  music: Music,
  phone: Smartphone,
  'play-outline': Play,
  plex: Layers,
  plus: Plus,
  share: Share2,
  'tune-variant': SlidersHorizontal,
  'volume-high-outline': Volume2,
  'volume-low-outline': Volume1,
  'volume-medium-outline': Volume1,
  'volume-mute-outline': VolumeX,
  'volume-off-outline': VolumeX,
}

export default {
  name: 'SvgIcon',
  props: {
    name: {
      type: String,
      required: true,
    },
  },
  computed: {
    id() {
      return `#icon-${this.name}`
    },
    lucideIcon() {
      return LUCIDE_ICON_MAP[this.name] || null
    },
  },
}
</script>

<style>
.svg-icon {
  width: 1.2em;
  height: 1.2em;
  vertical-align: -0.25em;
  fill: currentColor;
  overflow: hidden;
}

.svg-icon--lucide {
  fill: none;
  flex-shrink: 0;
}
</style>
