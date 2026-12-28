<template>
  <div :class="$style.container">
    <ul>
      <li v-for="item in comments" :key="item.id" :class="$style.listItem">
        <div :class="$style.content">
          <div :class="$style.left">
            <img :class="$style.avatar" :src="item.avatar || commentDefImg" decoding="async" @error="handleUserImg">
          </div>
          <div :class="$style.right">
            <div :class="$style.info">
              <div class="select" :class="$style.name">{{ item.userName }}</div>
              <time v-if="item.timeStr" :class="$style.label">{{ timeFormat(item.timeStr) }}</time>
              <span v-if="item.location" :class="$style.label">{{ $t('comment__location', { location: item.location }) }}</span>
            </div>
            <p class="select" :class="$style.comment_text">{{ item.text }}</p>
            <div v-if="item.images?.length" :class="$style.comment_images">
              <img
                v-for="(url, index) in item.images"
                :key="index"
                :src="url"
                loading="lazy"
                decoding="async"
                @click.stop="handlePreviewImage(url)"
              >
            </div>
            <div v-if="item.likedCount != null" :class="$style.likes">
              <ThumbsUp :size="12" :stroke-width="2" :class="$style.likesIcon" aria-hidden="true"></ThumbsUp>
              <span>{{ item.likedCount }}</span>
            </div>
            <comment-floor
              v-if="item.reply && item.reply.length"
              :class="$style.reply_floor"
              :comments="item.reply"
              @preview-image="handlePreviewImage"
            ></comment-floor>
          </div>
        </div>
      </li>
    </ul>
  </div>
</template>

<script>
import { ThumbsUp } from '@lucide/vue'
import commentDefImg from '@renderer/assets/images/defaultUser.jpg'

export default {
  name: 'CommentFloor',
  components: {
    ThumbsUp,
  },
  props: {
    comments: {
      type: Array,
      default() {
        return []
      },
    },
  },
  emits: ['preview-image'],
  data() {
    return {
      commentDefImg,
    }
  },
  methods: {
    timeFormat(time) {
      return time
    },
    handleUserImg(event) {
      event.target.src = this.commentDefImg
    },
    handlePreviewImage(url) {
      if (url) this.$emit('preview-image', url)
    },
  },
}
</script>

<style lang="less" module>
@import '@renderer/assets/styles/layout.less';

.container {
  width: 100%;
}

.listItem {
  border-bottom: 1px solid rgba(255, 255, 255, 0.08);

  &:last-child {
    border-bottom: none;
  }
}

.content {
  padding: 14px 0;
  font-size: 13.5px;
  color: rgba(255, 255, 255, 0.9);
  display: flex;
  align-items: flex-start;
  gap: 12px;
}

.left {
  flex: none;
  padding-top: 2px;
}

.avatar {
  width: 34px;
  height: 34px;
  border-radius: 50%;
  object-fit: cover;
  display: block;
  background: rgba(255, 255, 255, 0.12);
}

.right {
  flex: 1 1 auto;
  min-width: 0;
}

.info {
  display: flex;
  flex-flow: row wrap;
  align-items: baseline;
  gap: 4px 10px;
  line-height: 1.35;
}

.name {
  flex: 0 1 auto;
  min-width: 0;
  .mixin-ellipsis-1();
  font-size: 13px;
  font-weight: 700;
  color: rgba(255, 255, 255, 0.96);
}

.label {
  flex: none;
  font-size: 12px;
  color: rgba(255, 255, 255, 0.48);
}

.comment_text {
  margin: 5px 0 0;
  font-size: 13.5px;
  line-height: 1.58;
  color: rgba(255, 255, 255, 0.86);
  word-break: break-word;
  overflow-wrap: break-word;
  white-space: pre-wrap;
}

.comment_images {
  display: flex;
  flex-flow: row wrap;
  gap: 8px;
  margin-top: 8px;

  img {
    max-width: 220px;
    border-radius: 8px;
    cursor: zoom-in;
    transition: opacity 150ms ease;

    &:hover {
      opacity: 0.9;
    }
  }
}

.likes {
  display: inline-flex;
  align-items: center;
  gap: 5px;
  margin-top: 7px;
  font-size: 12px;
  color: rgba(255, 255, 255, 0.5);
  font-variant-numeric: tabular-nums;
}

.likesIcon {
  flex: none;
  opacity: 0.82;
}

.reply_floor {
  margin-top: 10px;
  padding-left: 12px;
  border-left: 2px solid rgba(255, 255, 255, 0.22);

  .listItem {
    border-bottom: none;
  }

  .content {
    padding: 6px 0;
  }

  .avatar {
    width: 24px;
    height: 24px;
  }
}
</style>
