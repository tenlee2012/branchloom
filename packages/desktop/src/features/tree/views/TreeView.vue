<script setup lang="ts">
import { getLocale, localizeSystemMessage, t } from '../../../shared/i18n'
import { computed, nextTick, onBeforeUnmount, onMounted, ref, shallowRef, watch } from 'vue'
import { RouterLink, useRoute, useRouter } from 'vue-router'
import {
  IconArrowsMove,
  IconHierarchy,
  IconMaximize,
} from '@tabler/icons-vue'
import BaseButton from '../../../design-system/BaseButton.vue'
import EmptyState from '../../../design-system/EmptyState.vue'
import type {
  BoundedFamilySlice,
  Citation,
  Person,
  Place,
  Project,
  ProjectDisplayStyle,
  PrototypeState,
  Relationship,
  Source,
} from '../../../shared/domain/types'
import {
  DEFAULT_PROJECT_DISPLAY_STYLE,
  GRAPH_THEMES,
  normalizeProjectDisplayStyle,
} from '../../../shared/domain/displayStyle'
import { getPrimaryName } from '../../../shared/domain/personNames'
import { buildKinshipDescriptions } from '../../../shared/domain/kinship'
import { useNotificationsStore } from '../../../app/stores/notifications'
import { useRelationTypesStore } from '../../../app/stores/relationTypes'
import { useSessionStore } from '../../../app/stores/session'
import { useBranchloomRepository } from '../../../shared/repository/injection'
import QuickAddRelativeDialog from '../../relationships/components/QuickAddRelativeDialog.vue'
import RelationshipEditor from '../../relationships/components/RelationshipEditor.vue'
import FamilyGraph, { type GraphDensity, type GraphNodeAnchor } from '../components/FamilyGraph.vue'
import PersonQuickActions from '../components/PersonQuickActions.vue'
import PersonPreviewDrawer from '../components/PersonPreviewDrawer.vue'
import RelationshipResearchPanel from '../components/RelationshipResearchPanel.vue'
import TreeToolbar from '../components/TreeToolbar.vue'
import {
  buildVisibleGraph,
  buildVisibleGraphLegend,
  type CanvasLayoutMode,
  type TreeMode,
  type VisibleGraph,
  type VisibleLegendItem,
} from '../model/buildVisibleGraph'

const props = withDefaults(defineProps<{ warningThreshold?: number }>(), { warningThreshold: 80 })
const route = useRoute()
const router = useRouter()
const repository = useBranchloomRepository()
const relationTypesStore = useRelationTypesStore()
const session = useSessionStore()
const notifications = useNotificationsStore()
const projectId = computed(() => String(route.params.projectId ?? ''))
const project = ref<Project>()
const data = shallowRef<PrototypeState>()
const directoryPeople = ref<Person[]>([])
const sliceMeta = ref<Pick<BoundedFamilySlice, 'truncated' | 'limits'>>()
const locatedRelationshipRecord = ref<Relationship>()
const researchSources = ref<Source[]>([])
const researchCitations = ref<Citation[]>([])
const researchPlaces = ref<Place[]>([])
const loadState = ref<'loading' | 'ready' | 'error'>('loading')
const familySliceLoading = ref(false)
const loadError = ref('')
const centerPersonId = ref('')
const selectedPersonId = ref('')
const mode = ref<TreeMode>('combined')
const canvasLayout = ref<CanvasLayoutMode>('tree')
const showAssociations = ref(true)
const associationTypeFilter = ref('')
const legendCollapsed = ref(false)
const hiddenRelationKeys = ref<ReadonlySet<string>>(new Set())
const hoveredLegendKey = ref('')
const generationsUp = ref(2)
const generationsDown = ref(2)
const personSearch = ref('')
const personSearchState = ref<'idle' | 'loading' | 'ready' | 'error'>('idle')
const personSearchError = ref('')
const personSearchTotal = ref(0)
const pendingSearchPersonId = ref('')
const collapsedPersonIds = ref<ReadonlySet<string>>(new Set())
const density = ref<GraphDensity>({
  avatars: true,
  dates: true,
  places: true,
  relationships: true,
  names: false,
})
const quickAddOpen = ref(false)
const quickAddPreset = ref<'parent' | 'partner' | 'child' | 'custom'>('custom')
const relationshipEditorOpen = ref(false)
const researchClosed = ref(false)
const zoomLevel = ref(1)
const selectedNodeAnchor = ref<GraphNodeAnchor>()
const quickActionsVisible = ref(true)
const graphComponent = ref<{
  fit(): void
  relayout(): void
  zoomIn(): void
  zoomOut(): void
  zoomTo(zoomLevel: number): void
  locate(personId: string): void
} | null>(null)
let latestRequest = 0
let latestDirectoryRequest = 0
let latestDisplayStyleRequest = 0

const activeDisplayStyle = computed<Required<ProjectDisplayStyle>>(() =>
  normalizeProjectDisplayStyle(project.value?.displayStyle ?? DEFAULT_PROJECT_DISPLAY_STYLE))
const activeTheme = computed(() => GRAPH_THEMES[activeDisplayStyle.value.theme])
const highlightedRelationKey = computed(() =>
  hoveredLegendKey.value && !hiddenRelationKeys.value.has(hoveredLegendKey.value)
    ? hoveredLegendKey.value
    : '')
const hasLegendFilters = computed(() =>
  hiddenRelationKeys.value.size > 0 || highlightedRelationKey.value !== '')

const people = computed(() => uniqueById([...(data.value?.people ?? []), ...directoryPeople.value])
  .filter(({ deletedAt }) => !deletedAt))
const relationships = computed(() => data.value?.relationships ?? [])
const relationTypes = computed(() => relationTypesStore.getForProject(projectId.value))
const centerPerson = computed(() => people.value.find(({ id }) => id === centerPersonId.value))
const selectedPerson = computed(() => people.value.find(({ id }) => id === selectedPersonId.value))
const previewPersonId = computed(() => {
  const value = route.query.previewPersonId
  return typeof value === 'string' ? value : ''
})
const locatedRelationshipId = computed(() => {
  const value = route.query.relationship ?? route.query.relationshipId
  return typeof value === 'string' ? value : ''
})
const locatedRelationship = computed(() => locatedRelationshipId.value
  ? relationships.value.find(({ id }) => id === locatedRelationshipId.value)
    ?? (locatedRelationshipRecord.value?.id === locatedRelationshipId.value
      ? locatedRelationshipRecord.value
      : undefined)
  : undefined)
const selectedRelationships = computed(() => selectedPerson.value
  ? relationships.value.filter(({ fromPersonId, toPersonId }) =>
      fromPersonId === selectedPerson.value!.id || toPersonId === selectedPerson.value!.id)
  : [])
const emptyGraph: VisibleGraph = {
  status: 'missing-center', nodes: [], edges: [], thresholdExceeded: false, warningThreshold: props.warningThreshold,
}
const graph = computed(() => {
  if (!data.value) return emptyGraph
  const visible = buildVisibleGraph(data.value, {
      centerPersonId: centerPersonId.value,
      mode: mode.value,
      generationsUp: mode.value === 'descendants' ? 0 : generationsUp.value,
      generationsDown: mode.value === 'ancestors' ? 0 : generationsDown.value,
      collapsedPersonIds: collapsedPersonIds.value,
      warningThreshold: props.warningThreshold,
      relationTypes: relationTypes.value,
      showAssociations: showAssociations.value,
      associationTypeFilter: associationTypeFilter.value,
      canvasLayout: canvasLayout.value,
    })
  if (!sliceMeta.value || visible.status === 'missing-center') return visible
  return {
    ...visible,
    thresholdExceeded: visible.thresholdExceeded || sliceMeta.value.truncated,
    truncated: visible.truncated || sliceMeta.value.truncated,
    limits: sliceMeta.value.limits,
  }
})
const legendItems = computed(() => buildVisibleGraphLegend(graph.value.edges, relationTypes.value))
const annotations = computed(() => {
  const query = personSearch.value.trim().toLowerCase()
  return {
    searchPersonIds: new Set(query ? [
      ...graph.value.nodes.filter(({ person }) => person.names.some(({ value }) => value.toLowerCase().includes(query))).map(({ id }) => id),
      ...(personSearchState.value === 'ready' ? directoryPeople.value.map(({ id }) => id) : []),
    ] : []),
    kinships: buildKinshipDescriptions(people.value, relationships.value, selectedPersonId.value, getLocale()),
  }
})
const needsDefaultCenter = computed(() => (
  graph.value.status === 'missing-center'
  && !centerPersonId.value
  && !project.value?.defaultPersonId
  && people.value.length > 0
))
const visibleRelationshipIds = computed(() => new Set(graph.value.edges.map(({ id }) => id)))
const researchRelationship = computed(() => {
  if (locatedRelationship.value) return locatedRelationship.value
  const visiblePartners = relationships.value.filter(({ category, id }) =>
    category === 'partner' && visibleRelationshipIds.value.has(id))
  return visiblePartners.find(({ type }) => type === 'married')
    ?? visiblePartners[0]
    ?? relationships.value.find(({ category }) => category === 'partner')
})
const researchFromPerson = computed(() => researchRelationship.value
  ? people.value.find(({ id }) => id === researchRelationship.value!.fromPersonId)
  : undefined)

watch(projectId, () => {
  latestDirectoryRequest += 1
  personSearch.value = ''
  personSearchState.value = 'idle'
  pendingSearchPersonId.value = ''
  associationTypeFilter.value = ''
  hiddenRelationKeys.value = new Set()
  hoveredLegendKey.value = ''
  researchClosed.value = false
  relationshipEditorOpen.value = false
  void load()
}, { immediate: true })
watch(
  () => [route.query.personId, route.query.person] as const,
  ([personId, legacyPersonId]) => {
    if (loadState.value !== 'ready') return
    const nextCenter = typeof personId === 'string'
      ? personId
      : typeof legacyPersonId === 'string'
        ? legacyPersonId
        : project.value?.defaultPersonId ?? ''
    if (nextCenter !== centerPersonId.value) {
      centerPersonId.value = nextCenter
      selectedPersonId.value = ''
      selectedNodeAnchor.value = undefined
      void refreshFamilySlice(nextCenter)
    }
    if (typeof personId !== 'string' && typeof legacyPersonId === 'string') {
      const { person: _legacyPerson, ...query } = route.query
      void router.replace({ query: { ...query, personId: legacyPersonId } })
    }
  },
)
watch(locatedRelationshipId, (nextId, previousId) => {
  if (loadState.value !== 'ready' || nextId === previousId) return
  if (nextId) void load()
  else locatedRelationshipRecord.value = undefined
})
watch(previewPersonId, (nextId, previousId) => {
  if (loadState.value !== 'ready' || nextId === previousId) return
  if (nextId) void load()
  else {
    selectedPersonId.value = ''
    selectedNodeAnchor.value = undefined
  }
})
watch([mode, generationsUp, generationsDown], () => {
  if (loadState.value === 'ready' && centerPersonId.value) {
    void refreshFamilySlice(centerPersonId.value)
  }
})
watch(personSearch, () => {
  if (loadState.value === 'ready') void refreshPersonDirectory()
})
watch([graph, loadState, pendingSearchPersonId, familySliceLoading], async () => {
  const personId = pendingSearchPersonId.value
  if (!personId || loadState.value !== 'ready' || familySliceLoading.value || graph.value.thresholdExceeded
    || !graph.value.nodes.some(({ id }) => id === personId)) return
  pendingSearchPersonId.value = ''
  selectPerson(personId, false)
  await nextTick()
  graphComponent.value?.locate(personId)
}, { flush: 'post' })

function locateRelationship() {
  if (loadState.value !== 'ready' || !locatedRelationship.value) return
  centerPersonId.value = locatedRelationship.value.fromPersonId
  selectedPersonId.value = locatedRelationship.value.toPersonId
}

async function load() {
  const request = ++latestRequest
  const scopedProjectId = projectId.value
  const requestedPreviewPersonId = previewPersonId.value
  loadState.value = 'loading'
  familySliceLoading.value = false
  loadError.value = ''
  quickAddOpen.value = false
  quickActionsVisible.value = true
  selectedPersonId.value = ''
  selectedNodeAnchor.value = undefined
  try {
    const [loadedProject, peoplePage, loadedSources, loadedCitations, loadedPlaces] = await Promise.all([
      repository.getProject(scopedProjectId),
      repository.listPeople(scopedProjectId, { page: 1, pageSize: 100, sort: 'name' }),
      repository.listSources(scopedProjectId),
      repository.listCitations(scopedProjectId),
      repository.listPlaces(scopedProjectId),
      relationTypesStore.load(repository, scopedProjectId, { force: true }),
    ])
    const relationshipId = locatedRelationshipId.value
    const targetRelationship = relationshipId
      ? await repository.getRelationship(scopedProjectId, relationshipId)
      : undefined
    const routePersonId = typeof route.query.personId === 'string'
      ? route.query.personId
      : typeof route.query.person === 'string'
        ? route.query.person
        : undefined
    const nextCenterPersonId = targetRelationship?.fromPersonId
      ?? routePersonId
      ?? loadedProject.defaultPersonId
      ?? ''
    const slice = await loadSlice(scopedProjectId, nextCenterPersonId)
    const relationshipPeople = targetRelationship
      ? await Promise.all([
          repository.getPerson(targetRelationship.fromPersonId),
          repository.getPerson(targetRelationship.toPersonId),
        ])
      : []
    let previewPerson = requestedPreviewPersonId
      ? peoplePage.items.find(({ id }) => id === requestedPreviewPersonId)
        ?? slice?.people.find(({ id }) => id === requestedPreviewPersonId)
      : undefined
    if (requestedPreviewPersonId && !previewPerson) {
      try {
        const candidate = await repository.getPerson(requestedPreviewPersonId)
        if (candidate.projectId === scopedProjectId && !candidate.deletedAt) previewPerson = candidate
      } catch (error) {
        if (!(error instanceof Error && 'code' in error && error.code === 'not-found')) throw error
      }
    }
    const locatedPeople = uniqueById([
      ...relationshipPeople,
      ...(previewPerson ? [previewPerson] : []),
    ])
    if (request !== latestRequest || scopedProjectId !== projectId.value
      || requestedPreviewPersonId !== previewPersonId.value) return
    project.value = loadedProject
    session.openProject(loadedProject, repository.getHistoryState())
    directoryPeople.value = peoplePage.items
    researchSources.value = loadedSources
    researchCitations.value = loadedCitations
    researchPlaces.value = loadedPlaces
    locatedRelationshipRecord.value = targetRelationship
    centerPersonId.value = nextCenterPersonId
    selectedPersonId.value = ''
    selectedNodeAnchor.value = undefined
    applySlice(loadedProject, slice, locatedPeople, targetRelationship)
    if (typeof route.query.personId !== 'string' && typeof route.query.person === 'string') {
      const { person: legacyPersonId, ...query } = route.query
      void router.replace({ query: { ...query, personId: legacyPersonId } })
    }
    loadState.value = 'ready'
    if (personSearch.value.trim()) void refreshPersonDirectory()
    locateRelationship()
    if (previewPerson) selectedPersonId.value = previewPerson.id
  } catch (error) {
    if (request !== latestRequest) return
    loadError.value = error instanceof Error ? localizeSystemMessage(error.message) : t('本地家谱资料无法读取')
    loadState.value = 'error'
  }
}

async function loadSlice(scopedProjectId: string, personId: string): Promise<BoundedFamilySlice | undefined> {
  if (!personId) return undefined
  try {
    return await repository.getTreeFamilySlice(scopedProjectId, personId, {
      generationsUp: mode.value === 'descendants' ? 0 : generationsUp.value,
      generationsDown: mode.value === 'ancestors' ? 0 : generationsDown.value,
    })
  } catch (error) {
    if (error instanceof Error && 'code' in error && error.code === 'not-found') return undefined
    throw error
  }
}

function uniqueById<T extends { id: string }>(items: T[]): T[] {
  return [...new Map(items.map((item) => [item.id, item])).values()]
}

function applySlice(
  loadedProject: Project,
  slice: BoundedFamilySlice | undefined,
  locatedPeople: Person[] = [],
  targetRelationship?: Relationship,
) {
  locatedRelationshipRecord.value = targetRelationship
  sliceMeta.value = slice
    ? { truncated: slice.truncated, limits: slice.limits }
    : undefined
  data.value = {
    schemaVersion: 2,
    projects: [loadedProject],
    people: uniqueById([...directoryPeople.value, ...(slice?.people ?? []), ...locatedPeople]),
    organizations: [],
    careers: [],
    personTitles: [],
    relationTypes: relationTypes.value,
    relationships: uniqueById([...(slice?.relationships ?? []), ...(targetRelationship ? [targetRelationship] : [])]),
    places: slice?.places ?? [],
    events: [], sources: [], citations: [], attachments: [], attachmentLinks: [], snapshots: [], issues: [],
  }
}

async function refreshPersonDirectory() {
  if (!project.value) return
  const request = ++latestDirectoryRequest
  const scopedProjectId = project.value.id
  const query = personSearch.value.trim()
  personSearchState.value = query ? 'loading' : 'idle'
  personSearchError.value = ''
  try {
    const page = await repository.listPeople(scopedProjectId, {
      page: 1,
      pageSize: 100,
      ...(query ? { search: query } : {}),
      sort: 'name',
    })
    if (request !== latestDirectoryRequest || scopedProjectId !== projectId.value || !project.value) return
    directoryPeople.value = page.items
    personSearchTotal.value = page.total
    personSearchState.value = query ? 'ready' : 'idle'
  } catch (error) {
    if (request !== latestDirectoryRequest || scopedProjectId !== projectId.value) return
    personSearchError.value = error instanceof Error ? localizeSystemMessage(error.message) : t('人物搜索未能完成')
    personSearchState.value = 'error'
  }
}

async function refreshFamilySlice(personId: string) {
  if (!project.value) return
  const request = ++latestRequest
  const scopedProjectId = project.value.id
  familySliceLoading.value = true
  loadError.value = ''
  try {
    const slice = await loadSlice(scopedProjectId, personId)
    if (request !== latestRequest || scopedProjectId !== projectId.value
      || personId !== centerPersonId.value || !project.value) return
    applySlice(project.value, slice)
  } catch (error) {
    if (request !== latestRequest) return
    loadError.value = error instanceof Error ? localizeSystemMessage(error.message) : t('本地家谱资料无法读取')
    loadState.value = 'error'
  } finally {
    if (request === latestRequest) familySliceLoading.value = false
  }
}

function primaryName(person: Person | undefined) {
  return person ? getPrimaryName(person) : t('未选择')
}

async function changeCenter(personId: string) {
  selectedPersonId.value = personId
  const {
    person: _legacyPerson,
    relationship: _relationship,
    relationshipId: _relationshipId,
    previewPersonId: _previewPersonId,
    ...query
  } = route.query
  await router.replace({ query: { ...query, personId } })
}

async function jumpToSearchPerson(personId: string) {
  pendingSearchPersonId.value = personId
  if (!graph.value.nodes.some(({ id }) => id === personId)) {
    await changeCenter(personId)
  }
}

async function closePersonPreview() {
  quickAddOpen.value = false
  selectedPersonId.value = ''
  selectedNodeAnchor.value = undefined
  if (!previewPersonId.value) return
  const { previewPersonId: _previewPersonId, ...query } = route.query
  await router.replace({ query })
}

function updateAssociationTypeFilter(nextFilter: string) {
  associationTypeFilter.value = nextFilter
  if (nextFilter) {
    const selected = relationTypes.value.find(({ id }) => id === nextFilter)
    if (!selected || selected.topology === 'association') showAssociations.value = true
  }
}

async function updateDisplayStyle(nextStyle: ProjectDisplayStyle) {
  const current = project.value
  if (!current || current.id !== projectId.value) return
  const normalized = normalizeProjectDisplayStyle(nextStyle)
  const previousProject = current
  const optimistic: Project = { ...current, displayStyle: normalized }
  const request = ++latestDisplayStyleRequest
  project.value = optimistic
  session.openProject(optimistic)
  try {
    const saved = await repository.updateProject(current.id, { displayStyle: normalized })
    if (request !== latestDisplayStyleRequest || projectId.value !== current.id) return
    project.value = saved
    session.openProject(saved)
  } catch (error) {
    if (request !== latestDisplayStyleRequest || projectId.value !== current.id) return
    project.value = previousProject
    session.openProject(previousProject)
    const message = error instanceof Error ? localizeSystemMessage(error.message) : t('项目显示风格设置无效')
    notifications.push(message, 'danger')
  }
}

function isLegendHidden(key: string): boolean {
  return hiddenRelationKeys.value.has(key)
}

function toggleLegendItem(key: string) {
  const next = new Set(hiddenRelationKeys.value)
  if (next.has(key)) {
    next.delete(key)
  } else {
    next.add(key)
    if (hoveredLegendKey.value === key) hoveredLegendKey.value = ''
  }
  hiddenRelationKeys.value = next
}

function setHoveredLegendKey(key: string) {
  if (!isLegendHidden(key)) hoveredLegendKey.value = key
}

function clearHoveredLegendKey(key: string) {
  if (hoveredLegendKey.value === key) hoveredLegendKey.value = ''
}

function resetLegendFilters() {
  hiddenRelationKeys.value = new Set()
  hoveredLegendKey.value = ''
}

function legendStrokeColor(item: VisibleLegendItem): string {
  const theme = activeTheme.value
  if (item.type !== 'custom') return theme.edge[item.type] ?? item.strokeColor
  const relationType = item.relationTypeId
    ? relationTypes.value.find(({ id }) => id === item.relationTypeId)
    : undefined
  return relationType
    ? theme.customColorMap[relationType.colorToken].stroke
    : item.strokeColor
}

async function changeMode(nextMode: TreeMode) {
  mode.value = nextMode
  if (nextMode === 'combined') return
  const selectedId = selectedPersonId.value
  if (selectedId && selectedId !== centerPersonId.value) await changeCenter(selectedId)
}

function selectPerson(personId: string, showQuickActions = true) {
  if (personId !== selectedPersonId.value) selectedNodeAnchor.value = undefined
  selectedPersonId.value = personId
  quickActionsVisible.value = showQuickActions
}

function updateSelectedNodeAnchor(anchor: GraphNodeAnchor | undefined) {
  if (!anchor || anchor.personId !== selectedPersonId.value) {
    if (!anchor) selectedNodeAnchor.value = undefined
    return
  }
  selectedNodeAnchor.value = anchor
}

function toggleBranch(personId: string) {
  const next = new Set(collapsedPersonIds.value)
  if (next.has(personId)) next.delete(personId)
  else next.add(personId)
  collapsedPersonIds.value = next
}

function handleRelativeSaved(person: Person, relationship: Relationship, additionalRelationships: Relationship[] = []) {
  if (!data.value) return
  data.value = {
    ...data.value,
    people: [...data.value.people, person],
    relationships: [...data.value.relationships, relationship, ...additionalRelationships],
  }
  quickAddOpen.value = false
}

function handleRelationshipSaved(relationship: Relationship) {
  if (!data.value) return
  data.value = {
    ...data.value,
    relationships: data.value.relationships.map((item) =>
      item.id === relationship.id ? relationship : item),
  }
  locatedRelationshipRecord.value = relationship
  relationshipEditorOpen.value = false
}

function openQuickAdd(preset: 'parent' | 'partner' | 'child' | 'custom' = 'custom') {
  selectedPersonId.value ||= centerPersonId.value
  if (!selectedPersonId.value) return
  quickAddPreset.value = preset
  quickAddOpen.value = true
}

function fitCanvas() {
  graphComponent.value?.fit()
}

function addPerson() {
  void router.push({ name: 'person-new', params: { projectId: projectId.value } })
}

function shrinkRange() {
  if (generationsUp.value >= generationsDown.value && generationsUp.value > 0) generationsUp.value -= 1
  else if (generationsDown.value > 0) generationsDown.value -= 1
}

function handleTreeEscape(event: KeyboardEvent) {
  if (event.key !== 'Escape' || event.defaultPrevented || !selectedPersonId.value) return
  if (quickAddOpen.value || relationshipEditorOpen.value) return
  if (document.querySelector('[role="dialog"][aria-modal="true"]')) return
  void closePersonPreview()
}

onMounted(() => document.addEventListener('keydown', handleTreeEscape))
onBeforeUnmount(() => {
  latestRequest += 1
  latestDirectoryRequest += 1
  document.removeEventListener('keydown', handleTreeEscape)
})

defineExpose({ fitCanvas, addPerson })
</script>

<template>
  <section class="tree-view" aria-labelledby="tree-view-title">
    <h1 id="tree-view-title" class="visually-hidden">{{ t('家谱树') }}</h1>
    <p
      v-if="locatedRelationship"
      class="tree-view__located"
      role="status"
      :data-located-relationship-id="locatedRelationship.id"
    >{{ t('已定位关系') }} <code>{{ locatedRelationship.id }}</code>{{ t('，并选中相关人物。') }}</p>

    <TreeToolbar
      :mode="mode"
      :canvas-layout="canvasLayout"
      :show-associations="showAssociations"
      :association-type-filter="associationTypeFilter"
      :relation-types="relationTypes"
      :display-style="activeDisplayStyle"
      :generations-up="generationsUp"
      :generations-down="generationsDown"
      :density="density"
      :people="people"
      :center-person-id="centerPersonId"
      :person-search="personSearch"
      :search-results="directoryPeople"
      :search-state="personSearchState"
      :search-error="personSearchError"
      :search-total="personSearchTotal"
      :collapsed-count="collapsedPersonIds.size"
      :zoom-level="zoomLevel"
      @update-mode="changeMode"
      @update-canvas-layout="canvasLayout = $event"
      @update-show-associations="showAssociations = $event"
      @update-association-type-filter="updateAssociationTypeFilter"
      @update-display-style="updateDisplayStyle"
      @update-generations-up="generationsUp = $event"
      @update-generations-down="generationsDown = $event"
      @update-density="density = $event"
      @update-person-search="personSearch = $event"
      @jump="changeCenter"
      @locate="jumpToSearchPerson"
      @retry-search="refreshPersonDirectory"
      @relayout="graphComponent?.relayout()"
      @zoom-in="graphComponent?.zoomIn()"
      @zoom-out="graphComponent?.zoomOut()"
      @zoom-to="graphComponent?.zoomTo($event)"
      @clear-collapsed="collapsedPersonIds = new Set()"
    />

    <div
      class="tree-view__workbench"
      :class="{ 'tree-view__workbench--no-panel': !selectedPerson && (!researchRelationship || researchClosed) }"
    >
      <div v-if="loadState === 'loading'" class="tree-view__state" role="status">
        <span class="tree-view__spinner" aria-hidden="true" /> {{ t('正在计算家谱显示范围…') }} </div>
      <div v-else-if="loadState === 'error'" class="tree-view__state tree-view__state--error" role="alert">
        <strong>{{ t('家谱树未能读取') }}</strong>
        <span>{{ loadError }}</span>
        <BaseButton variant="secondary" size="sm" @click="load">{{ t('重新读取') }}</BaseButton>
      </div>

      <div v-else-if="graph.status === 'missing-center'" class="tree-view__empty" role="status">
        <EmptyState
          :title="needsDefaultCenter ? t('尚未设置中心人物') : t('没有找到中心人物')"
          :description="needsDefaultCenter
            ? t('请前往人物列表选择一位中心人物，再查看家谱树。')
            : people.length
              ? t('请从工具栏选择一位人物，或返回人物档案确认资料。')
              : t('从第一个人物开始，逐步添加父母、伴侣和子女。')"
        >
          <span class="tree-view__empty-mark">{{ t('谱') }}</span>
          <template #actions>
            <RouterLink
              v-if="needsDefaultCenter"
              :to="{ name: 'project-people', params: { projectId } }"
            > {{ t('前往人物列表设置') }} </RouterLink>
            <RouterLink v-else :to="{ name: 'project-people', params: { projectId } }"> {{ t('前往人物档案') }} </RouterLink>
          </template>
        </EmptyState>
      </div>

      <div v-else-if="graph.thresholdExceeded" class="tree-view__threshold" role="alert">
        <span class="tree-view__threshold-mark" aria-hidden="true">!</span>
        <div>
          <strong>{{ t('当前范围包含 {0} 位人物，请缩小显示范围', [graph.nodes.length]) }}</strong>
          <p>{{ t('为保持缩放和平移流畅，家谱树一次最多建议显示 {0} 位人物。减少代数或收起分支后再查看。', [graph.warningThreshold]) }}</p>
        </div>
        <BaseButton variant="secondary" @click="shrinkRange">{{ t('缩小显示范围') }}</BaseButton>
      </div>

      <div v-else class="tree-view__canvas-wrap">
        <FamilyGraph
          ref="graphComponent"
          :graph="graph"
          :density="density"
          :layout-mode="canvasLayout"
          :display-style="activeDisplayStyle"
          :hidden-relation-keys="hiddenRelationKeys"
          :highlighted-relation-key="highlightedRelationKey"
          :selected-person-id="selectedPersonId"
          :annotations="annotations"
          @node-click="selectPerson"
          @node-double-click="changeCenter"
          @canvas-click="closePersonPreview"
          @selected-node-anchor-change="updateSelectedNodeAnchor"
          @zoom-change="zoomLevel = $event"
        />
        <PersonQuickActions
          v-if="selectedPerson && selectedNodeAnchor && quickActionsVisible"
          :person-name="primaryName(selectedPerson)"
          :anchor="selectedNodeAnchor"
          @action="openQuickAdd"
          @close="closePersonPreview"
        />
        <div v-if="centerPerson" class="visually-hidden" aria-live="polite"> {{ t('中心人物：') }}<strong>{{ primaryName(centerPerson) }}</strong>
        </div>
        <section v-if="legendItems.length" class="tree-view__legend" :aria-label="t('关系图例')">
          <header class="tree-view__legend-header">
            <strong>{{ t('图例') }}</strong>
            <div class="tree-view__legend-controls">
              <button
                v-if="hasLegendFilters"
                type="button"
                class="tree-view__legend-reset"
                :aria-label="t('重置图例筛选')"
                @click="resetLegendFilters"
              >{{ t('显示全部关系') }}</button>
              <button
                type="button"
                class="tree-view__legend-toggle"
                :aria-expanded="!legendCollapsed"
                :aria-label="legendCollapsed ? t('展开图例') : t('收起图例')"
                @click="legendCollapsed = !legendCollapsed"
              >{{ legendCollapsed ? t('展开图例') : t('收起图例') }}</button>
            </div>
          </header>
          <ul v-if="!legendCollapsed" class="tree-view__legend-list" :aria-label="t('筛选关系图例')">
            <li v-for="item in legendItems" :key="item.key" :data-legend-key="item.key">
              <button
                type="button"
                class="tree-view__legend-item"
                :class="{
                  'is-hidden': isLegendHidden(item.key),
                  'is-highlighted': highlightedRelationKey === item.key && !isLegendHidden(item.key),
                }"
                :aria-pressed="!isLegendHidden(item.key)"
                :aria-label="isLegendHidden(item.key) ? t('点击显示「{0}」连线', [item.label]) : t('点击隐藏「{0}」连线', [item.label])"
                :title="t('点击切换显示或高亮该关系类型')"
                @click="toggleLegendItem(item.key)"
                @mouseenter="setHoveredLegendKey(item.key)"
                @mouseleave="clearHoveredLegendKey(item.key)"
                @focus="setHoveredLegendKey(item.key)"
                @blur="clearHoveredLegendKey(item.key)"
              >
                <svg width="36" height="14" viewBox="0 0 36 14" aria-hidden="true">
                  <line
                    x1="2"
                    y1="7"
                    :x2="item.showArrow ? 27 : 34"
                    y2="7"
                    :stroke="legendStrokeColor(item)"
                    stroke-width="2.5"
                    :stroke-dasharray="item.svgDashArray || undefined"
                  />
                  <polygon
                    v-if="item.showArrow"
                    points="26,3 35,7 26,11"
                    :fill="legendStrokeColor(item)"
                  />
                </svg>
                <span>{{ item.label }}</span>
              </button>
            </li>
          </ul>
        </section>
        <div class="tree-view__canvas-actions" :aria-label="t('画布工具')">
          <button type="button" :aria-label="t('拖动画布')"><IconArrowsMove :size="22" aria-hidden="true" /></button>
          <button type="button" :aria-label="t('适应家谱')" @click="graphComponent?.fit()"><IconMaximize :size="22" aria-hidden="true" /></button>
          <button type="button" :aria-label="t('重新排列家谱')" @click="graphComponent?.relayout()"><IconHierarchy :size="22" aria-hidden="true" /></button>
        </div>
      </div>
      <PersonPreviewDrawer
        v-if="selectedPerson"
        inline
        :open="true"
        :person="selectedPerson"
        :relationships="selectedRelationships"
        :people="people"
        :relation-types="relationTypes"
        :collapsed="selectedPerson ? collapsedPersonIds.has(selectedPerson.id) : false"
        :is-center="selectedPerson?.id === centerPersonId"
        @close="closePersonPreview"
        @center="changeCenter"
        @toggle-branch="toggleBranch"
        @quick-add="openQuickAdd('custom')"
      />
      <RelationshipResearchPanel
        v-else-if="researchRelationship && !researchClosed"
        :project-id="projectId"
        :relationship="researchRelationship"
        :people="people"
        :places="researchPlaces"
        :sources="researchSources"
        :citations="researchCitations"
        :relation-types="relationTypes"
        @close="researchClosed = true"
        @edit="relationshipEditorOpen = true"
      />
    </div>
    <QuickAddRelativeDialog
      v-if="selectedPerson"
      :open="quickAddOpen"
      :project-id="projectId"
      :person="selectedPerson"
      :preset="quickAddPreset"
      @close="quickAddOpen = false"
      @saved="handleRelativeSaved"
    />
    <RelationshipEditor
      v-if="researchRelationship && researchFromPerson"
      :open="relationshipEditorOpen"
      :project-id="projectId"
      :person="researchFromPerson"
      :relationship="researchRelationship"
      @close="relationshipEditorOpen = false"
      @saved="handleRelationshipSaved"
    />
  </section>
</template>

<style scoped>
.tree-view { position: relative; display: grid; height: 100%; min-height: 0; grid-template-rows: auto minmax(0, 1fr); background: var(--color-card); color: var(--color-text); }
.tree-view__workbench { display: grid; min-width: 0; min-height: 0; grid-template-columns: minmax(0, 1fr) 26rem; }
.tree-view__workbench--no-panel { grid-template-columns: minmax(0, 1fr); }
.tree-view__state, .tree-view__empty, .tree-view__threshold { display: grid; min-height: 28rem; place-content: center; justify-items: center; gap: var(--space-3); padding: var(--space-8); background: var(--color-surface); color: var(--color-text); text-align: center; }
.tree-view__located { position: absolute; z-index: 8; top: 5rem; left: 50%; padding: var(--space-2) var(--space-3); margin: 0; transform: translateX(-50%); border-radius: var(--radius-sm); background: var(--color-info-surface); color: var(--color-info); }
.tree-view__state--error { border-color: var(--color-danger); background: var(--color-danger-surface); color: var(--color-danger); }
.tree-view__spinner { width: 2rem; height: 2rem; border: 3px solid var(--color-border); border-top-color: var(--color-primary); border-radius: 50%; animation: spin .7s linear infinite; }
.tree-view__empty-mark { display: grid; width: 3.5rem; height: 3.5rem; place-items: center; border-radius: 50%; background: var(--color-primary); color: var(--color-surface); font-family: var(--font-heading); font-size: 1.4rem; }
.tree-view__empty a { color: var(--color-primary); font-weight: 700; }
.tree-view__threshold { grid-template-columns: auto minmax(0, 32rem) auto; min-height: 24rem; place-items: center start; text-align: left; }
.tree-view__threshold-mark { display: grid; width: 3rem; height: 3rem; place-items: center; border-radius: 50%; background: var(--color-warning-surface); color: var(--color-warning); font-family: var(--font-heading); font-size: 1.5rem; }
.tree-view__threshold p { margin-bottom: 0; color: var(--color-muted); }
.tree-view__canvas-wrap { position: relative; min-width: 0; min-height: 0; overflow: hidden; border-right: 1px solid var(--color-border); background: var(--color-card); }
.tree-view__legend { position: absolute; z-index: 2; top: 1.25rem; left: 1.25rem; display: grid; max-width: 17.5rem; max-height: 22rem; overflow: auto; gap: .45rem; padding: .65rem .75rem; border: 1px solid var(--color-border); border-radius: var(--radius-sm); background: color-mix(in srgb, var(--color-card) 94%, transparent); backdrop-filter: blur(8px); color: var(--color-muted); font-size: .74rem; box-shadow: var(--shadow-sm); }
.tree-view__legend-header { display: flex; align-items: center; justify-content: space-between; gap: .6rem; }
.tree-view__legend-header strong { color: var(--color-text); font-size: .76rem; }
.tree-view__legend-controls { display: flex; align-items: center; gap: .35rem; }
.tree-view__legend-toggle, .tree-view__legend-reset { padding: .15rem .4rem; border: 1px solid var(--color-border); border-radius: .25rem; background: var(--color-surface); color: var(--color-primary); font: inherit; font-size: .7rem; cursor: pointer; white-space: nowrap; }
.tree-view__legend-toggle:hover, .tree-view__legend-reset:hover { background: var(--color-muted-surface); }
.tree-view__legend-list { display: grid; gap: .25rem; margin: 0; padding: 0; list-style: none; }
.tree-view__legend-item { display: flex; width: 100%; align-items: center; gap: .5rem; padding: .28rem .4rem; border: 1px solid transparent; border-radius: .3rem; background: transparent; color: var(--color-text); font: inherit; font-size: .74rem; text-align: left; cursor: pointer; transition: background-color 140ms ease, border-color 140ms ease, opacity 140ms ease; }
.tree-view__legend-item:hover { border-color: var(--color-border); background: var(--color-muted-surface); }
.tree-view__legend-item.is-highlighted { border-color: var(--color-primary); background: color-mix(in srgb, var(--color-primary) 12%, var(--color-surface)); }
.tree-view__legend-item.is-hidden { opacity: .45; color: var(--color-muted); text-decoration: line-through; }
.tree-view__legend-list svg { flex: 0 0 auto; display: block; }
.tree-view__canvas-actions { position: absolute; z-index: 2; bottom: 1.35rem; left: 1.25rem; display: flex; overflow: hidden; border: 1px solid var(--color-border); border-radius: .35rem; background: var(--color-card); box-shadow: var(--shadow-sm); }
.tree-view__canvas-actions button { display: grid; width: 2.8rem; height: 2.8rem; place-items: center; border: 0; border-right: 1px solid var(--color-border); background: transparent; color: var(--color-text); cursor: pointer; }
.tree-view__canvas-actions button:last-child { border-right: 0; }
.tree-view__canvas-actions button:hover { background: var(--color-muted-surface); }
@keyframes spin { to { transform: rotate(1turn); } }
@media (prefers-reduced-motion: reduce) { .tree-view__spinner { animation: none; } }
@media (max-width: 72rem) { .tree-view__workbench { grid-template-columns: minmax(0, 1fr); } .tree-view__workbench > :deep(.person-preview-shell), .tree-view__workbench > :deep(.relationship-research) { display: none; } }
@media (max-width: 42rem) { .tree-view__threshold { grid-template-columns: 1fr; place-items: center; text-align: center; } }
</style>
