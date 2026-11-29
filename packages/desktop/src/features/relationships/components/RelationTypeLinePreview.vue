<script setup lang="ts">
import { computed, useId } from 'vue'
import {
  RELATION_COLOR_PALETTE,
  RELATION_LINE_STYLE_META,
} from '../../../shared/domain/relationTypes'
import type {
  RelationColorToken,
  RelationDirection,
  RelationLineStyle,
} from '../../../shared/domain/types'

const props = withDefaults(defineProps<{
  lineStyle: RelationLineStyle
  colorToken: RelationColorToken
  direction?: RelationDirection
  compact?: boolean
}>(), {
  direction: 'symmetric',
  compact: false,
})

const uid = useId()
const markerId = computed(() => `${uid}-arrow`)
const colorMeta = computed(() => RELATION_COLOR_PALETTE[props.colorToken] ?? RELATION_COLOR_PALETTE.neutral)
const lineMeta = computed(() => RELATION_LINE_STYLE_META[props.lineStyle] ?? RELATION_LINE_STYLE_META.solid)
const width = computed(() => (props.compact ? 56 : 84))
</script>

<template>
  <span
    class="relation-line-preview"
    :class="{ 'relation-line-preview--compact': compact }"
    :style="{
      '--relation-stroke': colorMeta.screenStroke,
      '--relation-surface': colorMeta.screenSurface,
    }"
    aria-hidden="true"
  >
    <svg :width="width" height="16" :viewBox="`0 0 ${width} 16`" fill="none">
      <defs>
        <marker
          :id="markerId"
          markerWidth="7"
          markerHeight="7"
          refX="6"
          refY="3.5"
          orient="auto"
        >
          <path d="M 0 0.7 L 6.2 3.5 L 0 6.3 z" :fill="colorMeta.screenStroke" />
        </marker>
      </defs>
      <line
        x1="4"
        y1="8"
        :x2="direction === 'directed' ? width - 6 : width - 4"
        y2="8"
        :stroke="colorMeta.screenStroke"
        stroke-width="2.2"
        stroke-linecap="round"
        :stroke-dasharray="lineMeta.svgDashArray || undefined"
        :marker-end="direction === 'directed' ? `url(#${markerId})` : undefined"
      />
    </svg>
  </span>
</template>

<style scoped>
.relation-line-preview {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  padding: .2rem .5rem;
  border: 1px solid color-mix(in srgb, var(--relation-stroke) 26%, var(--color-border));
  border-radius: 999px;
  background: var(--relation-surface);
}

.relation-line-preview--compact {
  padding: .15rem .35rem;
}

.relation-line-preview svg {
  display: block;
}
</style>
