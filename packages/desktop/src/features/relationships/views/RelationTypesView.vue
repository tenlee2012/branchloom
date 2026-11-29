<script setup lang="ts">
import { localizeSystemMessage, t } from '../../../shared/i18n'
import {
  IconArrowDown,
  IconArrowUp,
  IconDownload,
  IconEye,
  IconPencil,
  IconPlus,
  IconTrash,
} from '@tabler/icons-vue'
import { computed, onBeforeUnmount, onMounted, ref, watch } from 'vue'
import { useRoute } from 'vue-router'
import ProjectManagementTabs from '../../../app/components/ProjectManagementTabs.vue'
import { useNotificationsStore } from '../../../app/stores/notifications'
import { useRelationTypesStore } from '../../../app/stores/relationTypes'
import { useSessionStore } from '../../../app/stores/session'
import BaseButton from '../../../design-system/BaseButton.vue'
import EmptyState from '../../../design-system/EmptyState.vue'
import StatusBadge from '../../../design-system/StatusBadge.vue'
import {
  RELATION_COLOR_PALETTE,
  RELATION_LINE_STYLE_META,
  RELATION_TOPOLOGIES,
  getRelationEndpointRole,
  relationDirectionLabels,
  relationTopologyLabels,
} from '../../../shared/domain/relationTypes'
import type {
  Person,
  RelationTopology,
  RelationType,
  RelationTypePresetKey,
  RelationTypeUsage,
  Relationship,
  UUID,
} from '../../../shared/domain/types'
import { useBranchloomRepository } from '../../../shared/repository/injection'
import { isRelationTypeInUseError } from '../../../shared/repository/storage'
import {
  NATIVE_STATE_REFRESHED_EVENT,
  PROJECT_DATA_CHANGED_EVENT,
} from '../../../shared/repository/TauriRepository'
import RelationTypeDeleteDialog from '../components/RelationTypeDeleteDialog.vue'
import RelationTypeEditorDrawer from '../components/RelationTypeEditorDrawer.vue'
import RelationTypeLinePreview from '../components/RelationTypeLinePreview.vue'
import RelationTypePresetDialog from '../components/RelationTypePresetDialog.vue'
import RelationTypeReferencesDialog from '../components/RelationTypeReferencesDialog.vue'
import {
  RELATION_TYPES_TOPBAR_ACTION_EVENT,
  type RelationTypesTopbarAction,
} from '../model/relationTypesActions'

const route = useRoute()
const repository = useBranchloomRepository()
const relationTypesStore = useRelationTypesStore()
const session = useSessionStore()
const notifications = useNotificationsStore()

const projectId = computed(() => String(route.params.projectId ?? ''))
const loadState = ref<'loading' | 'ready' | 'error'>('loading')
const loadError = ref('')
const statusMessage = ref('')
const relationships = ref<Relationship[]>([])
const people = ref<Person[]>([])
const usageById = ref<Record<UUID, RelationTypeUsage>>({})

const editorOpen = ref(false)
const editingType = ref<RelationType>()
const editorError = ref('')

const presetDialogOpen = ref(false)
const presetError = ref('')

const referencesOpen = ref(false)
const referencingType = ref<RelationType>()

const deleteOpen = ref(false)
const deletingType = ref<RelationType>()
const deleteUsage = ref<RelationTypeUsage>()
const loadingDeleteUsage = ref(false)
const deleteError = ref('')
const deleteInUse = ref(false)

const draggedItem = ref<{ id: UUID; topology: RelationTopology } | null>(null)
const dragOverId = ref<UUID | null>(null)

let loadRequest = 0

const items = computed<RelationType[]>(() => relationTypesStore.getForProject(projectId.value))
const groupedItems = computed(() =>
  RELATION_TOPOLOGIES.map((topology) => ({
    topology,
    label: relationTopologyLabels[topology],
    items: items.value.filter((item) => item.topology === topology),
  })))

function usageFor(id: UUID): RelationTypeUsage {
  return usageById.value[id] ?? {
    relationships: relationships.value.filter((rel) => rel.type === 'custom' && rel.relationTypeId === id).length,
    publicationPlans: 0,
  }
}

function roleSummary(item: RelationType): string {
  if (item.direction === 'symmetric') {
    const role = getRelationEndpointRole(item, 'from')
    return role === item.name ? item.name : `${role} ↔ ${role}`
  }
  return `${getRelationEndpointRole(item, 'from')} → ${getRelationEndpointRole(item, 'to')}`
}

async function loadAll(scopedProjectId = projectId.value) {
  if (!scopedProjectId) return
  const request = ++loadRequest
  loadState.value = 'loading'
  loadError.value = ''
  try {
    const [loadedTypes, loadedRelationships, loadedPeoplePage] = await Promise.all([
      relationTypesStore.load(repository, scopedProjectId, { force: true }),
      repository.listRelationships(scopedProjectId),
      repository.listPeople(scopedProjectId, { page: 1, pageSize: 500, sort: 'name' }),
    ])
    if (request !== loadRequest || scopedProjectId !== projectId.value) return
    relationships.value = loadedRelationships.filter((rel) => rel.projectId === scopedProjectId)
    people.value = loadedPeoplePage.items.filter((person) => person.projectId === scopedProjectId && !person.deletedAt)

    const usageEntries = await Promise.all(
      loadedTypes.map(async (item): Promise<[UUID, RelationTypeUsage]> => {
        try {
          const usage = await relationTypesStore.getUsage(repository, scopedProjectId, item.id)
          return [item.id, usage]
        } catch {
          return [
            item.id,
            {
              relationships: relationships.value.filter((rel) => rel.type === 'custom' && rel.relationTypeId === item.id).length,
              publicationPlans: 0,
            },
          ]
        }
      }),
    )
    if (request !== loadRequest || scopedProjectId !== projectId.value) return
    usageById.value = Object.fromEntries(usageEntries)
    loadState.value = 'ready'
  } catch (cause) {
    if (request !== loadRequest || scopedProjectId !== projectId.value) return
    loadError.value = cause instanceof Error && localizeSystemMessage(cause.message).trim()
      ? localizeSystemMessage(cause.message)
      : t('关系类型暂时无法读取')
    loadState.value = 'error'
  }
}

function openCreate() {
  editingType.value = undefined
  editorError.value = ''
  editorOpen.value = true
}

function openEdit(item: RelationType) {
  editingType.value = item
  editorError.value = ''
  editorOpen.value = true
}

function openImportPreset() {
  presetError.value = ''
  presetDialogOpen.value = true
}

function openReferences(item: RelationType) {
  referencingType.value = item
  referencesOpen.value = true
}

async function openDelete(item: RelationType) {
  deletingType.value = item
  deleteUsage.value = undefined
  deleteError.value = ''
  deleteInUse.value = false
  deleteOpen.value = true
  loadingDeleteUsage.value = true
  try {
    const usage = await relationTypesStore.getUsage(repository, projectId.value, item.id)
    if (deletingType.value?.id !== item.id) return
    deleteUsage.value = usage
    usageById.value = { ...usageById.value, [item.id]: usage }
  } catch (cause) {
    if (deletingType.value?.id !== item.id) return
    deleteError.value = cause instanceof Error && localizeSystemMessage(cause.message).trim()
      ? localizeSystemMessage(cause.message)
      : t('无法统计关系类型引用情况')
  } finally {
    if (deletingType.value?.id === item.id) loadingDeleteUsage.value = false
  }
}

async function handleSave(candidate: RelationType, expectedRevision?: number) {
  editorError.value = ''
  session.saveStatus = 'saving'
  session.saveError = undefined
  try {
    const saved = await relationTypesStore.save(repository, candidate, expectedRevision)
    await session.refreshHistory(repository)
    session.saveStatus = 'saved'
    editorOpen.value = false
    editingType.value = undefined
    const usage = await relationTypesStore.getUsage(repository, projectId.value, saved.id).catch(() => usageFor(saved.id))
    usageById.value = { ...usageById.value, [saved.id]: usage }
  } catch (cause) {
    const details = cause instanceof Error && localizeSystemMessage(cause.message).trim()
      ? localizeSystemMessage(cause.message)
      : t('关系类型保存失败')
    editorError.value = details
    session.saveStatus = 'failed'
    session.saveError = details
  }
}

async function handleImportPreset(presetKey: RelationTypePresetKey) {
  presetError.value = ''
  session.saveStatus = 'saving'
  session.saveError = undefined
  try {
    const result = await relationTypesStore.importPreset(repository, projectId.value, presetKey)
    await session.refreshHistory(repository)
    session.saveStatus = 'saved'
    presetDialogOpen.value = false
    const createdCount = result.created.length
    const skippedCount = result.skippedNames.length
    const message = createdCount === 0
      ? t('所有预设类型均已存在，未新增')
      : skippedCount > 0
        ? t('已导入 {0} 个关系类型，跳过 {1} 个同名类型', [createdCount, skippedCount])
        : t('已导入 {0} 个关系类型', [createdCount])
    statusMessage.value = message
    notifications.push(message, 'success')
    await loadAll(projectId.value)
  } catch (cause) {
    const details = cause instanceof Error && localizeSystemMessage(cause.message).trim()
      ? localizeSystemMessage(cause.message)
      : t('预设关系类型导入失败')
    presetError.value = details
    session.saveStatus = 'failed'
    session.saveError = details
  }
}

async function handleConfirmDelete(item: RelationType) {
  deleteError.value = ''
  deleteInUse.value = false
  session.saveStatus = 'saving'
  session.saveError = undefined
  try {
    await relationTypesStore.remove(repository, projectId.value, item.id)
    await session.refreshHistory(repository)
    session.saveStatus = 'saved'
    deleteOpen.value = false
    deletingType.value = undefined
    const nextUsage = { ...usageById.value }
    delete nextUsage[item.id]
    usageById.value = nextUsage
  } catch (cause) {
    deleteInUse.value = isRelationTypeInUseError(cause)
    const details = cause instanceof Error && localizeSystemMessage(cause.message).trim()
      ? localizeSystemMessage(cause.message)
      : t('关系类型删除失败')
    deleteError.value = details
    session.saveStatus = 'failed'
    session.saveError = details
  }
}

function jumpToReferencesFromDelete(item: RelationType) {
  deleteOpen.value = false
  openReferences(item)
}

async function moveItem(item: RelationType, direction: 'up' | 'down') {
  if (relationTypesStore.saving) return
  session.saveStatus = 'saving'
  session.saveError = undefined
  try {
    await relationTypesStore.moveOrder(repository, projectId.value, item.id, direction)
    await session.refreshHistory(repository)
    session.saveStatus = 'saved'
  } catch (cause) {
    const details = cause instanceof Error && localizeSystemMessage(cause.message).trim()
      ? localizeSystemMessage(cause.message)
      : t('关系类型排序更新失败')
    loadError.value = details
    session.saveStatus = 'failed'
    session.saveError = details
  }
}

function handleDragStart(item: RelationType, event: DragEvent) {
  draggedItem.value = { id: item.id, topology: item.topology }
  event.dataTransfer?.setData('text/plain', item.id)
  if (event.dataTransfer) event.dataTransfer.effectAllowed = 'move'
}

function handleDragOver(item: RelationType, event: DragEvent) {
  if (!draggedItem.value || draggedItem.value.topology !== item.topology) return
  event.preventDefault()
  dragOverId.value = item.id
}

function handleDragEnd() {
  draggedItem.value = null
  dragOverId.value = null
}

async function handleDrop(target: RelationType, event: DragEvent) {
  event.preventDefault()
  const source = draggedItem.value
  handleDragEnd()
  if (!source || source.topology !== target.topology || source.id === target.id) return
  const group = items.value.filter((item) => item.topology === target.topology)
  const orderedIds = group.map(({ id }) => id)
  const fromIndex = orderedIds.indexOf(source.id)
  const toIndex = orderedIds.indexOf(target.id)
  if (fromIndex < 0 || toIndex < 0) return
  const [moved] = orderedIds.splice(fromIndex, 1)
  orderedIds.splice(toIndex, 0, moved!)
  session.saveStatus = 'saving'
  session.saveError = undefined
  try {
    await relationTypesStore.reorder(repository, projectId.value, target.topology, orderedIds)
    await session.refreshHistory(repository)
    session.saveStatus = 'saved'
  } catch (cause) {
    const details = cause instanceof Error && localizeSystemMessage(cause.message).trim()
      ? localizeSystemMessage(cause.message)
      : t('关系类型排序更新失败')
    loadError.value = details
    session.saveStatus = 'failed'
    session.saveError = details
  }
}

function onTopbarAction(event: Event) {
  const detail = (event as CustomEvent<RelationTypesTopbarAction>).detail
  if (detail === 'create') openCreate()
  else if (detail === 'import-preset') openImportPreset()
}

function onExternalRefresh() {
  void loadAll(projectId.value)
}

watch(projectId, (nextProjectId) => {
  statusMessage.value = ''
  editorOpen.value = false
  presetDialogOpen.value = false
  referencesOpen.value = false
  deleteOpen.value = false
  if (nextProjectId) void loadAll(nextProjectId)
}, { immediate: true })

onMounted(() => {
  window.addEventListener(RELATION_TYPES_TOPBAR_ACTION_EVENT, onTopbarAction)
  window.addEventListener(NATIVE_STATE_REFRESHED_EVENT, onExternalRefresh)
  window.addEventListener(PROJECT_DATA_CHANGED_EVENT, onExternalRefresh)
})

onBeforeUnmount(() => {
  window.removeEventListener(RELATION_TYPES_TOPBAR_ACTION_EVENT, onTopbarAction)
  window.removeEventListener(NATIVE_STATE_REFRESHED_EVENT, onExternalRefresh)
  window.removeEventListener(PROJECT_DATA_CHANGED_EVENT, onExternalRefresh)
})

defineExpose({ openCreate, openImportPreset })
</script>

<template>
  <section class="relation-types-view" aria-labelledby="relation-types-title">
    <ProjectManagementTabs />

    <header class="relation-types-view__heading">
      <div>
        <p>{{ t('项目管理') }}</p>
        <h1 id="relation-types-title">{{ t('关系类型管理') }}</h1>
        <span>{{ t('管理自定义关系词表与视觉样式') }}</span>
      </div>
    </header>

    <p v-if="statusMessage" class="relation-types-view__status" role="status">
      {{ statusMessage }}
    </p>

    <div
      v-if="loadState === 'loading'"
      class="relation-types-view__state"
      role="status"
      aria-busy="true"
    >
      {{ t('正在读取关系类型…') }}
    </div>

    <div
      v-else-if="loadState === 'error'"
      class="relation-types-view__state relation-types-view__state--error"
      role="alert"
    >
      <strong>{{ t('关系类型暂时无法读取') }}</strong>
      <span>{{ loadError }}</span>
      <BaseButton size="sm" variant="secondary" @click="loadAll(projectId)">
        {{ t('重新读取') }}
      </BaseButton>
    </div>

    <div v-else-if="items.length === 0" class="relation-types-view__empty">
      <EmptyState
        :title="t('暂无自定义关系类型')"
        :description="t('导入预设词表或新建自定义关系类型，用于表达师徒、信徒、宿敌、兼祧等扩展关系。')"
      >
        <template #actions>
          <BaseButton :name="t('导入预设')" variant="secondary" @click="openImportPreset">
            <IconDownload :size="17" aria-hidden="true" />{{ t('导入预设') }}
          </BaseButton>
          <BaseButton :name="t('新建关系类型')" @click="openCreate">
            <IconPlus :size="17" aria-hidden="true" />{{ t('新建关系类型') }}
          </BaseButton>
        </template>
      </EmptyState>
    </div>

    <div v-else class="relation-types-view__groups">
      <p v-if="loadError" class="relation-types-view__inline-error" role="alert">
        {{ loadError }}
      </p>

      <section
        v-for="group in groupedItems"
        :key="group.topology"
        class="relation-types-group"
        :data-topology-group="group.topology"
        :aria-labelledby="`relation-group-${group.topology}`"
      >
        <header class="relation-types-group__header">
          <h2 :id="`relation-group-${group.topology}`">{{ group.label }}</h2>
          <StatusBadge tone="neutral">{{ t('{0} 项', [group.items.length]) }}</StatusBadge>
        </header>

        <ul v-if="group.items.length" class="relation-types-group__list">
          <li
            v-for="(item, index) in group.items"
            :key="item.id"
            class="relation-type-card"
            :class="{ 'relation-type-card--drag-over': dragOverId === item.id }"
            :data-relation-type-id="item.id"
            draggable="true"
            @dragstart="handleDragStart(item, $event)"
            @dragover="handleDragOver(item, $event)"
            @dragend="handleDragEnd"
            @drop="handleDrop(item, $event)"
          >
            <div class="relation-type-card__main">
              <div class="relation-type-card__title">
                <strong>{{ item.name }}</strong>
                <StatusBadge tone="info">{{ relationDirectionLabels[item.direction] }}</StatusBadge>
              </div>
              <div class="relation-type-card__visual">
                <RelationTypeLinePreview
                  :line-style="item.lineStyle"
                  :color-token="item.colorToken"
                  :direction="item.direction"
                />
                <span>
                  {{ RELATION_LINE_STYLE_META[item.lineStyle].label }} ·
                  {{ RELATION_COLOR_PALETTE[item.colorToken].label }}
                </span>
              </div>
              <div class="relation-type-card__meta">
                <span>{{ t('双方角色') }}：{{ roleSummary(item) }}</span>
                <span>{{ t('引用关系 {0} 条', [usageFor(item.id).relationships]) }}</span>
                <span v-if="usageFor(item.id).publicationPlans > 0">
                  {{ t('编印方案引用 {0} 处', [usageFor(item.id).publicationPlans]) }}
                </span>
              </div>
              <p v-if="item.description" class="relation-type-card__description">
                {{ item.description }}
              </p>
            </div>

            <div class="relation-type-card__actions">
              <div class="relation-type-card__reorder">
                <BaseButton
                  variant="ghost"
                  size="sm"
                  :aria-label="`${t('上移')}：${item.name}`"
                  :disabled="index === 0 || relationTypesStore.saving"
                  @click="moveItem(item, 'up')"
                >
                  <IconArrowUp :size="16" aria-hidden="true" />
                  <span>{{ t('上移') }}</span>
                </BaseButton>
                <BaseButton
                  variant="ghost"
                  size="sm"
                  :aria-label="`${t('下移')}：${item.name}`"
                  :disabled="index === group.items.length - 1 || relationTypesStore.saving"
                  @click="moveItem(item, 'down')"
                >
                  <IconArrowDown :size="16" aria-hidden="true" />
                  <span>{{ t('下移') }}</span>
                </BaseButton>
              </div>
              <div class="relation-type-card__ops">
                <BaseButton
                  variant="ghost"
                  size="sm"
                  :aria-label="`${t('查看引用')}：${item.name}`"
                  @click="openReferences(item)"
                >
                  <IconEye :size="16" aria-hidden="true" />
                  <span>{{ t('查看引用') }}</span>
                </BaseButton>
                <BaseButton
                  variant="secondary"
                  size="sm"
                  :aria-label="`${t('编辑关系类型')}：${item.name}`"
                  @click="openEdit(item)"
                >
                  <IconPencil :size="16" aria-hidden="true" />
                  <span>{{ t('编辑') }}</span>
                </BaseButton>
                <BaseButton
                  variant="danger"
                  size="sm"
                  :aria-label="`${t('删除关系类型')}：${item.name}`"
                  @click="openDelete(item)"
                >
                  <IconTrash :size="16" aria-hidden="true" />
                  <span>{{ t('删除') }}</span>
                </BaseButton>
              </div>
            </div>
          </li>
        </ul>
        <p v-else class="relation-types-group__empty">
          {{ t('暂无可用自定义关系类型') }}
        </p>
      </section>
    </div>

    <RelationTypeEditorDrawer
      :open="editorOpen"
      :project-id="projectId"
      :existing="items"
      :relation-type="editingType"
      :referenced-count="editingType ? usageFor(editingType.id).relationships : 0"
      :saving="relationTypesStore.saving"
      :save-error="editorError"
      @close="editorOpen = false"
      @submit="handleSave"
    />

    <RelationTypePresetDialog
      :open="presetDialogOpen"
      :importing="relationTypesStore.saving"
      :error="presetError"
      @close="presetDialogOpen = false"
      @import="handleImportPreset"
    />

    <RelationTypeReferencesDialog
      :open="referencesOpen"
      :project-id="projectId"
      :relation-type="referencingType"
      :relationships="relationships"
      :people="people"
      @close="referencesOpen = false"
    />

    <RelationTypeDeleteDialog
      :open="deleteOpen"
      :relation-type="deletingType"
      :usage="deleteUsage"
      :loading-usage="loadingDeleteUsage"
      :deleting="relationTypesStore.saving"
      :error="deleteError"
      :in-use-error="deleteInUse"
      @close="deleteOpen = false"
      @confirm="handleConfirmDelete"
      @inspect-references="jumpToReferencesFromDelete"
    />
  </section>
</template>

<style scoped>
.relation-types-view {
  display: grid;
  width: min(72rem, 100%);
  gap: var(--space-5);
  margin: 0 auto;
}

.relation-types-view__heading {
  padding-bottom: var(--space-3);
  border-bottom: 1px solid var(--color-border);
}

.relation-types-view__heading p,
.relation-types-view__heading h1 {
  margin: 0;
}

.relation-types-view__heading p {
  color: var(--color-accent);
  font-size: .7rem;
  font-weight: 750;
  letter-spacing: .12em;
}

.relation-types-view__heading h1 {
  margin-top: var(--space-1);
  font-family: var(--font-heading);
  font-size: clamp(1.75rem, 3vw, 2.25rem);
  font-weight: 560;
}

.relation-types-view__heading span {
  display: block;
  margin-top: var(--space-1);
  color: var(--color-muted);
  font-size: .875rem;
}

.relation-types-view__status {
  margin: 0;
  padding: var(--space-3) var(--space-4);
  border-radius: var(--radius-sm);
  background: var(--color-success-surface);
  color: var(--color-success);
}

.relation-types-view__inline-error {
  margin: 0;
  padding: var(--space-3) var(--space-4);
  border-radius: var(--radius-sm);
  background: var(--color-danger-surface);
  color: var(--color-danger);
}

.relation-types-view__state {
  display: grid;
  justify-items: start;
  gap: var(--space-3);
  padding: var(--space-8);
  border: 1px dashed var(--color-border);
  border-radius: var(--radius-lg);
}

.relation-types-view__state--error {
  color: var(--color-danger);
}

.relation-types-view__empty {
  border: 1px dashed var(--color-border);
  border-radius: var(--radius-lg);
  background: var(--color-surface);
}

.relation-types-view__groups {
  display: grid;
  gap: var(--space-5);
}

.relation-types-group {
  overflow: hidden;
  border: 1px solid var(--color-border);
  border-radius: var(--radius-lg);
  background: var(--color-surface);
}

.relation-types-group__header {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: var(--space-3);
  padding: var(--space-4) var(--space-5);
  border-bottom: 1px solid var(--color-border);
}

.relation-types-group__header h2 {
  margin: 0;
  font-family: var(--font-heading);
  font-size: 1.125rem;
}

.relation-types-group__list {
  display: grid;
  margin: 0;
  padding: 0;
  list-style: none;
}

.relation-types-group__empty {
  margin: 0;
  padding: var(--space-4) var(--space-5);
  color: var(--color-muted);
  font-size: .875rem;
}

.relation-type-card {
  display: flex;
  align-items: flex-start;
  justify-content: space-between;
  gap: var(--space-4);
  padding: var(--space-4) var(--space-5);
  transition: background-color 140ms ease;
}

.relation-type-card + .relation-type-card {
  border-top: 1px solid var(--color-border);
}

.relation-type-card--drag-over {
  background: var(--color-muted-surface);
  outline: 2px dashed var(--color-primary);
  outline-offset: -2px;
}

.relation-type-card__main {
  display: grid;
  gap: var(--space-2);
  min-width: 0;
}

.relation-type-card__title {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: var(--space-2);
}

.relation-type-card__title strong {
  font-size: 1rem;
}

.relation-type-card__visual {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: var(--space-2);
  color: var(--color-muted);
  font-size: .8125rem;
}

.relation-type-card__meta {
  display: flex;
  flex-wrap: wrap;
  gap: var(--space-1) var(--space-4);
  color: var(--color-muted);
  font-size: .8125rem;
}

.relation-type-card__description {
  margin: 0;
  color: var(--color-muted);
  font-size: .85rem;
  line-height: 1.5;
}

.relation-type-card__actions {
  display: flex;
  flex: 0 0 auto;
  flex-direction: column;
  align-items: flex-end;
  gap: var(--space-2);
}

.relation-type-card__reorder,
.relation-type-card__ops {
  display: flex;
  flex-wrap: wrap;
  justify-content: flex-end;
  gap: var(--space-1);
}

@media (max-width: 48rem) {
  .relation-type-card {
    flex-direction: column;
  }

  .relation-type-card__actions {
    width: 100%;
    align-items: stretch;
  }

  .relation-type-card__reorder,
  .relation-type-card__ops {
    justify-content: flex-start;
  }
}
</style>
