<script setup lang="ts">
import { localizeSystemMessage, t } from '../../../shared/i18n'
import BaseButton from '../../../design-system/BaseButton.vue'
import BaseDialog from '../../../design-system/BaseDialog.vue'
import {
  RELATION_TYPE_PRESETS,
  relationTopologyLabels,
} from '../../../shared/domain/relationTypes'
import type { RelationTypePresetKey } from '../../../shared/domain/types'
import RelationTypeLinePreview from './RelationTypeLinePreview.vue'

defineProps<{
  open: boolean
  importing?: boolean
  error?: string
}>()

const emit = defineEmits<{
  close: []
  import: [presetKey: RelationTypePresetKey]
}>()
</script>

<template>
  <BaseDialog
    :open="open"
    :title="t('导入预设词表')"
    :description="t('导入预设词表或新建自定义关系类型，用于表达师徒、信徒、宿敌、兼祧等扩展关系。')"
    :close-label="t('关闭')"
    @close="emit('close')"
  >
    <div class="preset-dialog">
      <p v-if="error" class="preset-dialog__error" role="alert">
        {{ localizeSystemMessage(error) }}
      </p>
      <ul class="preset-dialog__list" :aria-label="t('预设词表包')">
        <li
          v-for="preset in RELATION_TYPE_PRESETS"
          :key="preset.key"
          class="preset-dialog__card"
          :data-preset-key="preset.key"
        >
          <div class="preset-dialog__head">
            <div>
              <h3>{{ preset.name }}</h3>
              <p>{{ preset.description }}</p>
            </div>
            <BaseButton
              size="sm"
              :name="preset.name"
              :aria-label="`${t('导入预设')}：${preset.name}`"
              :loading="importing"
              @click="emit('import', preset.key)"
            >
              {{ t('导入预设') }}
            </BaseButton>
          </div>
          <ul class="preset-dialog__entries">
            <li v-for="entry in preset.entries" :key="`${preset.key}-${entry.topology}-${entry.name}`">
              <RelationTypeLinePreview
                :line-style="entry.lineStyle"
                :color-token="entry.colorToken"
                :direction="entry.direction"
                compact
              />
              <strong>{{ entry.name }}</strong>
              <small>{{ relationTopologyLabels[entry.topology] }}</small>
            </li>
          </ul>
        </li>
      </ul>
      <footer class="preset-dialog__footer">
        <BaseButton variant="secondary" :disabled="importing" @click="emit('close')">
          {{ t('关闭') }}
        </BaseButton>
      </footer>
    </div>
  </BaseDialog>
</template>

<style scoped>
.preset-dialog {
  display: grid;
  gap: var(--space-4);
}

.preset-dialog__error {
  margin: 0;
  padding: var(--space-3);
  border-radius: var(--radius-sm);
  background: var(--color-danger-surface);
  color: var(--color-danger);
  font-size: .875rem;
}

.preset-dialog__list {
  display: grid;
  gap: var(--space-3);
  margin: 0;
  padding: 0;
  list-style: none;
}

.preset-dialog__card {
  display: grid;
  gap: var(--space-3);
  padding: var(--space-4);
  border: 1px solid var(--color-border);
  border-radius: var(--radius-md);
  background: var(--color-muted-surface);
}

.preset-dialog__head {
  display: flex;
  align-items: flex-start;
  justify-content: space-between;
  gap: var(--space-3);
}

.preset-dialog__head h3,
.preset-dialog__head p {
  margin: 0;
}

.preset-dialog__head h3 {
  font-family: var(--font-heading);
  font-size: 1.05rem;
}

.preset-dialog__head p {
  margin-top: var(--space-1);
  color: var(--color-muted);
  font-size: .85rem;
  line-height: 1.5;
}

.preset-dialog__entries {
  display: flex;
  flex-wrap: wrap;
  gap: var(--space-2);
  margin: 0;
  padding: 0;
  list-style: none;
}

.preset-dialog__entries li {
  display: inline-flex;
  align-items: center;
  gap: .35rem;
  padding: .2rem .55rem;
  border: 1px solid var(--color-border);
  border-radius: var(--radius-sm);
  background: var(--color-surface);
  font-size: .8rem;
}

.preset-dialog__entries small {
  color: var(--color-muted);
}

.preset-dialog__footer {
  display: flex;
  justify-content: flex-end;
}

@media (max-width: 34rem) {
  .preset-dialog__head {
    flex-direction: column;
  }
}
</style>
