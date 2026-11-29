<script setup lang="ts">
import { localizeSystemMessage, t } from '../../../shared/i18n'
import { computed } from 'vue'
import BaseButton from '../../../design-system/BaseButton.vue'
import BaseDialog from '../../../design-system/BaseDialog.vue'
import type { RelationType, RelationTypeUsage } from '../../../shared/domain/types'

const props = defineProps<{
  open: boolean
  relationType?: RelationType
  usage?: RelationTypeUsage
  loadingUsage?: boolean
  deleting?: boolean
  error?: string
  inUseError?: boolean
}>()

const emit = defineEmits<{
  close: []
  confirm: [relationType: RelationType]
  inspectReferences: [relationType: RelationType]
}>()

const blockedByRelationships = computed(() =>
  (props.usage?.relationships ?? 0) > 0 || Boolean(props.inUseError))
const hasPublicationPlanWarning = computed(() =>
  !blockedByRelationships.value && (props.usage?.publicationPlans ?? 0) > 0)
</script>

<template>
  <BaseDialog
    :open="open"
    :title="blockedByRelationships ? t('无法删除正在使用的关系类型') : t('删除关系类型')"
    :description="relationType ? t('确认删除关系类型“{0}”？', [relationType.name]) : undefined"
    :close-label="t('关闭')"
    @close="emit('close')"
  >
    <div v-if="relationType" class="delete-relation-type">
      <p v-if="loadingUsage" role="status">{{ t('正在读取关系类型…') }}</p>
      <template v-else>
        <div v-if="blockedByRelationships" class="delete-relation-type__alert" role="alert">
          <strong>{{ t('无法删除正在使用的关系类型') }}</strong>
          <p>
            {{
              t('该关系类型仍被 {0} 条人物关系引用，请先改派或删除这些关系后再删除词表。', [
                usage?.relationships ?? 1,
              ])
            }}
          </p>
        </div>

        <div
          v-else-if="hasPublicationPlanWarning"
          class="delete-relation-type__warning"
          role="status"
        >
          <p>
            {{
              t('该关系类型被 {0} 套编印方案引用；删除后对应方案需调整筛选条件。', [
                usage?.publicationPlans ?? 0,
              ])
            }}
          </p>
        </div>

        <p v-if="error" class="delete-relation-type__alert" role="alert">
          {{ localizeSystemMessage(error) }}
        </p>
      </template>

      <footer class="delete-relation-type__actions">
        <BaseButton variant="secondary" :disabled="deleting" @click="emit('close')">
          {{ t('取消') }}
        </BaseButton>
        <BaseButton
          v-if="blockedByRelationships"
          :name="t('查看引用')"
          variant="primary"
          @click="emit('inspectReferences', relationType)"
        >
          {{ t('查看引用') }}
        </BaseButton>
        <BaseButton
          v-else
          :name="t('确认删除')"
          variant="danger"
          :loading="deleting"
          :disabled="loadingUsage || !usage"
          @click="emit('confirm', relationType)"
        >
          {{ t('确认删除') }}
        </BaseButton>
      </footer>
    </div>
  </BaseDialog>
</template>

<style scoped>
.delete-relation-type {
  display: grid;
  gap: var(--space-4);
}

.delete-relation-type__alert,
.delete-relation-type__warning {
  display: grid;
  gap: var(--space-2);
  padding: var(--space-3);
  border-radius: var(--radius-sm);
  font-size: .875rem;
}

.delete-relation-type__alert {
  background: var(--color-danger-surface);
  color: var(--color-danger);
}

.delete-relation-type__warning {
  background: var(--color-warning-surface);
  color: var(--color-warning);
}

.delete-relation-type__alert p,
.delete-relation-type__warning p {
  margin: 0;
}

.delete-relation-type__actions {
  display: flex;
  flex-wrap: wrap;
  justify-content: flex-end;
  gap: var(--space-3);
}
</style>
