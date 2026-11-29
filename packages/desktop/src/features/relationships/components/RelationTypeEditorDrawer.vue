<script setup lang="ts">
import { localizeSystemMessage, t } from '../../../shared/i18n'
import { computed, ref, watch } from 'vue'
import BaseButton from '../../../design-system/BaseButton.vue'
import BaseDrawer from '../../../design-system/BaseDrawer.vue'
import BaseField from '../../../design-system/BaseField.vue'
import BaseSelectControl from '../../../design-system/BaseSelectControl.vue'
import {
  RELATION_COLOR_PALETTE,
  RELATION_COLOR_TOKENS,
  RELATION_DIRECTIONS,
  RELATION_LINE_STYLE_META,
  RELATION_LINE_STYLES,
  RELATION_TOPOLOGIES,
  RELATION_TYPE_DESCRIPTION_MAX_LENGTH,
  RELATION_TYPE_NAME_MAX_LENGTH,
  RELATION_TYPE_ROLE_MAX_LENGTH,
  RELATION_TYPE_SORT_ORDER_MAX,
  RELATION_TYPE_SORT_ORDER_MIN,
  defaultDirectionForTopology,
  formatRelationTypeSentence,
  isDirectionAllowedForTopology,
  relationDirectionLabels,
  relationTopologyLabels,
  validateRelationType,
} from '../../../shared/domain/relationTypes'
import type {
  RelationColorToken,
  RelationDirection,
  RelationLineStyle,
  RelationTopology,
  RelationType,
} from '../../../shared/domain/types'
import { createRelationshipId } from '../composables/useRelationshipEditor'
import RelationTypeLinePreview from './RelationTypeLinePreview.vue'

const props = defineProps<{
  open: boolean
  projectId: string
  existing: readonly RelationType[]
  relationType?: RelationType
  referencedCount?: number
  saving?: boolean
  saveError?: string
}>()

const emit = defineEmits<{
  close: []
  submit: [relationType: RelationType, expectedRevision?: number]
}>()

const topology = ref<RelationTopology>('association')
const name = ref('')
const direction = ref<RelationDirection>('directed')
const fromRole = ref('')
const toRole = ref('')
const lineStyle = ref<RelationLineStyle>('dash_dot')
const colorToken = ref<RelationColorToken>('amber')
const sortOrder = ref(10)
const description = ref('')
const validationError = ref('')

const isEditing = computed(() => Boolean(props.relationType))
const isLocked = computed(() => isEditing.value && (props.referencedCount ?? 0) > 0)
const allowedDirections = computed<RelationDirection[]>(() =>
  RELATION_DIRECTIONS.filter((item) => isDirectionAllowedForTopology(topology.value, item)))

watch(
  () => [props.open, props.relationType?.id] as const,
  ([open]) => {
    if (!open) return
    const source = props.relationType
    if (source) {
      topology.value = source.topology
      name.value = source.name
      direction.value = source.direction
      fromRole.value = source.fromRole
      toRole.value = source.toRole
      lineStyle.value = source.lineStyle
      colorToken.value = source.colorToken
      sortOrder.value = source.sortOrder
      description.value = source.description
    } else {
      topology.value = 'association'
      name.value = ''
      direction.value = 'directed'
      fromRole.value = ''
      toRole.value = ''
      lineStyle.value = 'dash_dot'
      colorToken.value = 'amber'
      const maxOrder = props.existing
        .filter((item) => item.topology === 'association')
        .reduce((max, item) => Math.max(max, item.sortOrder), 0)
      sortOrder.value = Math.min(RELATION_TYPE_SORT_ORDER_MAX, maxOrder + 10)
      description.value = ''
    }
    validationError.value = ''
  },
  { immediate: true },
)

watch(topology, (nextTopology) => {
  if (!isDirectionAllowedForTopology(nextTopology, direction.value)) {
    direction.value = defaultDirectionForTopology(nextTopology)
  }
})

const draftCandidate = computed<RelationType>(() => {
  const now = new Date().toISOString()
  const source = props.relationType
  return {
    id: source?.id ?? createRelationshipId('relationship').replace(/^relationship-/, 'relation-type-'),
    projectId: source?.projectId ?? props.projectId,
    ...(source?.revision !== undefined ? { revision: source.revision } : {}),
    topology: topology.value,
    name: name.value.trim(),
    direction: direction.value,
    fromRole: fromRole.value.trim(),
    toRole: toRole.value.trim(),
    lineStyle: lineStyle.value,
    colorToken: colorToken.value,
    description: description.value.trim(),
    sortOrder: Number.isFinite(Number(sortOrder.value)) ? Math.trunc(Number(sortOrder.value)) : 0,
    createdAt: source?.createdAt ?? now,
    updatedAt: now,
  }
})

const previewSentence = computed(() => {
  const candidate = draftCandidate.value
  const displayCandidate: RelationType = {
    ...candidate,
    name: candidate.name || t('关系类型'),
    fromRole: candidate.fromRole || t('起点角色'),
    toRole: candidate.toRole || t('终点角色'),
  }
  return formatRelationTypeSentence(displayCandidate, 'A', 'B')
})

function handleSubmit() {
  if (props.saving) return
  const error = validateRelationType(draftCandidate.value, props.existing, {
    existingRecord: props.relationType,
    isReferenced: isLocked.value,
  })
  validationError.value = error ?? ''
  if (error) return
  emit('submit', draftCandidate.value, props.relationType?.revision)
}
</script>

<template>
  <BaseDrawer
    :open="open"
    :title="isEditing ? t('编辑关系类型') : t('新建关系类型')"
    :description="t('管理自定义关系词表与视觉样式')"
    :close-label="t('关闭')"
    @close="emit('close')"
  >
    <form class="relation-type-form" novalidate @submit.prevent="handleSubmit">
      <p v-if="isLocked" class="relation-type-form__lock" role="status">
        {{ t('已被人物关系引用，拓扑分类与方向性已锁定。') }}
      </p>

      <BaseField id="relation-type-topology" :label="t('拓扑分类')" required>
        <BaseSelectControl>
          <select
            id="relation-type-topology"
            v-model="topology"
            name="topology"
            :disabled="isLocked || saving"
          >
            <option v-for="item in RELATION_TOPOLOGIES" :key="item" :value="item">
              {{ relationTopologyLabels[item] }}
            </option>
          </select>
        </BaseSelectControl>
      </BaseField>

      <BaseField id="relation-type-name" :label="t('名称')" required>
        <input
          id="relation-type-name"
          v-model="name"
          name="name"
          type="text"
          :maxlength="RELATION_TYPE_NAME_MAX_LENGTH"
          autocomplete="off"
          required
          :disabled="saving"
        />
      </BaseField>

      <BaseField id="relation-type-direction" :label="t('方向性')" required>
        <BaseSelectControl>
          <select
            id="relation-type-direction"
            v-model="direction"
            name="direction"
            :disabled="isLocked || allowedDirections.length <= 1 || saving"
          >
            <option v-for="item in allowedDirections" :key="item" :value="item">
              {{ relationDirectionLabels[item] }}
            </option>
          </select>
        </BaseSelectControl>
      </BaseField>

      <div class="relation-type-form__grid">
        <BaseField
          id="relation-type-from-role"
          :label="t('起点角色')"
          :required="direction === 'directed'"
        >
          <input
            id="relation-type-from-role"
            v-model="fromRole"
            name="fromRole"
            type="text"
            :maxlength="RELATION_TYPE_ROLE_MAX_LENGTH"
            autocomplete="off"
            :required="direction === 'directed'"
            :disabled="saving"
          />
        </BaseField>

        <BaseField
          id="relation-type-to-role"
          :label="t('终点角色')"
          :required="direction === 'directed'"
        >
          <input
            id="relation-type-to-role"
            v-model="toRole"
            name="toRole"
            type="text"
            :maxlength="RELATION_TYPE_ROLE_MAX_LENGTH"
            autocomplete="off"
            :required="direction === 'directed'"
            :disabled="saving"
          />
        </BaseField>
      </div>

      <div class="relation-type-form__grid">
        <BaseField id="relation-type-line-style" :label="t('线型')" required>
          <BaseSelectControl>
            <select
              id="relation-type-line-style"
              v-model="lineStyle"
              name="lineStyle"
              :disabled="saving"
            >
              <option v-for="item in RELATION_LINE_STYLES" :key="item" :value="item">
                {{ RELATION_LINE_STYLE_META[item].label }}
              </option>
            </select>
          </BaseSelectControl>
        </BaseField>

        <BaseField id="relation-type-color-token" :label="t('语义色板')" required>
          <BaseSelectControl>
            <select
              id="relation-type-color-token"
              v-model="colorToken"
              name="colorToken"
              :disabled="saving"
            >
              <option v-for="item in RELATION_COLOR_TOKENS" :key="item" :value="item">
                {{ RELATION_COLOR_PALETTE[item].label }}
              </option>
            </select>
          </BaseSelectControl>
        </BaseField>
      </div>

      <div class="relation-type-form__preview" role="status" :aria-label="t('关系方向预览')">
        <RelationTypeLinePreview
          :line-style="lineStyle"
          :color-token="colorToken"
          :direction="direction"
        />
        <span class="relation-type-form__preview-meta">
          <strong>{{ previewSentence }}</strong>
          <small>
            {{ RELATION_LINE_STYLE_META[lineStyle].label }} · {{ RELATION_COLOR_PALETTE[colorToken].label }}
          </small>
        </span>
      </div>

      <BaseField id="relation-type-sort-order" :label="t('排序权重')">
        <input
          id="relation-type-sort-order"
          v-model.number="sortOrder"
          name="sortOrder"
          type="number"
          :min="RELATION_TYPE_SORT_ORDER_MIN"
          :max="RELATION_TYPE_SORT_ORDER_MAX"
          step="1"
          :disabled="saving"
        />
      </BaseField>

      <BaseField id="relation-type-description" :label="t('备注')">
        <textarea
          id="relation-type-description"
          v-model="description"
          name="description"
          rows="3"
          :maxlength="RELATION_TYPE_DESCRIPTION_MAX_LENGTH"
          :disabled="saving"
        />
      </BaseField>

      <p v-if="validationError" class="relation-type-form__error" role="alert">
        {{ validationError }}
      </p>
      <p v-else-if="saveError" class="relation-type-form__error" role="alert">
        {{ localizeSystemMessage(saveError) }}
      </p>

      <footer class="relation-type-form__actions">
        <BaseButton variant="secondary" :disabled="saving" @click="emit('close')">
          {{ t('取消') }}
        </BaseButton>
        <BaseButton type="submit" :name="t('保存关系类型')" :loading="saving">
          {{ t('保存关系类型') }}
        </BaseButton>
      </footer>
    </form>
  </BaseDrawer>
</template>

<style scoped>
.relation-type-form {
  display: grid;
  gap: var(--space-4);
}

.relation-type-form__grid {
  display: grid;
  grid-template-columns: repeat(2, minmax(0, 1fr));
  gap: var(--space-4);
}

.relation-type-form input,
.relation-type-form textarea {
  box-sizing: border-box;
  width: 100%;
  min-height: 2.5rem;
  padding: var(--space-2) var(--space-3);
  border: 1px solid var(--color-border);
  border-radius: var(--radius-sm);
  background: var(--color-surface);
  color: var(--color-text);
  font: inherit;
}

.relation-type-form__lock {
  margin: 0;
  padding: var(--space-3);
  border-radius: var(--radius-sm);
  background: var(--color-warning-surface);
  color: var(--color-warning);
  font-size: .875rem;
}

.relation-type-form__preview {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: var(--space-3);
  padding: var(--space-3);
  border: 1px solid var(--color-border);
  border-radius: var(--radius-sm);
  background: var(--color-muted-surface);
}

.relation-type-form__preview-meta {
  display: grid;
  gap: .15rem;
  min-width: 0;
}

.relation-type-form__preview-meta small {
  color: var(--color-muted);
  font-size: .78rem;
}

.relation-type-form__error {
  margin: 0;
  padding: var(--space-3);
  border-radius: var(--radius-sm);
  background: var(--color-danger-surface);
  color: var(--color-danger);
  font-size: .875rem;
}

.relation-type-form__actions {
  display: flex;
  justify-content: flex-end;
  gap: var(--space-3);
  padding-top: var(--space-2);
}

@media (max-width: 28rem) {
  .relation-type-form__grid {
    grid-template-columns: 1fr;
  }
}
</style>
