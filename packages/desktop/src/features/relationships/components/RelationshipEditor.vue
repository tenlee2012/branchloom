<script setup lang="ts">
import { localizeSystemMessage, t } from '../../../shared/i18n'
import { IconArrowsExchange } from '@tabler/icons-vue'
import { computed, ref, toRef, watch } from 'vue'
import { RouterLink } from 'vue-router'
import { useSessionStore } from '../../../app/stores/session'
import BaseButton from '../../../design-system/BaseButton.vue'
import BaseDialog from '../../../design-system/BaseDialog.vue'
import BaseField from '../../../design-system/BaseField.vue'
import BaseSelectControl from '../../../design-system/BaseSelectControl.vue'
import { getPrimaryName } from '../../../shared/domain/personNames'
import {
  RELATIONSHIP_CERTAINTIES,
  RELATIONSHIP_TRADITION_MAX_LENGTH,
  relationshipCertaintyLabels,
} from '../../../shared/domain/relationTypes'
import type { Person, Relationship } from '../../../shared/domain/types'
import { useBranchloomRepository } from '../../../shared/repository/injection'
import {
  CUSTOM_TYPE_PREFIX,
  parentRelationshipOptions,
  partnerRelationshipOptions,
  useRelationshipEditor,
} from '../composables/useRelationshipEditor'
import RelationTypeLinePreview from './RelationTypeLinePreview.vue'

const props = defineProps<{
  open: boolean
  projectId: string
  person: Person
  relationship?: Relationship
  initialCategory?: Relationship['category']
}>()
const emit = defineEmits<{
  close: []
  saved: [relationship: Relationship]
  deleted: [relationshipId: string]
}>()
const repository = useBranchloomRepository()
const session = useSessionStore()
const editor = useRelationshipEditor(
  repository,
  session,
  toRef(props, 'projectId'),
  toRef(props, 'person'),
  toRef(props, 'relationship'),
  toRef(props, 'initialCategory'),
)
const confirmClose = ref(false)
const confirmDelete = ref(false)
const deleting = ref(false)
const deleteFailure = ref('')

const builtinTypeOptions = computed(() => {
  if (editor.category.value === 'parent') return parentRelationshipOptions
  if (editor.category.value === 'partner') return partnerRelationshipOptions
  return []
})

watch(
  () => [props.open, props.person.id, props.projectId, props.relationship?.id, props.initialCategory] as const,
  ([open]) => {
    if (open) {
      editor.reset()
      void editor.load()
    } else {
      confirmClose.value = false
    }
  },
  { immediate: true },
)

function onCategoryChange(event: Event) {
  const next = (event.target as HTMLSelectElement).value as Relationship['category']
  editor.selectCategory(next)
}

function requestClose() {
  if (editor.saving.value) return
  if (editor.dirty.value) confirmClose.value = true
  else emit('close')
}

function discardAndClose() {
  confirmClose.value = false
  editor.reset()
  emit('close')
}

async function submit() {
  const saved = await editor.save()
  if (!saved) return
  emit('saved', saved)
  emit('close')
}

async function removeRelationship() {
  const relationship = props.relationship
  if (!relationship || deleting.value) return
  deleting.value = true
  deleteFailure.value = ''
  session.saveStatus = 'saving'
  session.saveError = undefined
  try {
    await repository.deleteRelationship(relationship.id)
    await session.refreshHistory(repository)
    session.saveStatus = 'saved'
    confirmDelete.value = false
    emit('deleted', relationship.id)
    emit('close')
  } catch (error) {
    const details = error instanceof Error ? localizeSystemMessage(error.message) : t('本地关系暂时无法删除')
    deleteFailure.value = details
    session.saveStatus = 'failed'
    session.saveError = details
    confirmDelete.value = false
  } finally {
    deleting.value = false
  }
}
</script>

<template>
  <BaseDialog
    :open="open"
    :title="relationship ? t('编辑人物关系') : t('添加人物关系')"
    :description="t('结构性错误会被阻止；重复关系只会提醒，仍可保存。')"
    :close-label="t('关闭关系编辑器')"
    @close="requestClose"
  >
    <form class="relationship-editor" novalidate @submit.prevent="submit">
      <p v-if="editor.loading.value" role="status">{{ t('正在读取项目人物…') }}</p>
      <p v-if="editor.loadFailure.value" class="relationship-editor__error" role="alert">
        {{ t('读取失败：{0}', [editor.loadFailure.value]) }}
      </p>

      <BaseField id="relationship-person" :label="t('关联人物')" required>
        <BaseSelectControl>
          <select
            id="relationship-person"
            v-model="editor.relativePersonId.value"
            name="relativePersonId"
            required
          >
            <option value="">{{ t('请选择人物') }}</option>
            <option
              v-if="editor.relativePersonId.value && !editor.people.value.some(({ id }) => id === editor.relativePersonId.value)"
              :value="editor.relativePersonId.value"
            >
              {{ t('正在读取已选人物…') }}
            </option>
            <option v-for="candidate in editor.people.value" :key="candidate.id" :value="candidate.id">
              {{ getPrimaryName(candidate) }}
            </option>
          </select>
        </BaseSelectControl>
      </BaseField>

      <div class="relationship-editor__grid">
        <BaseField id="relationship-category" :label="t('关系大类')">
          <BaseSelectControl>
            <select
              id="relationship-category"
              :value="editor.category.value"
              name="category"
              @change="onCategoryChange"
            >
              <option value="parent">{{ t('亲子与照护') }}</option>
              <option value="partner">{{ t('伴侣') }}</option>
              <option value="association">{{ t('关联关系') }}</option>
            </select>
          </BaseSelectControl>
        </BaseField>

        <BaseField id="relationship-type" :label="t('关系性质')">
          <BaseSelectControl>
            <select
              id="relationship-type"
              v-model="editor.selectedTypeValue.value"
              name="relationshipType"
            >
              <template v-if="editor.category.value === 'association'">
                <option v-if="editor.customTypesForCategory.value.length === 0" value="">
                  {{ t('暂无可用自定义关系类型') }}
                </option>
                <option
                  v-for="item in editor.customTypesForCategory.value"
                  :key="item.id"
                  :value="`${CUSTOM_TYPE_PREFIX}${item.id}`"
                >
                  {{ item.name }}
                </option>
              </template>
              <template v-else>
                <optgroup :label="t('内置类型')">
                  <option
                    v-for="option in builtinTypeOptions"
                    :key="option.value"
                    :value="option.value"
                  >
                    {{ option.label }}
                  </option>
                </optgroup>
                <optgroup
                  v-if="editor.customTypesForCategory.value.length"
                  :label="t('自定义类型')"
                >
                  <option
                    v-for="item in editor.customTypesForCategory.value"
                    :key="item.id"
                    :value="`${CUSTOM_TYPE_PREFIX}${item.id}`"
                  >
                    {{ item.name }}
                  </option>
                </optgroup>
              </template>
            </select>
          </BaseSelectControl>
        </BaseField>
      </div>

      <p
        v-if="editor.category.value === 'association' && editor.customTypesForCategory.value.length === 0"
        class="relationship-editor__hint"
        role="status"
      >
        <span>{{ t('暂无可用自定义关系类型') }}</span>
        <RouterLink
          :to="{ name: 'project-relation-types', params: { projectId } }"
          @click="emit('close')"
        >
          {{ t('前往管理关系类型') }}
        </RouterLink>
      </p>

      <BaseField v-if="editor.category.value === 'parent'" id="relationship-direction" :label="t('关系方向')">
        <BaseSelectControl>
          <select id="relationship-direction" v-model="editor.direction.value" name="direction">
            <option value="relative-is-parent">{{ t('对方是当前人物的父母或监护人') }}</option>
            <option value="current-is-parent">{{ t('当前人物是对方的父母或监护人') }}</option>
          </select>
        </BaseSelectControl>
      </BaseField>

      <div
        v-if="editor.previewSentence.value"
        class="relationship-editor__preview"
        role="status"
        :aria-label="t('关系方向预览')"
        data-relationship-preview
      >
        <div class="relationship-editor__preview-copy">
          <RelationTypeLinePreview
            v-if="editor.selectedRelationType.value"
            :line-style="editor.selectedRelationType.value.lineStyle"
            :color-token="editor.selectedRelationType.value.colorToken"
            :direction="editor.selectedRelationType.value.direction"
            compact
          />
          <span>{{ editor.previewSentence.value }}</span>
        </div>
        <BaseButton
          v-if="editor.isDirected.value"
          :name="t('反转方向')"
          variant="secondary"
          size="sm"
          @click="editor.flipDirection()"
        >
          <IconArrowsExchange :size="16" aria-hidden="true" />{{ t('反转方向') }}
        </BaseButton>
      </div>

      <div class="relationship-editor__grid">
        <BaseField id="relationship-certainty" :label="t('确定性／异说')">
          <BaseSelectControl>
            <select
              id="relationship-certainty"
              v-model="editor.certainty.value"
              name="certainty"
            >
              <option value="">{{ relationshipCertaintyLabels.confirmed }}</option>
              <option v-for="item in RELATIONSHIP_CERTAINTIES" :key="item" :value="item">
                {{ relationshipCertaintyLabels[item] }}
              </option>
            </select>
          </BaseSelectControl>
        </BaseField>
        <BaseField id="relationship-tradition" :label="t('传承／版本说明')">
          <input
            id="relationship-tradition"
            v-model="editor.tradition.value"
            name="tradition"
            type="text"
            :maxlength="RELATIONSHIP_TRADITION_MAX_LENGTH"
            :placeholder="t('例如：欧里庇得斯《酒神的伴侣》、俄耳甫斯教传统')"
          />
        </BaseField>
      </div>

      <div class="relationship-editor__grid">
        <BaseField id="relationship-start" :label="t('开始日期')">
          <input id="relationship-start" v-model="editor.start.value" name="startDate" />
        </BaseField>
        <BaseField id="relationship-end" :label="t('结束日期')">
          <input id="relationship-end" v-model="editor.end.value" name="endDate" />
        </BaseField>
      </div>

      <BaseField id="relationship-place" :label="t('地点')">
        <BaseSelectControl>
          <select id="relationship-place" v-model="editor.placeId.value" name="placeId">
            <option value="">{{ t('未指定') }}</option>
            <option v-for="place in editor.places.value" :key="place.id" :value="place.id">
              {{ place.name }}
            </option>
          </select>
        </BaseSelectControl>
      </BaseField>

      <BaseField id="relationship-notes" :label="t('备注')">
        <textarea id="relationship-notes" v-model="editor.notes.value" name="notes" rows="3" />
      </BaseField>

      <p
        v-if="editor.feedback.value"
        class="relationship-editor__feedback"
        :class="`relationship-editor__feedback--${editor.feedback.value.severity}`"
        :role="editor.feedback.value.severity === 'error' ? 'alert' : 'status'"
        data-relationship-feedback
      >
        {{ editor.feedback.value.message }}
        <span v-if="editor.feedback.value.severity === 'warning'">{{ t('这是提醒，不会阻止保存。') }}</span>
      </p>
      <div v-if="editor.saveFailure.value" class="relationship-editor__error" role="alert">
        <strong>{{ t('保存失败，关系尚未写入。') }}</strong>
        <p>{{ editor.saveFailure.value }}</p>
      </div>
      <p v-if="deleteFailure" class="relationship-editor__error" role="alert">{{ deleteFailure }}</p>

      <footer class="relationship-editor__actions">
        <BaseButton
          v-if="relationship"
          :name="t('删除关系')"
          variant="danger"
          :disabled="editor.saving.value || deleting"
          @click="confirmDelete = true"
        >{{ t('删除关系') }}</BaseButton>
        <span class="relationship-editor__spacer" />
        <BaseButton :name="t('取消')" variant="secondary" :disabled="editor.saving.value" @click="requestClose">{{ t('取消') }}</BaseButton>
        <BaseButton
          :name="t('保存关系')"
          type="submit"
          :loading="editor.saving.value"
          :disabled="!editor.candidate.value || editor.blocking.value || Boolean(editor.loadFailure.value)"
        >{{ t('保存关系') }}</BaseButton>
      </footer>
    </form>
  </BaseDialog>

  <BaseDialog
    :open="confirmDelete"
    :title="t('删除人物关系？')"
    :description="t('删除后，依赖这段关系的引用关联也会一并清理。')"
    :close-label="t('保留关系')"
    @close="confirmDelete = false"
  >
    <div class="relationship-editor__actions">
      <BaseButton variant="secondary" @click="confirmDelete = false">{{ t('保留关系') }}</BaseButton>
      <BaseButton :name="t('确认删除关系')" variant="danger" :loading="deleting" @click="removeRelationship">{{ t('确认删除') }}</BaseButton>
    </div>
  </BaseDialog>

  <BaseDialog
    :open="confirmClose"
    :title="t('放弃未保存的关系？')"
    :description="t('关闭后，这次填写的关系资料不会保留。')"
    :close-label="t('继续编辑关系')"
    @close="confirmClose = false"
  >
    <div class="relationship-editor__actions">
      <BaseButton variant="secondary" @click="confirmClose = false">{{ t('继续编辑') }}</BaseButton>
      <BaseButton variant="danger" @click="discardAndClose">{{ t('放弃修改') }}</BaseButton>
    </div>
  </BaseDialog>
</template>

<style scoped>
.relationship-editor { display: grid; gap: var(--space-4); }
.relationship-editor__grid { display: grid; grid-template-columns: 1fr 1fr; gap: var(--space-4); }
.relationship-editor input, .relationship-editor textarea { box-sizing: border-box; width: 100%; min-height: 2.5rem; padding: var(--space-2) var(--space-3); border: 1px solid var(--color-border); border-radius: var(--radius-sm); background: var(--color-surface); color: var(--color-text); }
.relationship-editor__hint { display: flex; flex-wrap: wrap; align-items: center; justify-content: space-between; gap: var(--space-2); margin: 0; padding: var(--space-3); border-radius: var(--radius-sm); background: var(--color-muted-surface); color: var(--color-muted); font-size: .875rem; }
.relationship-editor__hint a { color: var(--color-primary); font-weight: 650; text-decoration: none; }
.relationship-editor__preview { display: flex; flex-wrap: wrap; align-items: center; justify-content: space-between; gap: var(--space-3); padding: var(--space-3); border: 1px solid var(--color-border); border-radius: var(--radius-sm); background: var(--color-muted-surface); }
.relationship-editor__preview-copy { display: flex; flex-wrap: wrap; align-items: center; gap: var(--space-2); font-weight: 600; }
.relationship-editor__feedback, .relationship-editor__error { margin: 0; padding: var(--space-3); border-radius: var(--radius-sm); }
.relationship-editor__feedback--warning { background: var(--color-warning-surface); color: var(--color-warning); }
.relationship-editor__feedback--error, .relationship-editor__error { background: var(--color-danger-surface); color: var(--color-danger); }
.relationship-editor__error p { margin-bottom: 0; }
.relationship-editor__actions { display: flex; justify-content: flex-end; gap: var(--space-3); }
.relationship-editor__spacer { flex: 1; }
@media (max-width: 28rem) { .relationship-editor__grid { grid-template-columns: 1fr; } }
</style>
