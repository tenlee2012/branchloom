import { computed, reactive, ref } from 'vue'
import { acceptHMRUpdate, defineStore } from 'pinia'
import { localizeSystemMessage, t } from '../../shared/i18n'
import { sortRelationTypes } from '../../shared/domain/relationTypes'
import type {
  BranchloomRepository,
  RelationTopology,
  RelationType,
  RelationTypePresetImportResult,
  RelationTypePresetKey,
  RelationTypeUsage,
  UUID,
} from '../../shared/domain/types'

export const useRelationTypesStore = defineStore('relation-types', () => {
  const activeProjectId = ref<UUID>()
  const relationTypesByProject = reactive<Record<UUID, RelationType[]>>({})
  const usageById = reactive<Record<UUID, RelationTypeUsage>>({})
  const loading = ref(false)
  const saving = ref(false)
  const error = ref<string>()

  const relationTypes = computed<RelationType[]>(() =>
    activeProjectId.value ? (relationTypesByProject[activeProjectId.value] ?? []) : [])

  const byId = computed<Map<UUID, RelationType>>(
    () => new Map(relationTypes.value.map((item) => [item.id, item])),
  )

  const byTopology = computed<Record<RelationTopology, RelationType[]>>(() => {
    const grouped: Record<RelationTopology, RelationType[]> = {
      parent: [],
      partner: [],
      association: [],
    }
    for (const item of relationTypes.value) {
      grouped[item.topology].push(item)
    }
    return grouped
  })

  function formatError(cause: unknown, fallback: string): string {
    return cause instanceof Error && cause.message
      ? localizeSystemMessage(cause.message)
      : fallback
  }

  function setProjectItems(projectId: UUID, items: readonly RelationType[]): RelationType[] {
    const sorted = sortRelationTypes(items)
    relationTypesByProject[projectId] = sorted
    return sorted
  }

  function getForProject(projectId: UUID): RelationType[] {
    return relationTypesByProject[projectId] ?? []
  }

  function getById(relationTypeId: UUID, projectId?: UUID): RelationType | undefined {
    const targetProject = projectId ?? activeProjectId.value
    if (targetProject) {
      return (relationTypesByProject[targetProject] ?? []).find(({ id }) => id === relationTypeId)
    }
    for (const list of Object.values(relationTypesByProject)) {
      const match = list.find(({ id }) => id === relationTypeId)
      if (match) return match
    }
    return undefined
  }

  async function load(
    repository: BranchloomRepository,
    projectId: UUID,
    options: { force?: boolean } = {},
  ): Promise<RelationType[]> {
    activeProjectId.value = projectId
    if (!options.force && Object.hasOwn(relationTypesByProject, projectId)) {
      return relationTypesByProject[projectId]!
    }
    loading.value = true
    error.value = undefined
    try {
      const items = await repository.listRelationTypes(projectId)
      return setProjectItems(projectId, items)
    } catch (cause) {
      error.value = formatError(cause, t('关系类型暂时无法读取'))
      throw cause
    } finally {
      loading.value = false
    }
  }

  async function refresh(
    repository: BranchloomRepository,
    projectId?: UUID,
  ): Promise<RelationType[]> {
    const targetProject = projectId ?? activeProjectId.value
    if (!targetProject) return []
    return load(repository, targetProject, { force: true })
  }

  async function save(
    repository: BranchloomRepository,
    relationType: RelationType,
    expectedRevision?: number,
  ): Promise<RelationType> {
    saving.value = true
    error.value = undefined
    try {
      const saved = await repository.saveRelationType(relationType, expectedRevision)
      activeProjectId.value = saved.projectId
      const current = relationTypesByProject[saved.projectId] ?? []
      const next = current.some(({ id }) => id === saved.id)
        ? current.map((item) => (item.id === saved.id ? saved : item))
        : [...current, saved]
      setProjectItems(saved.projectId, next)
      return saved
    } catch (cause) {
      error.value = formatError(cause, t('关系类型保存失败'))
      throw cause
    } finally {
      saving.value = false
    }
  }

  async function remove(
    repository: BranchloomRepository,
    projectId: UUID,
    relationTypeId: UUID,
  ): Promise<void> {
    saving.value = true
    error.value = undefined
    try {
      await repository.deleteRelationType(projectId, relationTypeId)
      const current = relationTypesByProject[projectId] ?? []
      setProjectItems(projectId, current.filter(({ id }) => id !== relationTypeId))
      delete usageById[relationTypeId]
    } catch (cause) {
      error.value = formatError(cause, t('关系类型删除失败'))
      throw cause
    } finally {
      saving.value = false
    }
  }

  async function getUsage(
    repository: BranchloomRepository,
    projectId: UUID,
    relationTypeId: UUID,
  ): Promise<RelationTypeUsage> {
    error.value = undefined
    try {
      const usage = await repository.getRelationTypeUsage(projectId, relationTypeId)
      usageById[relationTypeId] = usage
      return usage
    } catch (cause) {
      error.value = formatError(cause, t('无法统计关系类型引用情况'))
      throw cause
    }
  }

  async function importPreset(
    repository: BranchloomRepository,
    projectId: UUID,
    presetKey: RelationTypePresetKey | string,
  ): Promise<RelationTypePresetImportResult> {
    saving.value = true
    error.value = undefined
    try {
      const result = await repository.importRelationTypePreset(projectId, presetKey)
      activeProjectId.value = projectId
      const items = await repository.listRelationTypes(projectId)
      setProjectItems(projectId, items)
      return result
    } catch (cause) {
      error.value = formatError(cause, t('预设关系类型导入失败'))
      throw cause
    } finally {
      saving.value = false
    }
  }

  async function reorder(
    repository: BranchloomRepository,
    projectId: UUID,
    topology: RelationTopology,
    orderedIds: readonly UUID[],
  ): Promise<RelationType[]> {
    saving.value = true
    error.value = undefined
    try {
      const current = relationTypesByProject[projectId] ?? await repository.listRelationTypes(projectId)
      const groupById = new Map(
        current
          .filter((item) => item.topology === topology)
          .map((item) => [item.id, item]),
      )
      const remaining = sortRelationTypes(
        [...groupById.values()].filter((item) => !orderedIds.includes(item.id)),
      )
      const sequence: RelationType[] = [
        ...orderedIds.map((id) => groupById.get(id)).filter((item): item is RelationType => Boolean(item)),
        ...remaining,
      ]
      const updatedById = new Map<UUID, RelationType>()
      for (let index = 0; index < sequence.length; index += 1) {
        const item = sequence[index]!
        const targetOrder = (index + 1) * 10
        if (item.sortOrder === targetOrder) continue
        const saved = await repository.saveRelationType(
          { ...item, sortOrder: targetOrder },
          item.revision,
        )
        updatedById.set(saved.id, saved)
      }
      const merged = current.map((item) => updatedById.get(item.id) ?? item)
      return setProjectItems(projectId, merged)
    } catch (cause) {
      error.value = formatError(cause, t('关系类型排序更新失败'))
      throw cause
    } finally {
      saving.value = false
    }
  }

  async function moveOrder(
    repository: BranchloomRepository,
    projectId: UUID,
    relationTypeId: UUID,
    direction: 'up' | 'down',
  ): Promise<RelationType[]> {
    const current = relationTypesByProject[projectId] ?? await repository.listRelationTypes(projectId)
    const target = current.find(({ id }) => id === relationTypeId)
    if (!target) return current
    const group = sortRelationTypes(current.filter((item) => item.topology === target.topology))
    const index = group.findIndex(({ id }) => id === relationTypeId)
    const swapIndex = direction === 'up' ? index - 1 : index + 1
    if (index < 0 || swapIndex < 0 || swapIndex >= group.length) return current
    const orderedIds = group.map(({ id }) => id)
    const [moved] = orderedIds.splice(index, 1)
    orderedIds.splice(swapIndex, 0, moved!)
    return reorder(repository, projectId, target.topology, orderedIds)
  }

  function clear(projectId?: UUID): void {
    if (projectId) {
      const removed = relationTypesByProject[projectId] ?? []
      for (const item of removed) delete usageById[item.id]
      delete relationTypesByProject[projectId]
      if (activeProjectId.value === projectId) activeProjectId.value = undefined
    } else {
      for (const key of Object.keys(relationTypesByProject)) delete relationTypesByProject[key]
      for (const key of Object.keys(usageById)) delete usageById[key]
      activeProjectId.value = undefined
    }
    error.value = undefined
  }

  return {
    activeProjectId,
    relationTypes,
    relationTypesByProject,
    byId,
    byTopology,
    usageById,
    loading,
    saving,
    error,
    getForProject,
    getById,
    load,
    refresh,
    save,
    remove,
    getUsage,
    importPreset,
    reorder,
    moveOrder,
    clear,
  }
})

if (import.meta.hot) {
  import.meta.hot.accept(acceptHMRUpdate(useRelationTypesStore, import.meta.hot))
}
