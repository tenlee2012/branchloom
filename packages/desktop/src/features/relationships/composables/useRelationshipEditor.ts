import { localizeSystemMessage, t } from '../../../shared/i18n'
import { computed, ref, type Ref } from 'vue'
import type { Store } from 'pinia'
import { parseGenealogyDate } from '../../../shared/domain/date'
import { getPrimaryName } from '../../../shared/domain/personNames'
import {
  formatCustomRelationPerspectiveLabel,
  formatRelationTypeSentence,
} from '../../../shared/domain/relationTypes'
import { validateRelationship } from '../../../shared/domain/relationships'
import type {
  BranchloomRepository,
  BuiltinParentRelation,
  BuiltinPartnerRelation,
  DataIssue,
  ParentRelation,
  PartnerRelation,
  Person,
  Place,
  RelationType,
  Relationship,
  RelationshipCertainty,
  SaveStatus,
  UUID,
} from '../../../shared/domain/types'

interface SessionSaveState extends Store {
  saveStatus: SaveStatus
  saveError: string | undefined
  refreshHistory(repository: BranchloomRepository): Promise<void>
}

export const parentRelationshipOptions: ReadonlyArray<{ value: BuiltinParentRelation; label: string }> = [
  { value: 'biological', get label() { return t('亲生') } },
  { value: 'adoptive', get label() { return t('收养') } },
  { value: 'step', get label() { return t('继亲') } },
  { value: 'guardian', get label() { return t('监护') } },
]

export const partnerRelationshipOptions: ReadonlyArray<{ value: BuiltinPartnerRelation; label: string }> = [
  { value: 'engaged', get label() { return t('订婚') } },
  { value: 'married', get label() { return t('婚姻') } },
  { value: 'partner', get label() { return t('事实伴侣') } },
  { value: 'separated', get label() { return t('分居') } },
  { value: 'divorced', get label() { return t('离异') } },
]

const parentEndpointLabels: Record<BuiltinParentRelation, {
  from: string
  to: string
  father?: string
  mother?: string
}> = {
  biological: { get from() { return t('亲生子女') }, get to() { return t('亲生父母') }, get father() { return t('亲生父亲') }, get mother() { return t('亲生母亲') } },
  adoptive: { get from() { return t('养子女') }, get to() { return t('养父母') }, get father() { return t('养父') }, get mother() { return t('养母') } },
  step: { get from() { return t('继子女') }, get to() { return t('继父母') }, get father() { return t('继父') }, get mother() { return t('继母') } },
  guardian: { get from() { return t('被监护人') }, get to() { return t('监护人') } },
}

const partnerLabels: Record<BuiltinPartnerRelation, string> = {
  get engaged() { return t('订婚伴侣') },
  get married() { return t('配偶') },
  get partner() { return t('事实伴侣') },
  get separated() { return t('分居伴侣') },
  get divorced() { return t('前配偶') },
}

function lookupRelationType(
  relationTypeId: UUID | undefined,
  relationTypes?: readonly RelationType[] | ReadonlyMap<UUID, RelationType>,
): RelationType | undefined {
  if (!relationTypeId || !relationTypes) return undefined
  if (relationTypes instanceof Map) return relationTypes.get(relationTypeId)
  return (relationTypes as readonly RelationType[]).find(({ id }) => id === relationTypeId)
}

export function relationshipTypeLabel(
  relationship: Relationship,
  relationTypes?: readonly RelationType[] | ReadonlyMap<UUID, RelationType>,
): string {
  if (relationship.type === 'custom') {
    const custom = lookupRelationType(relationship.relationTypeId, relationTypes)
    if (custom) return custom.name
    if (relationship.category === 'association') return t('关联关系')
    if (relationship.category === 'partner') return t('伴侣')
    return t('自定义亲子')
  }
  if (relationship.category === 'parent') {
    return parentRelationshipOptions.find((item) => item.value === relationship.type)?.label ?? relationship.type
  }
  return partnerRelationshipOptions.find((item) => item.value === relationship.type)?.label ?? relationship.type
}

export function relationshipDisplayLabel(
  relationship: Relationship,
  personId: string,
  relativePerson?: Pick<Person, 'sex'>,
  relationTypes?: readonly RelationType[] | ReadonlyMap<UUID, RelationType>,
): string {
  if (relationship.type === 'custom') {
    const custom = lookupRelationType(relationship.relationTypeId, relationTypes)
    if (custom) {
      return formatCustomRelationPerspectiveLabel(custom, relationship.fromPersonId === personId)
    }
    if (relationship.category === 'association') return t('关联关系')
    if (relationship.category === 'partner') return t('伴侣')
    return t('自定义亲子')
  }
  if (relationship.category === 'partner') return partnerLabels[relationship.type]
  const labels = parentEndpointLabels[relationship.type]
  if (relationship.fromPersonId === personId) return labels.from
  if (relativePerson?.sex === 'male' && labels.father) return labels.father
  if (relativePerson?.sex === 'female' && labels.mother) return labels.mother
  return labels.to
}

let fallbackId = 0

export function createRelationshipId(prefix: 'person' | 'name' | 'relationship'): string {
  if (typeof crypto !== 'undefined' && typeof crypto.randomUUID === 'function') {
    return `${prefix}-${crypto.randomUUID()}`
  }
  fallbackId += 1
  return `${prefix}-${Date.now()}-${fallbackId}`
}

function optionalDate(value: string) {
  return value.trim() ? parseGenealogyDate(value) : undefined
}

export const CUSTOM_TYPE_PREFIX = 'custom:'

export function useRelationshipEditor(
  repository: BranchloomRepository,
  session: SessionSaveState,
  projectId: Ref<string>,
  currentPerson: Ref<Person>,
  sourceRelationship: Ref<Relationship | undefined>,
  initialCategory?: Ref<Relationship['category'] | undefined>,
) {
  const category = ref<Relationship['category']>('parent')
  const parentType = ref<ParentRelation>('biological')
  const partnerType = ref<PartnerRelation>('married')
  const relationTypeId = ref<string>('')
  const relativePersonId = ref('')
  const direction = ref<'relative-is-parent' | 'current-is-parent'>('relative-is-parent')
  const start = ref('')
  const end = ref('')
  const placeId = ref('')
  const notes = ref('')
  const certainty = ref<RelationshipCertainty | ''>('')
  const tradition = ref('')
  const people = ref<Person[]>([])
  const places = ref<Place[]>([])
  const relationships = ref<Relationship[]>([])
  const relationTypes = ref<RelationType[]>([])
  const loading = ref(false)
  const saving = ref(false)
  const loadFailure = ref('')
  const saveFailure = ref('')
  const baseline = ref('')

  const type = computed<ParentRelation | PartnerRelation | 'custom'>(() => {
    if (category.value === 'parent') return parentType.value
    if (category.value === 'partner') return partnerType.value
    return 'custom'
  })

  const customTypesForCategory = computed<RelationType[]>(() =>
    relationTypes.value.filter((item) => item.topology === category.value))

  const selectedRelationType = computed<RelationType | undefined>(() => {
    if (type.value !== 'custom' || !relationTypeId.value) return undefined
    return relationTypes.value.find(
      (item) => item.id === relationTypeId.value && item.topology === category.value,
    )
  })

  const selectedTypeValue = computed<string>({
    get() {
      if (category.value === 'association') {
        return relationTypeId.value ? `${CUSTOM_TYPE_PREFIX}${relationTypeId.value}` : ''
      }
      if (category.value === 'parent') {
        return parentType.value === 'custom'
          ? (relationTypeId.value ? `${CUSTOM_TYPE_PREFIX}${relationTypeId.value}` : '')
          : parentType.value
      }
      return partnerType.value === 'custom'
        ? (relationTypeId.value ? `${CUSTOM_TYPE_PREFIX}${relationTypeId.value}` : '')
        : partnerType.value
    },
    set(value: string) {
      if (value.startsWith(CUSTOM_TYPE_PREFIX)) {
        const id = value.slice(CUSTOM_TYPE_PREFIX.length)
        relationTypeId.value = id
        if (category.value === 'parent') parentType.value = 'custom'
        else if (category.value === 'partner') partnerType.value = 'custom'
        return
      }
      relationTypeId.value = ''
      if (category.value === 'parent') {
        parentType.value = (value || 'biological') as ParentRelation
      } else if (category.value === 'partner') {
        partnerType.value = (value || 'married') as PartnerRelation
      }
    },
  })

  const isDirected = computed<boolean>(() => {
    if (category.value === 'parent') return true
    if (category.value === 'partner') return false
    return selectedRelationType.value?.direction === 'directed'
  })

  const relativePerson = computed<Person | undefined>(() =>
    people.value.find(({ id }) => id === relativePersonId.value))

  const previewSentence = computed<string>(() => {
    const currentName = getPrimaryName(currentPerson.value)
    const otherName = relativePerson.value ? getPrimaryName(relativePerson.value) : t('关联人物')
    const currentIsFrom = direction.value === 'current-is-parent'
    const fromName = currentIsFrom ? currentName : otherName
    const toName = currentIsFrom ? otherName : currentName

    if (selectedRelationType.value) {
      return formatRelationTypeSentence(selectedRelationType.value, fromName, toName)
    }
    if (category.value === 'parent' && parentType.value !== 'custom') {
      const labels = parentEndpointLabels[parentType.value]
      return t('{0}（{1}） → {2}（{3}）', [fromName, labels.to, toName, labels.from])
    }
    if (category.value === 'partner' && partnerType.value !== 'custom') {
      return t('{0} ↔ {1}（{2}）', [currentName, otherName, partnerLabels[partnerType.value]])
    }
    return ''
  })

  function flipDirection() {
    if (!isDirected.value) return
    direction.value = direction.value === 'current-is-parent'
      ? 'relative-is-parent'
      : 'current-is-parent'
  }

  function selectCategory(nextCategory: Relationship['category']) {
    category.value = nextCategory
    if (nextCategory === 'association') {
      if (!sourceRelationship.value) direction.value = 'current-is-parent'
      const matching = relationTypes.value.filter((item) => item.topology === 'association')
      if (!matching.some(({ id }) => id === relationTypeId.value)) {
        relationTypeId.value = matching[0]?.id ?? ''
      }
    } else if (nextCategory === 'parent') {
      if (parentType.value === 'custom' && !relationTypes.value.some((item) => item.id === relationTypeId.value && item.topology === 'parent')) {
        parentType.value = 'biological'
        relationTypeId.value = ''
      }
    } else if (nextCategory === 'partner') {
      if (partnerType.value === 'custom' && !relationTypes.value.some((item) => item.id === relationTypeId.value && item.topology === 'partner')) {
        partnerType.value = 'married'
        relationTypeId.value = ''
      }
    }
  }

  const candidate = computed<Relationship | undefined>(() => {
    if (!relativePersonId.value) return undefined
    const currentId = currentPerson.value.id
    const otherId = relativePersonId.value
    const source = sourceRelationship.value
    const editingPartner = category.value === 'partner' && Boolean(source)
    const currentWasFrom = source?.fromPersonId === currentId
    const currentWasTo = source?.toPersonId === currentId
    const fromPersonId = editingPartner
      ? currentWasFrom
        ? currentId
        : currentWasTo
          ? otherId
          : source!.fromPersonId
      : category.value === 'partner' || direction.value === 'current-is-parent'
        ? currentId
        : otherId
    const toPersonId = editingPartner
      ? currentWasTo
        ? currentId
        : currentWasFrom
          ? otherId
          : source!.toPersonId
      : category.value === 'partner'
        ? otherId
        : direction.value === 'relative-is-parent'
          ? currentId
          : otherId
    const base = {
      ...(source ? clone(source) : {}),
      id: source?.id ?? createStableDraftId(currentId, otherId),
      projectId: source?.projectId ?? projectId.value,
      fromPersonId,
      toPersonId,
      notes: notes.value.trim(),
      sourceIds: source ? [...source.sourceIds] : [],
    }
    delete (base as Partial<Relationship>).relationTypeId
    delete (base as Partial<Relationship>).certainty
    delete (base as Partial<Relationship>).tradition

    const startDate = unchangedDate(start.value, source?.start)
    const endDate = unchangedDate(end.value, source?.end)
    const selectedPlaceId = placeId.value || undefined

    let relationship: Relationship
    if (category.value === 'parent') {
      relationship = {
        ...base,
        category: 'parent',
        type: parentType.value,
        ...(parentType.value === 'custom' ? { relationTypeId: relationTypeId.value } : {}),
      }
    } else if (category.value === 'partner') {
      relationship = {
        ...base,
        category: 'partner',
        type: partnerType.value,
        ...(partnerType.value === 'custom' ? { relationTypeId: relationTypeId.value } : {}),
      }
    } else {
      relationship = {
        ...base,
        category: 'association',
        type: 'custom',
        relationTypeId: relationTypeId.value,
      }
    }

    if (startDate) relationship.start = startDate
    else delete relationship.start
    if (endDate) relationship.end = endDate
    else delete relationship.end
    if (selectedPlaceId) relationship.placeId = selectedPlaceId
    else delete relationship.placeId
    if (certainty.value) relationship.certainty = certainty.value
    const trimmedTradition = tradition.value.trim()
    if (trimmedTradition) relationship.tradition = trimmedTradition
    return relationship
  })

  const feedback = computed<DataIssue | undefined>(() =>
    candidate.value
      ? validateRelationship(candidate.value, relationships.value, relationTypes.value)
      : undefined)
  const blocking = computed(() => feedback.value?.severity === 'error')
  const dirty = computed(() => draftFingerprint() !== baseline.value)

  async function load() {
    loading.value = true
    loadFailure.value = ''
    try {
      const [page, loadedRelationships, loadedPlaces, loadedRelationTypes] = await Promise.all([
        repository.listPeople(projectId.value, { page: 1, pageSize: 500, sort: 'name' }),
        repository.listRelationships(projectId.value),
        repository.listPlaces(projectId.value),
        repository.listRelationTypes(projectId.value),
      ])
      people.value = page.items
      relationships.value = loadedRelationships
      places.value = loadedPlaces
      relationTypes.value = loadedRelationTypes
      if (category.value === 'association' && !relationTypeId.value) {
        const firstAssoc = loadedRelationTypes.find((item) => item.topology === 'association')
        if (firstAssoc) {
          relationTypeId.value = firstAssoc.id
          if (!sourceRelationship.value && !relativePersonId.value) {
            baseline.value = draftFingerprint()
          }
        }
      }
    } catch (error) {
      loadFailure.value = error instanceof Error ? localizeSystemMessage(error.message) : t('人物关系无法读取')
    } finally {
      loading.value = false
    }
  }

  function reset() {
    const source = sourceRelationship.value
    category.value = source?.category ?? initialCategory?.value ?? 'parent'
    parentType.value = source?.category === 'parent' ? source.type : 'biological'
    partnerType.value = source?.category === 'partner' ? source.type : 'married'
    relationTypeId.value = source?.type === 'custom'
      ? (source.relationTypeId ?? '')
      : (category.value === 'association'
          ? (relationTypes.value.find((item) => item.topology === 'association')?.id ?? '')
          : '')
    if (source) {
      if (source.category === 'parent' || source.category === 'association') {
        const currentIsFrom = source.fromPersonId === currentPerson.value.id
        direction.value = currentIsFrom ? 'current-is-parent' : 'relative-is-parent'
        relativePersonId.value = currentIsFrom ? source.toPersonId : source.fromPersonId
      } else {
        direction.value = 'relative-is-parent'
        relativePersonId.value = source.fromPersonId === currentPerson.value.id
          ? source.toPersonId
          : source.fromPersonId
      }
    } else {
      relativePersonId.value = ''
      direction.value = category.value === 'association' ? 'current-is-parent' : 'relative-is-parent'
    }
    start.value = source?.start?.display ?? ''
    end.value = source?.end?.display ?? ''
    placeId.value = source?.placeId ?? ''
    notes.value = source?.notes ?? ''
    certainty.value = source?.certainty ?? ''
    tradition.value = source?.tradition ?? ''
    saveFailure.value = ''
    baseline.value = draftFingerprint()
  }

  async function save(): Promise<Relationship | undefined> {
    if (saving.value || !candidate.value || blocking.value) return undefined
    saving.value = true
    saveFailure.value = ''
    session.saveStatus = 'saving'
    session.saveError = undefined
    const value = {
      ...candidate.value,
      id: sourceRelationship.value?.id ?? createRelationshipId('relationship'),
    } as Relationship
    try {
      const saved = await repository.saveRelationship(value)
      const index = relationships.value.findIndex(({ id }) => id === saved.id)
      if (index < 0) relationships.value.push(saved)
      else relationships.value[index] = saved
      baseline.value = draftFingerprint()
      await session.refreshHistory(repository)
      session.saveStatus = 'saved'
      return saved
    } catch (error) {
      const details = error instanceof Error ? localizeSystemMessage(error.message) : t('本地资料暂时无法写入')
      saveFailure.value = details
      session.saveStatus = 'failed'
      session.saveError = details
      return undefined
    } finally {
      saving.value = false
    }
  }

  function draftFingerprint(): string {
    return JSON.stringify({
      category: category.value,
      parentType: parentType.value,
      partnerType: partnerType.value,
      relationTypeId: relationTypeId.value,
      relativePersonId: relativePersonId.value,
      direction: direction.value,
      start: start.value,
      end: end.value,
      placeId: placeId.value,
      notes: notes.value,
      certainty: certainty.value,
      tradition: tradition.value,
    })
  }

  return {
    category,
    parentType,
    partnerType,
    relationTypeId,
    selectedTypeValue,
    customTypesForCategory,
    selectedRelationType,
    type,
    relativePersonId,
    direction,
    isDirected,
    previewSentence,
    start,
    end,
    placeId,
    notes,
    certainty,
    tradition,
    people,
    places,
    relationships,
    relationTypes,
    loading,
    saving,
    loadFailure,
    saveFailure,
    candidate,
    feedback,
    blocking,
    dirty,
    selectCategory,
    flipDirection,
    load,
    reset,
    save,
  }
}

function createStableDraftId(currentId: string, otherId: string): string {
  return `draft-${currentId}-${otherId}`
}

function clone<T>(value: T): T {
  return JSON.parse(JSON.stringify(value)) as T
}

function unchangedDate(value: string, source: Relationship['start']) {
  if (source && value.trim() === source.display) return clone(source)
  return optionalDate(value)
}
